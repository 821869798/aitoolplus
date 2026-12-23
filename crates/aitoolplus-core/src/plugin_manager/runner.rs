//! Windows-safe, deadlock-free CLI execution helpers for plugin_manager.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::local_env;
use crate::paths::Paths;
use crate::tools::ToolId;

use super::types::{ERR_CLI_NOT_INSTALLED, PluginApp};

pub const LIST_TIMEOUT: Duration = Duration::from_secs(90);
pub const CODEX_LIST_TIMEOUT: Duration = Duration::from_secs(300);
pub const TOGGLE_TIMEOUT: Duration = Duration::from_secs(60);
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(300);
pub const CATALOG_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone)]
pub struct CliOutput {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Strict allowlist for CLI arguments passing through Windows `cmd /C call`.
pub fn is_safe_tool_command_arg(arg: &str) -> bool {
    !arg.is_empty()
        && arg.len() <= 512
        && arg.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'_' | b'.' | b'@' | b'/' | b':' | b'+')
        })
}

pub fn validate_safe_arg(arg: &str, label: &str) -> Result<String, String> {
    let trimmed = arg.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || !is_safe_tool_command_arg(trimmed) {
        return Err(format!("无效的{label}：{trimmed}"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_marketplace_source(raw: &str) -> Result<String, String> {
    validate_safe_arg(raw, "市场来源（请使用 owner/repo、Git URL 或无空格的正斜杠本地路径）")
}

pub fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(local) = raw.strip_prefix(r"\\?\") {
        local.to_string()
    } else {
        raw.to_string()
    }
}

pub fn agy_gemini_root(paths: &Paths) -> PathBuf {
    paths.home.join(".gemini")
}

pub fn app_config_dir(app: PluginApp, paths: &Paths) -> PathBuf {
    match app {
        PluginApp::Claude => paths.tool_root(ToolId::ClaudeCode),
        PluginApp::Codex => paths.tool_root(ToolId::Codex),
        PluginApp::Grok => paths.tool_root(ToolId::Grok),
        PluginApp::Antigravity => agy_gemini_root(paths).join("antigravity-cli"),
        PluginApp::Mcode => paths.tool_root(ToolId::Mcode),
        PluginApp::OpenClaw => paths.tool_root(ToolId::OpenClaw),
        PluginApp::Pi => paths.tool_root(ToolId::Pi),
    }
}

pub fn ensure_cli_installed(app: PluginApp) -> Result<PathBuf, String> {
    local_env::locate_cli_binary(app.cli_name()).ok_or_else(|| ERR_CLI_NOT_INSTALLED.to_string())
}

/// Run a plugin CLI command with explicit env isolation, hidden console window,
/// concurrent stdout/stderr pipe reading, and process-tree kill on timeout.
pub fn run_plugin_cli(
    app: PluginApp,
    paths: &Paths,
    args: &[&str],
    timeout: Duration,
) -> Result<CliOutput, String> {
    let bin = ensure_cli_installed(app)?;
    let wd = app_config_dir(app, paths);
    // Lazy working-dir creation: only create after confirming CLI binary exists.
    if !wd.exists() {
        let _ = std::fs::create_dir_all(&wd);
    }

    let parent = bin.parent().unwrap_or(Path::new("."));
    let path_env = {
        #[cfg(windows)]
        {
            format!("{};{}", parent.display(), local_env::effective_path())
        }
        #[cfg(not(windows))]
        {
            format!("{}:{}", parent.display(), local_env::effective_path())
        }
    };

    // Build command; for Antigravity pass `--gemini_dir=<home>/.gemini` matching `cc-switch`
    // (plugins live under `<home>/.gemini/config/plugins/`), while `cwd` stays in `antigravity-cli`.
    let agy_flag = (app == PluginApp::Antigravity).then(|| {
        let root = agy_gemini_root(paths);
        if !root.exists() {
            let _ = std::fs::create_dir_all(&root);
        }
        format!(
            "--gemini_dir={}",
            strip_verbatim_prefix(&root.to_string_lossy())
        )
    });
    let mut final_args: Vec<String> = Vec::with_capacity(args.len() + 1);
    if let Some(ref flag) = agy_flag {
        final_args.push(flag.clone());
    }
    for a in args {
        final_args.push((*a).to_string());
    }
    let arg_refs: Vec<&str> = final_args.iter().map(String::as_str).collect();

    let mut cmd = if app == PluginApp::Antigravity && !local_env::is_windows_command_script(&bin) {
        let mut c = Command::new(local_env::windows_shell_compatible_path(&bin));
        c.args(&arg_refs).env("PATH", &path_env);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c
    } else {
        local_env::build_tool_command(&bin, &arg_refs, &path_env)
    };

    cmd.current_dir(&wd)
        .env("RUST_BACKTRACE", "0")
        .env("RUST_LIB_BACKTRACE", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    match app {
        PluginApp::Claude => {
            let default_claude = paths.home.join(".claude");
            if wd != default_claude {
                cmd.env("CLAUDE_CONFIG_DIR", &wd);
            }
        }
        PluginApp::Codex => {
            cmd.env("CODEX_HOME", &wd);
        }
        PluginApp::Grok => {
            cmd.env("GROK_HOME", &wd);
        }
        PluginApp::Mcode => {
            cmd.env("MINIMAX_DATA_DIR", &wd);
        }
        PluginApp::OpenClaw => {
            cmd.env("OPENCLAW_STATE_DIR", &wd);
            cmd.env("OPENCLAW_CONFIG_PATH", wd.join("openclaw.json"));
        }
        PluginApp::Pi => {
            cmd.env("PI_CODING_AGENT_DIR", &wd)
                .env("NPM_CONFIG_LEGACY_PEER_DEPS", "true");
        }
        PluginApp::Antigravity => {}
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 {} CLI 失败: {e}", app.display_name()))?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    kill_process_tree(&mut child);
                    // Detach reader threads so orphaned grandchildren holding pipe FDs cannot deadlock.
                    drop(out_handle);
                    drop(err_handle);
                    return Err(format!(
                        "{} 命令执行超时（{} 秒）",
                        app.display_name(),
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                kill_process_tree(&mut child);
                return Err(format!("等待 {} CLI 失败: {e}", app.display_name()));
            }
        }
    };

    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();
    Ok(CliOutput {
        success: status.success(),
        code: status.code(),
        stdout: local_env::decode_command_output(&stdout_bytes),
        stderr: local_env::decode_command_output(&stderr_bytes),
    })
}

fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Strip ANSI escape codes (CSI sequences) from CLI stdout/stderr.
pub fn strip_ansi(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for nc in chars.by_ref() {
                    if nc.is_ascii_alphabetic() {
                        break;
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Robustly parse JSON from CLI stdout: whole output -> last non-empty line -> first `{`/`[`.
pub fn parse_json_payload(stdout: &str) -> Result<Value, String> {
    let clean = strip_ansi(stdout);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return Err("CLI 未返回 JSON 输出".into());
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Ok(v);
    }
    if let Some(last) = trimmed.lines().rev().find(|l| !l.trim().is_empty())
        && let Ok(v) = serde_json::from_str::<Value>(last.trim())
    {
        return Ok(v);
    }
    if let Some(pos) = trimmed.find(|c| c == '{' || c == '[')
        && let Ok(v) = serde_json::from_str::<Value>(&trimmed[pos..])
    {
        return Ok(v);
    }
    Err(format!("无法解析 CLI JSON 输出：{}", truncate_chars(trimmed, 240)))
}

/// Build a concise human-readable error message from stdout/stderr, handling minified Node crashes.
pub fn failure_detail(stdout: &str, stderr: &str) -> String {
    let clean_err = strip_ansi(stderr);
    let clean_out = strip_ansi(stdout);
    let raw = if !clean_err.trim().is_empty() {
        clean_err.trim()
    } else {
        clean_out.trim()
    };
    if raw.is_empty() {
        return "未知 CLI 错误".into();
    }
    // Detect minified Node.js crash dump (very long single line)
    if raw.lines().any(|l| l.len() > 4096) {
        let summary = raw
            .lines()
            .find(|l| {
                let t = l.trim();
                t.len() < 400
                    && (t.contains("Error:") || t.contains("TypeError:") || t.contains("SyntaxError:"))
            })
            .map(str::trim)
            .unwrap_or("Node.js 运行时异常");
        return truncate_chars(summary, 300);
    }
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("WARNING:"))
        .take(10)
        .collect();
    let joined = if lines.is_empty() {
        raw.to_string()
    } else {
        lines.join("\n")
    };
    truncate_chars(&joined, 800)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars).collect();
        t.push('…');
        t
    }
}

pub fn read_json_with_json5_fallback(path: &Path) -> Option<Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&raw)
        .ok()
        .or_else(|| json5::from_str::<Value>(&raw).ok())
}

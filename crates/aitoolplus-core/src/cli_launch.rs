//! Launch managed CLIs after applying a provider.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::paths::Paths;
use crate::tools::ToolId;

pub fn command_name(tool: ToolId) -> Option<&'static str> {
    Some(match tool {
        ToolId::ClaudeCode => "claude",
        ToolId::Codex => "codex",
        ToolId::Grok => "grok",
        ToolId::Kimi => "kimi",
        ToolId::OpenCode => "opencode",
        ToolId::OpenClaw => "openclaw",
        ToolId::Pi => "pi",
        ToolId::Mcode => "mcode",
        ToolId::Hermes => "hermes",
        ToolId::Dsh => "dsh",
        ToolId::ClaudeDesktop | ToolId::Agents => return None,
    })
}

fn locate_on_path(bin: &str) -> Option<PathBuf> {
    let eff_path = crate::local_env::effective_path();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let where_exe = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("where.exe");
        let output = Command::new(where_exe)
            .arg(format!("$PATH:{bin}"))
            .env("PATH", &eff_path)
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        for line in crate::local_env::decode_command_output(&output.stdout).lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let p = PathBuf::from(trimmed);
            if p.to_string_lossy().contains("WindowsApps") {
                continue;
            }
            if p.is_file() {
                return Some(p);
            }
            if p.extension().is_none() {
                for ext in ["exe", "cmd", "bat"] {
                    let with_ext = p.with_extension(ext);
                    if with_ext.is_file() {
                        return Some(with_ext);
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let output = Command::new("which")
            .arg(bin)
            .env("PATH", &eff_path)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }
}

pub fn resolve_command(tool: ToolId) -> Option<PathBuf> {
    if tool == ToolId::Pi {
        return crate::pi_extensions::resolve_pi_program();
    }
    let command = command_name(tool)?;
    if let Ok(path) = std::env::var(format!("AITOOLPLUS_CLI_{}", command.to_ascii_uppercase()))
        && PathBuf::from(&path).is_file()
    {
        return Some(PathBuf::from(path));
    }
    if let Some(found) = locate_on_path(command) {
        return Some(found);
    }
    if tool == ToolId::OpenCode {
        if let Some(found) = locate_on_path("opencode-cli") {
            return Some(found);
        }
        let mut candidates = Vec::new();
        if let Some(home) = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
        {
            candidates.push(home.join(".opencode").join("bin").join(if cfg!(windows) {
                "opencode.exe"
            } else {
                "opencode"
            }));
        }
        #[cfg(windows)]
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            for rel in [
                r"Programs\ai.opencode.desktop\opencode-cli.exe",
                r"Programs\ai.opencode.desktop.dev\opencode-cli.exe",
                r"Programs\OpenCode\opencode-cli.exe",
                r"Programs\OpenCode\opencode.exe",
            ] {
                candidates.push(local_app_data.join(rel));
            }
        }
        #[cfg(target_os = "macos")]
        candidates.push(PathBuf::from(
            "/Applications/OpenCode.app/Contents/MacOS/opencode-cli",
        ));
        if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
            return Some(found);
        }
    }
    None
}

pub fn launch(
    paths: &Paths,
    tool: ToolId,
    working_directory: Option<&Path>,
    claude_full_access: bool,
) -> Result<u32, String> {
    let command =
        resolve_command(tool).ok_or_else(|| format!("{} CLI not found", tool.name_en()))?;
    let cwd = working_directory.unwrap_or(&paths.home);
    if !cwd.is_dir() {
        return Err(format!(
            "working directory does not exist: {}",
            cwd.display()
        ));
    }
    let mut arguments: Vec<String> = vec![];
    if tool == ToolId::ClaudeCode && claude_full_access {
        arguments.push("--dangerously-skip-permissions".into());
    }

    #[cfg(windows)]
    {
        let mut shell = Command::new("cmd");
        shell
            .args(["/d", "/c", "start", "", "/d", &cwd.to_string_lossy()])
            .arg(&command)
            .args(&arguments);
        let child = shell
            .spawn()
            .map_err(|error| format!("launch failed: {error}"))?;
        Ok(child.id())
    }
    #[cfg(not(windows))]
    {
        let child = Command::new(&command)
            .args(&arguments)
            .current_dir(cwd)
            .spawn()
            .map_err(|error| format!("launch failed: {error}"))?;
        Ok(child.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_cover_all_cli_tools() {
        for tool in ToolId::ALL {
            if tool == ToolId::ClaudeDesktop {
                assert!(command_name(tool).is_none());
            } else {
                assert!(command_name(tool).is_some(), "missing command for {tool}");
            }
        }
    }

    #[test]
    #[ignore = "requires real local opencode and mise pi binaries"]
    fn live_e2e_opencode_and_pi_model_rename_delete_with_real_clis() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        };
        use serde_json::{Value, json};
        use crate::adapters::opencode;
        use crate::pi_pages::{self, PiModelSettings};
        use crate::pi_runtime;
        use crate::providers::ProviderRecord;

        let oc_cli = resolve_command(ToolId::OpenCode).expect("OpenCode CLI should resolve");
        let pi_cli = resolve_command(ToolId::Pi).expect("Pi CLI should resolve");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();

        let recorded: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let recorded_srv = Arc::clone(&recorded);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_srv = Arc::clone(&stop);

        let srv_handle = std::thread::spawn(move || {
            while !stop_srv.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = Vec::new();
                        let mut tmp = [0u8; 4096];
                        let header_end = loop {
                            match stream.read(&mut tmp) {
                                Ok(0) => break None,
                                Ok(n) => {
                                    buf.extend_from_slice(&tmp[..n]);
                                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                        break Some(pos + 4);
                                    }
                                }
                                Err(_) => break None,
                            }
                        };
                        let Some(hend) = header_end else { continue };
                        let headers_str = String::from_utf8_lossy(&buf[..hend]).to_ascii_lowercase();
                        let content_len: usize = headers_str
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(0);
                        while buf.len() < hend + content_len {
                            match stream.read(&mut tmp) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                            }
                        }
                        let body: Value = serde_json::from_slice(&buf[hend..hend + content_len])
                            .unwrap_or_else(|_| json!({}));
                        let model = body
                            .get("model")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        recorded_srv.lock().unwrap().push(model.clone());
                        let is_stream = body.get("stream").and_then(Value::as_bool) == Some(true);
                        if is_stream {
                            let c1 = json!({
                                "id": "chatcmpl-1",
                                "object": "chat.completion.chunk",
                                "created": 1700000000,
                                "model": model,
                                "choices": [{"index": 0, "delta": {"role": "assistant", "content": "PONG_E2E"}, "finish_reason": Value::Null}]
                            });
                            let c2 = json!({
                                "id": "chatcmpl-1",
                                "object": "chat.completion.chunk",
                                "created": 1700000000,
                                "model": model,
                                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                                "usage": {"prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7}
                            });
                            let payload = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {c1}\n\ndata: {c2}\n\ndata: [DONE]\n\n"
                            );
                            let _ = stream.write_all(payload.as_bytes());
                        } else {
                            let resp = json!({
                                "id": "chatcmpl-1",
                                "object": "chat.completion",
                                "created": 1700000000,
                                "model": model,
                                "choices": [{"index": 0, "message": {"role": "assistant", "content": "PONG_E2E"}, "finish_reason": "stop"}],
                                "usage": {"prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7}
                            });
                            let body_str = resp.to_string();
                            let payload = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body_str.len(),
                                body_str
                            );
                            let _ = stream.write_all(payload.as_bytes());
                        }
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let paths = Paths::new(&home, dir.path().join("data"));
        let pi_dir = paths.tool_root(ToolId::Pi);
        let oc_cfg = paths.tool_root(ToolId::OpenCode).join("opencode.json");
        let base_url = format!("http://127.0.0.1:{port}/v1");

        let run_oc = || {
            let mut cmd = Command::new(&oc_cli);
            cmd.args(["--standalone", "run", "hi"])
                .current_dir(&work)
                .env("USERPROFILE", &home)
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("XDG_DATA_HOME", home.join(".local").join("share"))
                .env("XDG_STATE_HOME", home.join(".local").join("state"))
                .env("OPENCODE_CONFIG", &oc_cfg);
            let out = cmd.output().expect("opencode run");
            assert!(
                out.status.success(),
                "opencode failed: stdout={} stderr={}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                String::from_utf8_lossy(&out.stdout).contains("PONG_E2E"),
                "unexpected opencode stdout: {}",
                String::from_utf8_lossy(&out.stdout)
            );
        };

        let run_pi = || {
            let mut cmd = Command::new(&pi_cli);
            cmd.arg("--agent-dir")
                .arg(&pi_dir)
                .args(["--no-session", "--no-extensions", "--no-tools", "-p", "hi"])
                .current_dir(&work);
            let out = cmd.output().expect("pi run");
            assert!(
                out.status.success(),
                "pi failed: stdout={} stderr={}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                String::from_utf8_lossy(&out.stdout).contains("PONG_E2E"),
                "unexpected pi stdout: {}",
                String::from_utf8_lossy(&out.stdout)
            );
        };

        // Phase A: Initial model-a
        let mut oc_prov = ProviderRecord::new("gt-token", "custom");
        oc_prov.id = "gt-token".into();
        oc_prov.set_settings(&json!({
            "name": "gt-token",
            "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": base_url, "apiKey": "sk-e2e" },
            "models": {
                "model-a": { "name": "Display A" },
                "model-c": { "name": "Display C" }
            }
        }));
        opencode::set_provider_enabled(&paths, &oc_prov, true).unwrap();
        opencode::write_model_settings(
            &paths,
            &opencode::OpenCodeModelSettings {
                model: Some("gt-token/model-a".into()),
                small_model: Some("gt-token/model-a".into()),
            },
        )
        .unwrap();

        let mut pi_prov = ProviderRecord::new("gt-token", "custom");
        pi_prov.id = "pi:gt-token".into();
        pi_prov.set_settings(&json!({
            "name": "gt-token",
            "baseUrl": base_url,
            "apiKey": "sk-e2e",
            "api": "openai-completions",
            "models": [
                { "id": "model-a", "name": "Display A" },
                { "id": "model-c", "name": "Display C" }
            ]
        }));
        pi_runtime::set_provider_enabled(&paths, &pi_prov, true).unwrap();
        pi_pages::write_model_settings(
            &paths,
            &PiModelSettings {
                provider_key: Some("gt-token".into()),
                model_id: Some("model-a".into()),
                thinking_level: Some("high".into()),
                ..Default::default()
            },
        )
        .unwrap();

        recorded.lock().unwrap().clear();
        run_oc();
        {
            let got = recorded.lock().unwrap();
            assert!(!got.is_empty() && got.iter().all(|m| m == "model-a"), "oc A: {got:?}");
        }
        recorded.lock().unwrap().clear();
        run_pi();
        {
            let got = recorded.lock().unwrap();
            assert!(!got.is_empty() && got.iter().all(|m| m == "model-a"), "pi A: {got:?}");
        }

        // Phase B: Rename model-a -> model-b (Display B)
        oc_prov.set_settings(&json!({
            "name": "gt-token",
            "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": base_url, "apiKey": "sk-e2e" },
            "models": {
                "model-b": { "name": "Display B" },
                "model-c": { "name": "Display C" }
            }
        }));
        opencode::set_provider_enabled(&paths, &oc_prov, true).unwrap();
        let oc_ms_b = opencode::read_model_settings(&paths).unwrap();
        assert_eq!(oc_ms_b.model.as_deref(), Some("gt-token/model-b"));
        assert_eq!(oc_ms_b.small_model.as_deref(), Some("gt-token/model-b"));
        assert_eq!(
            opencode::models_catalog(&paths).unwrap(),
            vec!["gt-token/model-b".to_string(), "gt-token/model-c".to_string()]
        );

        pi_prov.set_settings(&json!({
            "name": "gt-token",
            "baseUrl": base_url,
            "apiKey": "sk-e2e",
            "api": "openai-completions",
            "models": [
                { "id": "model-b", "name": "Display B" },
                { "id": "model-c", "name": "Display C" }
            ]
        }));
        pi_runtime::set_provider_enabled(&paths, &pi_prov, true).unwrap();
        let pi_ms_b = pi_pages::read_model_settings(&paths).unwrap();
        assert_eq!(pi_ms_b.model_id.as_deref(), Some("model-b"));
        assert_eq!(pi_ms_b.thinking_level.as_deref(), Some("high"));
        let pi_cat_b = pi_pages::models_catalog(&paths).unwrap();
        pi_pages::validate_model_settings(&pi_cat_b, &pi_ms_b).unwrap();

        recorded.lock().unwrap().clear();
        run_oc();
        {
            let got = recorded.lock().unwrap();
            assert!(!got.is_empty() && got.iter().all(|m| m == "model-b"), "oc B: {got:?}");
        }
        recorded.lock().unwrap().clear();
        run_pi();
        {
            let got = recorded.lock().unwrap();
            assert!(!got.is_empty() && got.iter().all(|m| m == "model-b"), "pi B: {got:?}");
        }

        // Phase C: Delete model-b, leaving model-c
        oc_prov.set_settings(&json!({
            "name": "gt-token",
            "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": base_url, "apiKey": "sk-e2e" },
            "models": {
                "model-c": { "name": "Display C" }
            }
        }));
        opencode::set_provider_enabled(&paths, &oc_prov, true).unwrap();
        let oc_ms_c = opencode::read_model_settings(&paths).unwrap();
        assert_eq!(oc_ms_c.model.as_deref(), Some("gt-token/model-c"));
        assert!(oc_ms_c.small_model.is_none());

        pi_prov.set_settings(&json!({
            "name": "gt-token",
            "baseUrl": base_url,
            "apiKey": "sk-e2e",
            "api": "openai-completions",
            "models": [
                { "id": "model-c", "name": "Display C" }
            ]
        }));
        pi_runtime::set_provider_enabled(&paths, &pi_prov, true).unwrap();
        let pi_ms_c = pi_pages::read_model_settings(&paths).unwrap();
        assert_eq!(pi_ms_c.model_id.as_deref(), Some("model-c"));

        recorded.lock().unwrap().clear();
        run_oc();
        {
            let got = recorded.lock().unwrap();
            assert!(!got.is_empty() && got.iter().all(|m| m == "model-c"), "oc C: {got:?}");
        }
        recorded.lock().unwrap().clear();
        run_pi();
        {
            let got = recorded.lock().unwrap();
            assert!(!got.is_empty() && got.iter().all(|m| m == "model-c"), "pi C: {got:?}");
        }

        stop.store(true, Ordering::Relaxed);
        let _ = srv_handle.join();
    }
}

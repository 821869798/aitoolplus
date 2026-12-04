//! Pi extension management (mirrors ai-toolbox `coding/pi/extensions.rs`).
//!
//! Semantics:
//! - `pi list` is the source of truth for package extensions; prefer
//!   `--no-approve` so non-interactive ops don't stall on project-trust
//!   prompts, and fall back once without the flag when the CLI doesn't
//!   know it (`Unknown option --no-approve`)
//! - local `.ts` files and `<dir>/index.ts` under `<root>/extensions` merge
//!   into the same list; `pi-deck-*` / `ai-toolbox-*` are protected
//! - unpinned `npm:` packages get a registry `dist-tags.latest` lookup for
//!   update-available hints; failures degrade silently
//! - errors must carry `pi_cli=<path>` so multi-`pi` PATH issues are visible
//! - `settings.json.packages` is owned by this chain: Other-Settings views
//!   hide it, saves preserve it

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::Paths;
use crate::tools::ToolId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PiExtensionKind {
    Package,
    LocalFile,
    LocalDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PiExtensionScope {
    User,
    Project,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PiExtensionSummary {
    pub id: String,
    pub source: String,
    pub scope: PiExtensionScope,
    pub kind: PiExtensionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub built_in: bool,
    #[serde(
        rename = "currentVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub current_version: Option<String>,
    #[serde(
        rename = "latestVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub latest_version: Option<String>,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PiExtensionListResult {
    pub extensions: Vec<PiExtensionSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<String>,
}

fn find_pi_in_version_dir(ver_dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["pi.exe", "pi.cmd", "pi.bat"];
    #[cfg(not(windows))]
    let names = ["pi"];

    for base in [
        ver_dir.to_path_buf(),
        ver_dir.join("bin"),
        ver_dir.join("node_modules").join(".bin"),
    ] {
        for name in names {
            let candidate = base.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn sorted_version_dirs(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut versions: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().to_str()?.to_string();
            if name.starts_with('.') {
                return None;
            }
            Some((name, path))
        })
        .collect();

    versions.sort_by(|a, b| {
        if is_version_newer(&a.0, &b.0) {
            std::cmp::Ordering::Less
        } else if is_version_newer(&b.0, &a.0) {
            std::cmp::Ordering::Greater
        } else {
            b.0.cmp(&a.0)
        }
    });

    versions.into_iter().map(|(_, path)| path).collect()
}

fn resolve_pi_in_mise_tool_dir(tool_dir: &Path) -> Option<PathBuf> {
    for preferred in ["global", "latest"] {
        let dir = tool_dir.join(preferred);
        if dir.is_dir()
            && let Some(bin) = find_pi_in_version_dir(&dir)
        {
            return Some(bin);
        }
    }

    sorted_version_dirs(tool_dir)
        .into_iter()
        .find_map(|path| find_pi_in_version_dir(&path))
}

fn resolve_mise_installed_pi_in(mise_root: &Path) -> Option<PathBuf> {
    let installs_dir = mise_root.join("installs");

    // 1. Direct `mise use pi`
    if let Some(bin) = resolve_pi_in_mise_tool_dir(&installs_dir.join("pi")) {
        return Some(bin);
    }

    // 2. `mise use npm:@mariozechner/pi-coding-agent` or `npm:@earendil-works/pi-coding-agent`
    if let Ok(entries) = std::fs::read_dir(&installs_dir) {
        let mut npm_dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_dir() {
                    return None;
                }
                let lower = entry.file_name().to_str()?.to_ascii_lowercase();
                if lower.starts_with("npm-") && lower.contains("pi-coding-agent") {
                    Some(path)
                } else {
                    None
                }
            })
            .collect();
        npm_dirs.sort();
        if let Some(bin) = npm_dirs
            .into_iter()
            .find_map(|dir| resolve_pi_in_mise_tool_dir(&dir))
        {
            return Some(bin);
        }
    }

    // 3. `npm i -g` inside a `mise`-managed Node installation
    resolve_pi_in_mise_tool_dir(&installs_dir.join("node"))
}

fn unwrap_mise_shim(path: &Path) -> Option<PathBuf> {
    let shims_dir = path.parent()?;
    if !shims_dir
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("shims")
    {
        return None;
    }
    let mise_dir = shims_dir.parent()?;
    if !mise_dir
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("mise")
    {
        return None;
    }
    resolve_mise_installed_pi_in(mise_dir)
}

#[allow(dead_code)]
fn unwrap_scoop_shim(path: &Path) -> Option<PathBuf> {
    let ext = path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("exe") {
        return None;
    }
    let shim_file = path.with_extension("shim");
    if !shim_file.is_file() {
        return None;
    }
    let content = std::fs::read_to_string(&shim_file).ok()?;
    let mut target_path: Option<String> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if key == "args" && !val.is_empty() {
            return None;
        }
        if key == "path" {
            let unquoted = val
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(val)
                .trim();
            if !unquoted.is_empty() {
                target_path = Some(unquoted.to_string());
            }
        }
    }
    let raw = target_path?;
    let candidate = PathBuf::from(&raw);
    let resolved = if candidate.is_relative() {
        path.parent().map(|p| p.join(&candidate)).unwrap_or(candidate)
    } else {
        candidate
    };
    resolved.is_file().then_some(resolved)
}

fn unwrap_known_shim(path: &Path) -> PathBuf {
    if let Some(target) = unwrap_mise_shim(path) {
        return target;
    }
    #[cfg(windows)]
    if let Some(target) = unwrap_scoop_shim(path) {
        return target;
    }
    path.to_path_buf()
}

fn resolve_mise_installed_pi() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data_dir) = std::env::var_os("MISE_DATA_DIR").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(data_dir));
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            roots.push(PathBuf::from(local).join("mise"));
        }
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            roots.push(PathBuf::from(home).join("AppData").join("Local").join("mise"));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            roots.push(PathBuf::from(xdg).join("mise"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join(".local").join("share").join("mise"));
        }
    }
    roots
        .into_iter()
        .find_map(|root| resolve_mise_installed_pi_in(&root))
}

fn resolve_pi_in_node_versions_dir(versions_dir: &Path, nested_rel: Option<&str>) -> Option<PathBuf> {
    sorted_version_dirs(versions_dir)
        .into_iter()
        .find_map(|ver_dir| {
            let base = match nested_rel {
                Some(rel) => ver_dir.join(rel),
                None => ver_dir,
            };
            find_pi_in_version_dir(&base)
        })
}

#[cfg(windows)]
fn is_windows_apps_alias(path: &Path) -> bool {
    path.to_string_lossy()
        .to_ascii_lowercase()
        .contains("\\windowsapps\\")
}

fn resolve_pi_in_dir(dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["pi.exe", "pi.cmd", "pi.bat"];
    #[cfg(not(windows))]
    let names = ["pi"];

    for name in names {
        let candidate = dir.join(name);
        #[cfg(windows)]
        if is_windows_apps_alias(&candidate) {
            continue;
        }
        if candidate.is_file() {
            return Some(unwrap_known_shim(&candidate));
        }
    }
    None
}

fn resolve_pi_from_fallback_roots() -> Option<PathBuf> {
    if let Some(mise_pi) = resolve_mise_installed_pi() {
        return Some(mise_pi);
    }

    let env_dir = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = env_dir("USERPROFILE").or_else(|| env_dir("HOME"));

    #[cfg(windows)]
    {
        let mut direct_dirs: Vec<PathBuf> = Vec::new();
        if let Some(appdata) = env_dir("APPDATA") {
            direct_dirs.push(appdata.join("npm"));
        }
        if let Some(h) = &home {
            direct_dirs.push(h.join("AppData").join("Roaming").join("npm"));
        }
        if let Some(pnpm) = env_dir("PNPM_HOME") {
            direct_dirs.push(pnpm);
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            direct_dirs.push(local.join("pnpm"));
        }
        if let Some(volta) = env_dir("VOLTA_HOME") {
            direct_dirs.push(volta.join("bin"));
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            direct_dirs.push(local.join("Volta").join("bin"));
        }
        if let Some(bun) = env_dir("BUN_INSTALL") {
            direct_dirs.push(bun.join("bin"));
        }
        if let Some(h) = &home {
            direct_dirs.push(h.join(".bun").join("bin"));
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            direct_dirs.push(local.join("Yarn").join("bin"));
        }
        if let Some(nvm_symlink) = env_dir("NVM_SYMLINK") {
            direct_dirs.push(nvm_symlink);
        }
        if let Some(fnm_multi) = env_dir("FNM_MULTISHELL_PATH") {
            direct_dirs.push(fnm_multi);
        }

        if let Some(found) = direct_dirs.iter().find_map(|dir| resolve_pi_in_dir(dir)) {
            return Some(found);
        }

        if let Some(nvm_home) = env_dir("NVM_HOME")
            && let Some(found) = resolve_pi_in_node_versions_dir(&nvm_home, None)
        {
            return Some(found);
        }
        if let Some(appdata) = env_dir("APPDATA")
            && let Some(found) =
                resolve_pi_in_node_versions_dir(&appdata.join("fnm").join("node-versions"), Some("installation"))
        {
            return Some(found);
        }
        if let Some(local) = env_dir("LOCALAPPDATA")
            && let Some(found) =
                resolve_pi_in_node_versions_dir(&local.join("fnm").join("node-versions"), Some("installation"))
        {
            return Some(found);
        }

        let mut scoop_and_local_dirs = Vec::new();
        if let Some(scoop) = env_dir("SCOOP") {
            scoop_and_local_dirs.push(scoop.join("shims"));
        }
        if let Some(h) = &home {
            scoop_and_local_dirs.push(h.join("scoop").join("shims"));
            scoop_and_local_dirs.push(h.join(".local").join("bin"));
        }
        if let Some(found) = scoop_and_local_dirs
            .iter()
            .find_map(|dir| resolve_pi_in_dir(dir))
        {
            return Some(found);
        }
    }

    #[cfg(not(windows))]
    {
        let mut direct_dirs: Vec<PathBuf> = vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ];
        if let Some(volta) = env_dir("VOLTA_HOME") {
            direct_dirs.push(volta.join("bin"));
        }
        if let Some(h) = &home {
            direct_dirs.push(h.join(".volta").join("bin"));
        }
        if let Some(bun) = env_dir("BUN_INSTALL") {
            direct_dirs.push(bun.join("bin"));
        }
        if let Some(h) = &home {
            direct_dirs.push(h.join(".bun").join("bin"));
        }
        if let Some(pnpm) = env_dir("PNPM_HOME") {
            direct_dirs.push(pnpm);
        }
        if let Some(h) = &home {
            direct_dirs.push(h.join("Library").join("pnpm"));
            direct_dirs.push(h.join(".local").join("share").join("pnpm"));
            direct_dirs.push(h.join(".npm-global").join("bin"));
            direct_dirs.push(h.join(".yarn").join("bin"));
            direct_dirs.push(h.join(".local").join("bin"));
        }

        if let Some(found) = direct_dirs.iter().find_map(|dir| resolve_pi_in_dir(dir)) {
            return Some(found);
        }

        let nvm_versions = env_dir("NVM_DIR")
            .map(|d| d.join("versions").join("node"))
            .or_else(|| home.as_ref().map(|h| h.join(".nvm").join("versions").join("node")));
        if let Some(dir) = nvm_versions
            && let Some(found) = resolve_pi_in_node_versions_dir(&dir, None)
        {
            return Some(found);
        }
        if let Some(h) = &home {
            for fnm_versions in [
                h.join("Library")
                    .join("Application Support")
                    .join("fnm")
                    .join("node-versions"),
                h.join(".local").join("share").join("fnm").join("node-versions"),
            ] {
                if let Some(found) = resolve_pi_in_node_versions_dir(&fnm_versions, Some("installation")) {
                    return Some(found);
                }
            }
            if let Some(found) = resolve_pi_in_dir(&h.join(".local").join("share").join("mise").join("shims")) {
                return Some(found);
            }
        }
    }

    None
}

/// Where the `pi` binary might live when GUI PATH misses it.
pub fn resolve_pi_program() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("AITOOLPLUS_CLI_PI")
        && PathBuf::from(&path).is_file()
    {
        return Some(PathBuf::from(path));
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let where_exe = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("where.exe");
        let mut cmd = Command::new(where_exe);
        cmd.arg("$PATH:pi")
            .env("PATH", crate::local_env::effective_path())
            .creation_flags(0x0800_0000);
        if let Ok(found) = cmd.output()
            && found.status.success()
        {
            for line in crate::local_env::decode_command_output(&found.stdout).lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let candidate = PathBuf::from(trimmed);
                if is_windows_apps_alias(&candidate) {
                    continue;
                }
                let resolved = if candidate.extension().is_none() {
                    ["cmd", "exe", "bat"]
                        .into_iter()
                        .map(|ext| candidate.with_extension(ext))
                        .find(|p| p.is_file())
                        .unwrap_or(candidate)
                } else {
                    candidate
                };
                if resolved.is_file() && !is_windows_apps_alias(&resolved) {
                    return Some(unwrap_known_shim(&resolved));
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(found) = Command::new("which").arg("pi").output()
            && found.status.success()
            && let Some(candidate) = String::from_utf8_lossy(&found.stdout)
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(PathBuf::from)
            && candidate.is_file()
        {
            return Some(unwrap_known_shim(&candidate));
        }
    }

    resolve_pi_from_fallback_roots()
}

fn pi_root(paths: &Paths) -> PathBuf {
    paths.tool_root(ToolId::Pi)
}

pub fn extensions_path(paths: &Paths) -> PathBuf {
    pi_root(paths).join("extensions")
}

fn build_path_env_for_program(program: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_part = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        #[cfg(windows)]
        let key = trimmed.to_ascii_lowercase();
        #[cfg(not(windows))]
        let key = trimmed.to_string();
        if seen.insert(key) {
            parts.push(trimmed.to_string());
        }
    };

    if let Some(parent) = program.parent() {
        let parent_str = parent.to_string_lossy();
        push_part(&parent_str);
    }

    #[cfg(windows)]
    {
        let effective = crate::local_env::effective_path();
        for part in effective.split(';') {
            push_part(part);
        }
        parts.join(";")
    }

    #[cfg(not(windows))]
    {
        if let Ok(path) = std::env::var("PATH") {
            for part in path.split(':') {
                push_part(part);
            }
        }
        for fixed in ["/opt/homebrew/bin", "/usr/local/bin"] {
            push_part(fixed);
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let h = PathBuf::from(home);
            for rel in [
                ".local/bin",
                ".bun/bin",
                ".volta/bin",
                ".npm-global/bin",
                ".local/share/mise/shims",
            ] {
                let p = h.join(rel);
                push_part(&p.to_string_lossy());
            }
        }
        parts.join(":")
    }
}

/// Run a `pi` subcommand against the runtime root using a resolved program binary.
fn run_pi_with_program(
    program: &Path,
    paths: &Paths,
    args: &[&str],
) -> Result<(String, Vec<String>), String> {
    let cli_label = program.display().to_string();
    let root = pi_root(paths);
    let path_env = build_path_env_for_program(program);

    let run = |args: &[&str]| -> Result<String, String> {
        let mut cmd = crate::local_env::build_tool_command(program, args, &path_env);
        cmd.env("PI_CODING_AGENT_DIR", &root)
            .env("NPM_CONFIG_LEGACY_PEER_DEPS", "true");
        let output = cmd
            .output()
            .map_err(|e| format!("Failed to run Pi command: {e}\npi_cli={cli_label}"))?;
        let stdout = crate::local_env::decode_command_output(&output.stdout);
        if output.status.success() {
            Ok(stdout)
        } else {
            let stderr = crate::local_env::decode_command_output(&output.stderr)
                .trim()
                .to_string();
            let msg = if stderr.is_empty() {
                stdout.trim().to_string()
            } else {
                stderr
            };
            Err(format!("{msg}\npi_cli={cli_label}"))
        }
    };

    let used: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    match run(args) {
        Ok(out) => Ok((out, used)),
        Err(err) if args.contains(&"--no-approve") && is_unknown_no_approve_error(&err) => {
            // Old pi builds don't know --no-approve; retry without it.
            let fallback: Vec<&str> = args
                .iter()
                .copied()
                .filter(|a| *a != "--no-approve" && *a != "-na")
                .collect();
            let used: Vec<String> = fallback.iter().map(|s| s.to_string()).collect();
            Ok((run(&fallback)?, used))
        }
        Err(err) => Err(err),
    }
}

/// Run a `pi` subcommand against the runtime root. Returns (stdout, args).
fn run_pi(paths: &Paths, args: &[&str]) -> Result<(String, Vec<String>), String> {
    let program = resolve_pi_program().ok_or_else(|| {
        "未找到 pi CLI。请先安装：npm i -g @mariozechner/pi-coding-agent".to_string()
    })?;
    run_pi_with_program(&program, paths, args)
}

fn is_unknown_no_approve_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    let unknown = lower.contains("unknown option")
        || lower.contains("unknown argument")
        || lower.contains("unrecognized option");
    let no_approve = lower.contains("--no-approve")
        || lower.contains("-no-approve")
        || lower.contains("'-na'")
        || lower.contains("\"-na\"")
        || lower
            .split_whitespace()
            .any(|t| t.trim_matches(|c| c == '\'' || c == '"' || c == ',' || c == '.') == "-na");
    unknown && no_approve
}

fn is_cli_package_source(source: &str) -> bool {
    let lower = source.trim().to_ascii_lowercase();
    ["npm:", "file:", "github:", "git:", "http:", "https:"]
        .iter()
        .any(|p| lower.starts_with(p))
}

pub fn is_protected_local_extension(source: &str) -> bool {
    let s = source.trim();
    s.starts_with("pi-deck-") || s.starts_with("ai-toolbox-")
}

/// Parse `pi list` output (User packages: / Project packages: sections).
fn parse_list_output(raw: &str) -> Vec<PiExtensionSummary> {
    let mut result = Vec::new();
    let mut scope = PiExtensionScope::Unknown;
    let mut pending: Option<usize> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("User packages:") {
            scope = PiExtensionScope::User;
            pending = None;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("Project packages:") {
            scope = PiExtensionScope::Project;
            pending = None;
            continue;
        }
        if is_cli_package_source(trimmed) {
            result.push(PiExtensionSummary {
                id: format!("{}:{}", scope_id(scope), trimmed),
                source: trimmed.to_string(),
                scope,
                kind: PiExtensionKind::Package,
                path: None,
                built_in: false,
                current_version: None,
                latest_version: None,
                update_available: false,
            });
            pending = Some(result.len() - 1);
            continue;
        }
        if let Some(idx) = pending
            && result[idx].path.is_none()
        {
            // the line after a package source is its install path
            let candidate = Path::new(trimmed);
            if candidate.is_absolute() || trimmed.contains("node_modules") {
                result[idx].path = Some(trimmed.to_string());
            }
        }
    }
    result
}

fn scope_id(scope: PiExtensionScope) -> &'static str {
    match scope {
        PiExtensionScope::User => "user",
        PiExtensionScope::Project => "project",
        PiExtensionScope::Unknown => "unknown",
    }
}

/// Scan local `.ts` / `<dir>/index.ts` extensions under `<root>/extensions`.
pub fn scan_local_extensions(extensions_path: &Path) -> Result<Vec<PiExtensionSummary>, String> {
    let entries = match std::fs::read_dir(extensions_path) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => {
            return Err(format!(
                "Failed to read Pi extensions directory {}: {e}",
                extensions_path.display()
            ));
        }
    };

    let mut result = vec![];
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        if file_name.starts_with('.') || file_name == "node_modules" || file_name.ends_with(".d.ts")
        {
            continue;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let (source, kind) = if file_type.is_file() && file_name.ends_with(".ts") {
            (file_name.to_string(), PiExtensionKind::LocalFile)
        } else if file_type.is_dir() && path.join("index.ts").is_file() {
            (file_name.to_string(), PiExtensionKind::LocalDirectory)
        } else {
            continue;
        };
        let (built_in, current_version, latest_version, update_available) =
            if let Some(spec) = crate::pi_runtime::find_builtin_pi_extension(&source) {
                let ver = std::fs::read_to_string(path.join("index.ts"))
                    .ok()
                    .and_then(|c| crate::pi_runtime::parse_extension_version(&c));
                let bundled = spec.version.to_string();
                let has_upd = ver.as_deref() != Some(spec.version);
                (true, ver, Some(bundled), has_upd)
            } else {
                (is_protected_local_extension(&source), None, None, false)
            };
        result.push(PiExtensionSummary {
            id: format!("local:{source}"),
            source,
            scope: PiExtensionScope::User,
            kind,
            path: Some(path.to_string_lossy().to_string()),
            built_in,
            current_version,
            latest_version,
            update_available,
        });
    }
    result.sort_by(|a, b| a.source.cmp(&b.source));
    Ok(result)
}

/// Parse `npm:name` / `npm:@scope/name` (+ optional `@version` pin).
pub fn parse_npm_package_source(source: &str) -> Option<(String, Option<String>)> {
    let trimmed = source.trim();
    let without_prefix = trimmed.strip_prefix("npm:")?;
    if without_prefix.is_empty() {
        return None;
    }
    if let Some(rest) = without_prefix.strip_prefix('@') {
        let (name_part, version_part) = match rest.rsplit_once('@') {
            Some((name, version)) if name.contains('/') => (name, Some(version)),
            _ => (rest, None),
        };
        if name_part.is_empty() || !name_part.contains('/') {
            return None;
        }
        let package = format!("@{name_part}");
        let pinned = version_part
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(String::from);
        return Some((package, pinned));
    }
    let (name_part, version_part) = match without_prefix.rsplit_once('@') {
        Some((name, version)) if !name.is_empty() => (name, Some(version)),
        _ => (without_prefix, None),
    };
    if name_part.is_empty() || name_part.contains('/') {
        return None;
    }
    let pinned = version_part
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from);
    Some((name_part.to_string(), pinned))
}

/// Loose semver-ish comparison: is `latest` newer than `current`?
pub fn is_version_newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let l = parse(latest);
    let c = parse(current);
    if l.is_empty() || c.is_empty() {
        return latest.trim() != current.trim() && !latest.trim().is_empty();
    }
    for i in 0..l.len().max(c.len()) {
        let a = l.get(i).copied().unwrap_or(0);
        let b = c.get(i).copied().unwrap_or(0);
        if a > b {
            return true;
        }
        if a < b {
            return false;
        }
    }
    false
}

/// npm registry `dist-tags.latest` lookup for unpinned packages.
pub fn fetch_npm_latest_version(package: &str) -> Result<String, String> {
    let url = format!("https://registry.npmjs.org/-/package/{package}/dist-tags");
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(8))
        .build();
    let response = agent
        .get(&url)
        .call()
        .map_err(|e| format!("npm registry lookup failed: {e}"))?;
    let body: Value = response
        .into_json()
        .map_err(|e| format!("npm registry parse failed: {e}"))?;
    body.get("latest")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| "no latest tag".into())
}

/// Local extension list: `pi list` packages + local extensions + installed
/// versions. Invokes external processes, so call from background thread/task.
pub fn list_extensions(paths: &Paths) -> Result<PiExtensionListResult, String> {
    let program = resolve_pi_program();
    let cli_path = program.as_ref().map(|p| p.display().to_string());
    let cli_version = program
        .as_ref()
        .and_then(|p| run_pi_with_program(p, paths, &["--version"]).ok())
        .map(|(out, _)| out.lines().next().unwrap_or("").trim().to_string())
        .filter(|v| !v.is_empty());

    let prog = program.ok_or_else(|| {
        "未找到 pi CLI。请先安装：npm i -g @mariozechner/pi-coding-agent".to_string()
    })?;

    let mut extensions = match run_pi_with_program(&prog, paths, &["list", "--no-approve"]) {
        Ok((out, _)) => parse_list_output(&out),
        Err(e) => {
            tracing::warn!(error = %e, "Failed to list Pi extensions");
            return Err(e);
        }
    };
    extensions.retain(|e| e.kind == PiExtensionKind::Package);

    // enrich current versions from installed package.json
    extensions = extensions
        .into_iter()
        .map(|mut e| {
            if let Some(path) = e.path.as_deref()
                && let Ok(pkg) = std::fs::read_to_string(Path::new(path).join("package.json"))
                && let Ok(v) = serde_json::from_str::<Value>(&pkg)
                && let Some(version) = v.get("version").and_then(Value::as_str)
            {
                e.current_version = Some(version.to_string());
            }
            e
        })
        .collect();

    // local extensions merge in
    let mut locals = scan_local_extensions(&extensions_path(paths))?;
    extensions.append(&mut locals);

    Ok(PiExtensionListResult {
        extensions,
        cli_path,
        cli_version,
    })
}

/// Network phase: enrich an already-fast local list with npm latest
/// versions. Call this from a background executor, never from GPUI render().
pub fn check_extension_updates(result: &mut PiExtensionListResult) -> usize {
    let mut available = 0;
    for extension in &mut result.extensions {
        if extension.kind == PiExtensionKind::Package
            && let Some((package, None)) = parse_npm_package_source(&extension.source)
            && let Ok(latest) = fetch_npm_latest_version(&package)
        {
            if let Some(current) = extension.current_version.as_deref()
                && is_version_newer(&latest, current)
            {
                extension.update_available = true;
                available += 1;
            }
            extension.latest_version = Some(latest);
        }
    }
    available
}

/// `pi install <source>` for a package extension.
pub fn install_extension(paths: &Paths, source: &str) -> Result<Vec<String>, String> {
    let (out, args) = run_pi(paths, &["install", source, "--no-approve"])?;
    let _ = out;
    Ok(args)
}

/// `pi remove <source>`.
pub fn remove_extension(paths: &Paths, source: &str) -> Result<Vec<String>, String> {
    let (out, args) = run_pi(paths, &["remove", source, "--no-approve"])?;
    let _ = out;
    Ok(args)
}

/// `pi update <source>` (or all when source is None).
pub fn update_extension(paths: &Paths, source: Option<&str>) -> Result<Vec<String>, String> {
    let mut args = vec!["update".to_string()];
    if let Some(src) = source {
        args.push(src.to_string());
    }
    args.push("--no-approve".into());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (out, used) = run_pi(paths, &refs)?;
    let _ = out;
    Ok(used)
}

/// `settings.json.packages` preservation: the Other-Settings view hides it.
pub fn hide_packages_from_other_settings(settings: &mut Value) {
    if let Some(obj) = settings.as_object_mut() {
        obj.remove("packages");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pi_list_output() {
        let raw = "User packages:\n  npm:pi-subagents\n    C:\\Users\\u\\.pi\\agent\\npm\\node_modules\\pi-subagents\n  npm:pi-goal\n    C:\\Users\\u\\.pi\\agent\\npm\\node_modules\\pi-goal\nProject packages:\n  npm:local-tool\n";
        let parsed = parse_list_output(raw);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].source, "npm:pi-subagents");
        assert_eq!(parsed[0].scope, PiExtensionScope::User);
        assert!(parsed[0].path.as_deref().unwrap().contains("node_modules"));
        assert_eq!(parsed[2].scope, PiExtensionScope::Project);
    }

    #[test]
    fn local_scan_finds_ts_and_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let ext = dir.path().join("extensions");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("my-tool.ts"), "// ext").unwrap();
        std::fs::create_dir_all(ext.join("my-pack")).unwrap();
        std::fs::write(ext.join("my-pack").join("index.ts"), "// ext").unwrap();
        std::fs::create_dir_all(ext.join("node_modules")).unwrap();
        std::fs::write(ext.join("skip.d.ts"), "skip").unwrap();

        let found = scan_local_extensions(&ext).unwrap();
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .any(|e| e.source == "my-tool.ts" && e.kind == PiExtensionKind::LocalFile)
        );
        assert!(
            found
                .iter()
                .any(|e| e.source == "my-pack" && e.kind == PiExtensionKind::LocalDirectory)
        );
        assert!(
            !found
                .iter()
                .any(|e| e.source.contains("node_modules") || e.source.contains(".d.ts"))
        );
    }

    #[test]
    fn protected_prefixes() {
        assert!(is_protected_local_extension("pi-deck-mcp"));
        assert!(is_protected_local_extension("ai-toolbox-something"));
        assert!(!is_protected_local_extension("my-ext"));
    }

    #[test]
    fn npm_source_parsing() {
        assert_eq!(
            parse_npm_package_source("npm:pi-subagents"),
            Some(("pi-subagents".into(), None))
        );
        assert_eq!(
            parse_npm_package_source("npm:pi-subagents@1.2.3"),
            Some(("pi-subagents".into(), Some("1.2.3".into())))
        );
        assert_eq!(
            parse_npm_package_source("npm:@scope/name"),
            Some(("@scope/name".into(), None))
        );
        assert_eq!(
            parse_npm_package_source("npm:@scope/name@2.0.0"),
            Some(("@scope/name".into(), Some("2.0.0".into())))
        );
        // pinned versions must not trigger latest lookups
        let (_, pinned) = parse_npm_package_source("npm:pi-goal@0.9.1").unwrap();
        assert_eq!(pinned, Some("0.9.1".into()));
        assert!(parse_npm_package_source("github:foo/bar").is_none());
        assert!(parse_npm_package_source("npm:").is_none());
    }

    #[test]
    fn version_compare() {
        assert!(is_version_newer("1.3.0", "1.2.9"));
        assert!(!is_version_newer("1.2.9", "1.3.0"));
        assert!(is_version_newer("0.80.6", "0.80.5"));
        assert!(!is_version_newer("0.80.6", "0.80.6"));
        assert!(is_version_newer("2.0", "1.9.9"));
        assert!(is_version_newer("v1.1", "1.0"));
    }

    #[test]
    fn no_approve_error_detection() {
        assert!(is_unknown_no_approve_error(
            "Error: Unknown option --no-approve for \"list\""
        ));
        assert!(is_unknown_no_approve_error("unknown argument '-na'"));
        assert!(!is_unknown_no_approve_error("some other error"));
    }

    #[test]
    fn other_settings_hides_packages() {
        let mut settings = serde_json::json!({
            "packages": ["npm:pi-goal"],
            "defaultProvider": "anthropic",
            "theme": "dark"
        });
        hide_packages_from_other_settings(&mut settings);
        assert!(settings.get("packages").is_none());
        assert_eq!(settings["defaultProvider"], "anthropic");
        assert_eq!(settings["theme"], "dark");
    }

    #[test]
    fn unwraps_mise_shim_to_direct_global_or_latest_binary() {
        let dir = tempfile::tempdir().unwrap();
        let mise_root = dir.path().join("mise");
        let shim_dir = mise_root.join("shims");
        let global_dir = mise_root.join("installs").join("pi").join("global");
        let latest_dir = mise_root.join("installs").join("pi").join("latest");
        std::fs::create_dir_all(&shim_dir).unwrap();
        std::fs::create_dir_all(&global_dir).unwrap();
        std::fs::create_dir_all(&latest_dir).unwrap();

        #[cfg(windows)]
        let bin_name = "pi.exe";
        #[cfg(not(windows))]
        let bin_name = "pi";

        let shim_bin = shim_dir.join(bin_name);
        let global_bin = global_dir.join(bin_name);
        let latest_bin = latest_dir.join(bin_name);
        std::fs::write(&shim_bin, b"shim").unwrap();
        std::fs::write(&global_bin, b"global").unwrap();
        std::fs::write(&latest_bin, b"latest").unwrap();

        assert_eq!(unwrap_mise_shim(&shim_bin), Some(global_bin.clone()));

        std::fs::remove_file(&global_bin).unwrap();
        assert_eq!(unwrap_mise_shim(&shim_bin), Some(latest_bin));
        assert!(unwrap_mise_shim(&mise_root.join("other").join(bin_name)).is_none());
    }

    #[test]
    fn resolves_highest_mise_version_dir_when_no_global_or_latest() {
        let dir = tempfile::tempdir().unwrap();
        let mise_root = dir.path().join("mise");
        let v_old = mise_root.join("installs").join("pi").join("1.6.0");
        let v_new = mise_root.join("installs").join("pi").join("1.7.0");
        std::fs::create_dir_all(&v_old).unwrap();
        std::fs::create_dir_all(&v_new).unwrap();

        #[cfg(windows)]
        let bin_name = "pi.exe";
        #[cfg(not(windows))]
        let bin_name = "pi";

        std::fs::write(v_old.join(bin_name), b"1.6").unwrap();
        let newest = v_new.join(bin_name);
        std::fs::write(&newest, b"1.7").unwrap();

        assert_eq!(resolve_mise_installed_pi_in(&mise_root), Some(newest));
    }

    #[test]
    fn unwraps_mise_shim_for_npm_backend_and_mise_node_installs() {
        #[cfg(windows)]
        let bin_name = "pi.cmd";
        #[cfg(not(windows))]
        let bin_name = "pi";

        // Case 1: `mise use npm:@mariozechner/pi-coding-agent`
        let dir1 = tempfile::tempdir().unwrap();
        let mise1 = dir1.path().join("mise");
        let shim1 = mise1.join("shims").join(bin_name);
        let npm_bin = mise1
            .join("installs")
            .join("npm-mariozechner-pi-coding-agent")
            .join("1.7.0")
            .join("bin")
            .join(bin_name);
        std::fs::create_dir_all(shim1.parent().unwrap()).unwrap();
        std::fs::create_dir_all(npm_bin.parent().unwrap()).unwrap();
        std::fs::write(&shim1, b"shim").unwrap();
        std::fs::write(&npm_bin, b"pi").unwrap();
        assert_eq!(unwrap_mise_shim(&shim1), Some(npm_bin));

        // Case 2: `npm i -g` inside `mise`-managed Node (`installs/node/24.19.0`)
        let dir2 = tempfile::tempdir().unwrap();
        let mise2 = dir2.path().join("mise");
        let shim2 = mise2.join("shims").join(bin_name);
        #[cfg(windows)]
        let node_pi = mise2
            .join("installs")
            .join("node")
            .join("24.19.0")
            .join(bin_name);
        #[cfg(not(windows))]
        let node_pi = mise2
            .join("installs")
            .join("node")
            .join("24.19.0")
            .join("bin")
            .join(bin_name);
        std::fs::create_dir_all(shim2.parent().unwrap()).unwrap();
        std::fs::create_dir_all(node_pi.parent().unwrap()).unwrap();
        std::fs::write(&shim2, b"shim").unwrap();
        std::fs::write(&node_pi, b"pi").unwrap();
        assert_eq!(unwrap_mise_shim(&shim2), Some(node_pi));
    }

    #[test]
    fn unwraps_scoop_shim_only_when_no_extra_args() {
        let dir = tempfile::tempdir().unwrap();
        let shims = dir.path().join("shims");
        let real_dir = dir.path().join("apps").join("pi").join("current");
        std::fs::create_dir_all(&shims).unwrap();
        std::fs::create_dir_all(&real_dir).unwrap();

        let shim_exe = shims.join("pi.exe");
        let real_exe = real_dir.join("pi.exe");
        std::fs::write(&shim_exe, b"shim").unwrap();
        std::fs::write(&real_exe, b"real").unwrap();

        std::fs::write(
            shims.join("pi.shim"),
            format!("path = \"{}\"\n", real_exe.display()),
        )
        .unwrap();
        assert_eq!(unwrap_scoop_shim(&shim_exe), Some(real_exe.clone()));

        std::fs::write(
            shims.join("pi.shim"),
            format!("path = \"{}\"\nargs = --flag\n", real_exe.display()),
        )
        .unwrap();
        assert!(unwrap_scoop_shim(&shim_exe).is_none());
    }

    #[test]
    fn resolves_pi_in_nvm_and_fnm_node_version_dirs() {
        #[cfg(windows)]
        let bin_name = "pi.cmd";
        #[cfg(not(windows))]
        let bin_name = "pi";

        // nvm style: versions/v20.11.0/bin/pi & versions/v22.14.0/bin/pi
        let nvm_dir = tempfile::tempdir().unwrap();
        let old_bin = nvm_dir.path().join("v20.11.0").join("bin").join(bin_name);
        let new_bin = nvm_dir.path().join("v22.14.0").join("bin").join(bin_name);
        std::fs::create_dir_all(old_bin.parent().unwrap()).unwrap();
        std::fs::create_dir_all(new_bin.parent().unwrap()).unwrap();
        std::fs::write(&old_bin, b"old").unwrap();
        std::fs::write(&new_bin, b"new").unwrap();
        assert_eq!(
            resolve_pi_in_node_versions_dir(nvm_dir.path(), None),
            Some(new_bin)
        );

        // fnm style: node-versions/v22.14.0/installation/(bin/)pi
        let fnm_dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let fnm_new = fnm_dir
            .path()
            .join("v22.14.0")
            .join("installation")
            .join(bin_name);
        #[cfg(not(windows))]
        let fnm_new = fnm_dir
            .path()
            .join("v22.14.0")
            .join("installation")
            .join("bin")
            .join(bin_name);
        let fnm_old = fnm_dir
            .path()
            .join("v18.0.0")
            .join("installation")
            .join("bin")
            .join(bin_name);
        std::fs::create_dir_all(fnm_old.parent().unwrap()).unwrap();
        std::fs::create_dir_all(fnm_new.parent().unwrap()).unwrap();
        std::fs::write(&fnm_old, b"old").unwrap();
        std::fs::write(&fnm_new, b"new").unwrap();
        assert_eq!(
            resolve_pi_in_node_versions_dir(fnm_dir.path(), Some("installation")),
            Some(fnm_new)
        );
    }

    #[test]
    fn build_path_env_prepends_program_parent_dir() {
        let dir = tempfile::tempdir().unwrap();
        let bin_dir = dir.path().join("custom-node-bin");
        let prog = bin_dir.join("pi.cmd");
        let built = build_path_env_for_program(&prog);
        #[cfg(windows)]
        let first = built.split(';').next().unwrap();
        #[cfg(not(windows))]
        let first = built.split(':').next().unwrap();
        assert_eq!(Path::new(first), bin_dir.as_path());
    }
}

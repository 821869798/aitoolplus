//! Localhost HTTP API + Thin Discovery Skill + Redacted Call History for AI ToolPlus (no MCP).
//!
//! Modeled after MioWire's `agent_api`:
//! - Loopback-only HTTP/1.1 binding across dynamic port range `47340..=47349`
//!   (or fixed `AITOOLPLUS_AI_API_PORT` env override), protected against DNS rebinding
//!   and browser CSRF via strict loopback `Host` / `Origin` checks + `instance_id`.
//! - Default OFF (`settings.ai_api_enabled == false`): zero listener threads, zero
//!   dispatcher tasks, zero open ports, zero runtime memory overhead when disabled.
//! - Capability discovery (`/api/ai/health`, `/api/ai/scope`, `/api/ai/capabilities`,
//!   `/api/ai/capabilities/recommend?intent=...`, `/api/ai/capabilities/{name}`)
//!   plus two-phase `/api/ai/invoke?mode=dryRun` & `/api/ai/invoke`.
//! - Ultra-thin static `SKILL.md` + managed `.aitoolplus-skill` marker across
//!   `~/.agents/skills/aitoolplus` and detected client directories (4 states:
//!   `current`, `outdated`, `not_installed`, `unmanaged`).
//! - 100-entry strictly redacted HTTP call history ring buffer (`ApiHistoryEntry`).

use std::collections::{HashMap, VecDeque};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::Duration;

use serde::Serialize;

pub mod capabilities;
pub mod dispatch;
mod server;
pub mod skill;

#[allow(unused_imports)]
pub use server::redact_value;
pub use skill::render_skill_markdown;
use skill::{
    SkillInspection, active_port_range_label, candidate_ports, inspect_all_skill_targets,
    install_skill_at, random_hex, resolve_custom_skill_dir, resolve_target_dir_by_id,
    uninstall_skill_at,
};

pub const PORT_RANGE_START: u16 = 47340;
pub const PORT_RANGE_END: u16 = 47349;
pub const ENV_PORT_VAR: &str = "AITOOLPLUS_AI_API_PORT";
pub const SKILL_MARKER: &str = "aitoolplus managed AI skill v1";
pub const SKILL_MARKER_FILE: &str = ".aitoolplus-skill";
const HISTORY_CAPACITY: usize = 100;
const MAX_HISTORY_DETAIL_BYTES: usize = 16 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 1024 * 1024;
const DISPATCH_TIMEOUT: Duration = Duration::from_secs(15);
const SOCKET_IO_TIMEOUT: Duration = Duration::from_secs(5);

/// Installation status of AI ToolPlus Skill for a single AI client directory.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillTargetStatus {
    pub id: String,
    pub label: String,
    pub recommended: bool,
    pub detected: bool,
    pub installed: bool,
    pub current: bool,
    pub managed: bool,
    pub state: String,
    pub message: String,
    pub display_path: String,
    pub dir: String,
    pub file: String,
}

/// Current listener state, Skill status, and history counters.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentApiStatus {
    pub enabled: bool,
    pub running: bool,
    pub bound_port: u32,
    pub port_range: String,
    pub base_url: String,
    pub instance_id: String,
    pub skill_installed: bool,
    pub skill_current: bool,
    pub skill_managed: bool,
    pub skill_state: String,
    pub skill_message: String,
    pub skill_dir: String,
    pub skill_path: String,
    pub skill_targets: Vec<SkillTargetStatus>,
    pub history_count: u32,
    pub history_seq: u32,
    pub last_error: Option<String>,
}

/// Incoming HTTP capability or scope request queued for live AppStore dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentApiRequest {
    pub id: u32,
    pub tool: String,
    pub mode: String,
    pub args_json: String,
}

/// Result of an enable/disable or Skill install/uninstall action.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentApiActionResult {
    pub ok: bool,
    pub message: String,
    pub status: AgentApiStatus,
}

/// Single HTTP call history entry recorded on AI ToolPlus's local AI API.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApiHistoryEntry {
    pub request_id: String,
    pub timestamp_ms: f64,
    pub method: String,
    pub route: String,
    pub capability: Option<String>,
    pub target: Option<String>,
    pub status: u32,
    pub duration_ms: u32,
    pub request_detail: String,
    pub response_detail: String,
}

pub(crate) struct DispatchReply {
    pub(crate) ok: bool,
    pub(crate) status_code: u16,
    pub(crate) error_code: String,
    pub(crate) payload_json: String,
}

struct ServerHandle {
    bound_port: u16,
    stop_flag: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

struct AgentState {
    initialized: bool,
    enabled: bool,
    instance_id: String,
    last_error: Option<String>,
    server: Option<ServerHandle>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            initialized: false,
            enabled: false,
            instance_id: String::new(),
            last_error: None,
            server: None,
        }
    }
}

struct DispatchHub {
    next_id: u32,
    pending: VecDeque<AgentApiRequest>,
    waiters: HashMap<u32, mpsc::SyncSender<DispatchReply>>,
}

struct QueueSync {
    hub: Mutex<DispatchHub>,
    cvar: Condvar,
}

struct HistoryRing {
    entries: VecDeque<ApiHistoryEntry>,
    seq: u32,
}

static STATE: OnceLock<Mutex<AgentState>> = OnceLock::new();
static QUEUE: OnceLock<QueueSync> = OnceLock::new();
static HISTORY: OnceLock<Mutex<HistoryRing>> = OnceLock::new();

fn state_lock() -> &'static Mutex<AgentState> {
    STATE.get_or_init(|| Mutex::new(AgentState::default()))
}

fn queue_sync() -> &'static QueueSync {
    QUEUE.get_or_init(|| QueueSync {
        hub: Mutex::new(DispatchHub {
            next_id: 1,
            pending: VecDeque::new(),
            waiters: HashMap::new(),
        }),
        cvar: Condvar::new(),
    })
}

fn history_lock() -> &'static Mutex<HistoryRing> {
    HISTORY.get_or_init(|| {
        Mutex::new(HistoryRing {
            entries: VecDeque::with_capacity(HISTORY_CAPACITY),
            seq: 0,
        })
    })
}

fn ensure_initialized(st: &mut AgentState) {
    if st.initialized {
        return;
    }
    st.enabled = false;
    st.instance_id = random_hex(8);
    st.initialized = true;
}

pub(crate) fn current_instance_id() -> String {
    let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    ensure_initialized(&mut guard);
    guard.instance_id.clone()
}

pub fn is_server_running() -> bool {
    state_lock()
        .lock()
        .map(|g| g.server.is_some())
        .unwrap_or(false)
}

pub(crate) fn record_history(entry: ApiHistoryEntry) {
    if let Ok(mut guard) = history_lock().lock() {
        if guard.entries.len() >= HISTORY_CAPACITY {
            guard.entries.pop_front();
        }
        guard.entries.push_back(entry);
        guard.seq = guard.seq.wrapping_add(1);
    }
}

pub fn get_history() -> Vec<ApiHistoryEntry> {
    history_lock()
        .lock()
        .map(|g| g.entries.iter().rev().cloned().collect())
        .unwrap_or_default()
}

pub fn clear_history() -> AgentApiStatus {
    if let Ok(mut guard) = history_lock().lock() {
        guard.entries.clear();
        guard.seq = guard.seq.wrapping_add(1);
    }
    current_status()
}

fn history_counts() -> (u32, u32) {
    history_lock()
        .lock()
        .map(|g| (g.entries.len() as u32, g.seq))
        .unwrap_or((0, 0))
}

/// Pure in-memory read of `(history_count, history_seq)` for lightweight UI sync.
pub fn history_counters() -> (u32, u32) {
    history_counts()
}

fn build_status(st: &AgentState) -> AgentApiStatus {
    let bound_port = st.server.as_ref().map(|s| s.bound_port).unwrap_or(0);
    let running = st.server.is_some();
    let base_url = if bound_port > 0 {
        format!("http://127.0.0.1:{bound_port}")
    } else {
        format!("http://127.0.0.1:{PORT_RANGE_START}")
    };
    let skill_targets = inspect_all_skill_targets(None);
    let primary = &skill_targets[0];
    let (history_count, history_seq) = history_counts();

    AgentApiStatus {
        enabled: st.enabled,
        running,
        bound_port: bound_port as u32,
        port_range: active_port_range_label(),
        base_url,
        instance_id: st.instance_id.clone(),
        skill_installed: primary.installed,
        skill_current: primary.current,
        skill_managed: primary.managed,
        skill_state: primary.state.clone(),
        skill_message: primary.message.clone(),
        skill_dir: primary.dir.clone(),
        skill_path: primary.file.clone(),
        skill_targets,
        history_count,
        history_seq,
        last_error: st.last_error.clone(),
    }
}

pub fn current_status() -> AgentApiStatus {
    let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    ensure_initialized(&mut guard);
    build_status(&guard)
}

/// Lightweight status placeholder when `ai_api_enabled` is false (avoids unnecessary disk scans).
pub fn initial_disabled_status() -> AgentApiStatus {
    let instance_id = current_instance_id();
    let (history_count, history_seq) = history_counts();
    AgentApiStatus {
        enabled: false,
        running: false,
        bound_port: 0,
        port_range: active_port_range_label(),
        base_url: format!("http://127.0.0.1:{PORT_RANGE_START}"),
        instance_id,
        skill_installed: false,
        skill_current: false,
        skill_managed: false,
        skill_state: "not_installed".to_owned(),
        skill_message: "Skill 尚未检测".to_owned(),
        skill_dir: String::new(),
        skill_path: String::new(),
        skill_targets: Vec::new(),
        history_count,
        history_seq,
        last_error: None,
    }
}

fn stop_server_handle(handle: Option<ServerHandle>) {
    if let Some(mut h) = handle {
        h.stop_flag.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", h.bound_port));
        if let Some(j) = h.join.take() {
            let _ = j.join();
        }
    }
    let qs = queue_sync();
    if let Ok(mut hub) = qs.hub.lock() {
        hub.pending.clear();
        for (_, tx) in hub.waiters.drain() {
            let _ = tx.send(DispatchReply {
                ok: false,
                status_code: 503,
                error_code: "server_stopped".to_owned(),
                payload_json: "Local AI API server stopped".to_owned(),
            });
        }
    }
    qs.cvar.notify_all();
}

fn bind_first_available_port(ports: &[u16]) -> Result<(TcpListener, u16), String> {
    let mut errors = Vec::new();
    for &port in ports {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => {
                let bound = listener.local_addr().map_err(|e| e.to_string())?.port();
                return Ok((listener, bound));
            }
            Err(e) => {
                errors.push(format!("{port}: {e}"));
            }
        }
    }
    Err(format!(
        "No candidate ports available to bind loopback listener ({})",
        errors.join("; ")
    ))
}

fn start_server_on_candidates(ports: &[u16]) -> Result<ServerHandle, String> {
    let (listener, bound_port) = bind_first_available_port(ports)?;
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);

    let join = thread::Builder::new()
        .name("aitoolplus-agent-api".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                if stop_clone.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(stream) = stream {
                    if stop_clone.load(Ordering::SeqCst) {
                        let _ = stream.shutdown(Shutdown::Both);
                        break;
                    }
                    thread::spawn(move || server::handle_client(stream, bound_port));
                }
            }
        })
        .map_err(|e| format!("Failed to spawn HTTP listener thread: {e}"))?;

    Ok(ServerHandle {
        bound_port,
        stop_flag,
        join: Some(join),
    })
}

fn start_with_ports(ports: &[u16], enabled: bool) -> AgentApiActionResult {
    let old_handle = {
        let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
        ensure_initialized(&mut guard);
        guard.last_error = None;
        guard.enabled = enabled;
        guard.server.take()
    };
    stop_server_handle(old_handle);

    let mut bind_err: Option<String> = None;
    if enabled {
        match start_server_on_candidates(ports) {
            Ok(handle) => {
                let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
                guard.server = Some(handle);
                guard.last_error = None;
            }
            Err(err) => {
                let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
                guard.enabled = false;
                guard.last_error = Some(err.clone());
                bind_err = Some(err);
            }
        }
    }

    let final_status = current_status();
    if let Some(err) = bind_err {
        AgentApiActionResult {
            ok: false,
            message: err,
            status: final_status,
        }
    } else {
        let msg = if final_status.enabled {
            format!("Local AI API started at {}", final_status.base_url)
        } else {
            "Local AI API server stopped".to_owned()
        };
        AgentApiActionResult {
            ok: true,
            message: msg,
            status: final_status,
        }
    }
}

pub fn set_enabled(enabled: bool) -> AgentApiActionResult {
    let ports = candidate_ports();
    start_with_ports(&ports, enabled)
}

pub fn stop_server() -> AgentApiActionResult {
    start_with_ports(&[], false)
}

#[cfg(test)]
pub fn start_ephemeral() -> AgentApiActionResult {
    start_with_ports(&[0], true)
}

pub fn install_skill_target(target_id: &str) -> AgentApiActionResult {
    match resolve_target_dir_by_id(target_id, None).and_then(|(spec, dir)| {
        let skill = install_skill_at(&dir)?;
        Ok((spec.label, skill))
    }) {
        Ok((label, skill)) => AgentApiActionResult {
            ok: true,
            message: format!("{label}: {} ({})", skill.message, skill.file.display()),
            status: current_status(),
        },
        Err(e) => AgentApiActionResult {
            ok: false,
            message: e,
            status: current_status(),
        },
    }
}

pub fn uninstall_skill_target(target_id: &str) -> AgentApiActionResult {
    match resolve_target_dir_by_id(target_id, None).and_then(|(spec, dir)| {
        let _ = uninstall_skill_at(&dir)?;
        Ok(spec.label)
    }) {
        Ok(label) => AgentApiActionResult {
            ok: true,
            message: format!("已卸载 {label} 的 AI ToolPlus Skill"),
            status: current_status(),
        },
        Err(e) => AgentApiActionResult {
            ok: false,
            message: e,
            status: current_status(),
        },
    }
}

fn install_skill_to_custom_dir_at(base_dir: &str) -> Result<SkillInspection, String> {
    let target_dir = resolve_custom_skill_dir(base_dir)?;
    install_skill_at(&target_dir)
}

pub fn install_skill_to_custom_dir(base_dir: &str) -> AgentApiActionResult {
    match install_skill_to_custom_dir_at(base_dir) {
        Ok(skill) => AgentApiActionResult {
            ok: true,
            message: format!("{} ({})", skill.message, skill.file.display()),
            status: current_status(),
        },
        Err(e) => AgentApiActionResult {
            ok: false,
            message: e,
            status: current_status(),
        },
    }
}

pub fn open_skill_dir(dir_path: &str) -> AgentApiActionResult {
    let trimmed = dir_path.trim();
    let path = Path::new(trimmed);
    if trimmed.is_empty() || !path.is_dir() {
        return AgentApiActionResult {
            ok: false,
            message: format!("Skill 目录不存在：{trimmed}"),
            status: current_status(),
        };
    }
    match opener::open(path) {
        Ok(()) => AgentApiActionResult {
            ok: true,
            message: format!("已打开目录：{}", path.display()),
            status: current_status(),
        },
        Err(e) => AgentApiActionResult {
            ok: false,
            message: format!("打开目录失败：{e}"),
            status: current_status(),
        },
    }
}

pub(crate) fn pop_next_request_blocking() -> Option<AgentApiRequest> {
    if !is_server_running() {
        return None;
    }
    let qs = queue_sync();
    let mut guard = qs.hub.lock().ok()?;
    if let Some(req) = guard.pending.pop_front() {
        return Some(req);
    }
    let (mut guard_after, _) = qs
        .cvar
        .wait_timeout(guard, Duration::from_millis(400))
        .ok()?;
    guard_after.pending.pop_front()
}

pub(crate) fn respond(
    id: u32,
    ok: bool,
    status_code: u16,
    error_code: String,
    payload_json: String,
) {
    let qs = queue_sync();
    let tx_opt = qs.hub.lock().ok().and_then(|mut hub| hub.waiters.remove(&id));
    if let Some(tx) = tx_opt {
        let _ = tx.send(DispatchReply {
            ok,
            status_code,
            error_code,
            payload_json,
        });
    }
}

pub(super) fn enqueue_and_wait(tool: String, mode: String, args_json: String) -> DispatchReply {
    let qs = queue_sync();
    let (tx, rx) = mpsc::sync_channel::<DispatchReply>(1);
    let id = {
        let mut hub = match qs.hub.lock() {
            Ok(h) => h,
            Err(_) => {
                return DispatchReply {
                    ok: false,
                    status_code: 500,
                    error_code: "internal_error".to_owned(),
                    payload_json: "Failed to lock internal dispatch queue".to_owned(),
                };
            }
        };
        let id = hub.next_id;
        hub.next_id = hub.next_id.wrapping_add(1).max(1);
        hub.waiters.insert(id, tx);
        hub.pending.push_back(AgentApiRequest {
            id,
            tool,
            mode,
            args_json,
        });
        id
    };
    qs.cvar.notify_all();

    match rx.recv_timeout(DISPATCH_TIMEOUT) {
        Ok(res) => res,
        Err(_) => {
            if let Ok(mut hub) = qs.hub.lock() {
                hub.waiters.remove(&id);
            }
            DispatchReply {
                ok: false,
                status_code: 503,
                error_code: "ui_unavailable".to_owned(),
                payload_json: "AI ToolPlus UI dispatcher timed out (15s)".to_owned(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::capabilities::{capability_detail_json, recommend_capabilities_json};
    use super::server::{is_allowed_origin, is_loopback_authority, local_http_call_sync, redact_value};
    use super::skill::{
        candidate_ports_from_override, check_skill_target_safe, inspect_all_skill_targets,
        inspect_skill_at, install_skill_at, uninstall_skill_at,
    };
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aitoolplus_agent_api_{tag}_{}", random_hex(6)));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn dynamic_port_range_skips_occupied_port() {
        assert_eq!(
            candidate_ports_from_override(None),
            (47340..=47349).collect::<Vec<u16>>()
        );
        assert_eq!(candidate_ports_from_override(Some("48200")), vec![48200]);
        assert_eq!(
            candidate_ports_from_override(Some("80")),
            (47340..=47349).collect::<Vec<u16>>()
        );

        let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let occupied_port = occupied.local_addr().unwrap().port();
        let (fallback, fallback_port) = bind_first_available_port(&[occupied_port, 0]).unwrap();
        assert_ne!(fallback_port, occupied_port);
        assert!(fallback_port > 0);
        drop(fallback);
        drop(occupied);
    }

    #[test]
    fn loopback_host_and_origin_guard() {
        assert!(is_loopback_authority("127.0.0.1:47340"));
        assert!(is_loopback_authority("localhost:47340"));
        assert!(is_loopback_authority("[::1]:47340"));
        assert!(!is_loopback_authority("evil.com:47340"));
        assert!(!is_loopback_authority("192.168.1.10:47340"));

        assert!(is_allowed_origin("http://127.0.0.1:3000"));
        assert!(is_allowed_origin("http://localhost:5173"));
        assert!(!is_allowed_origin("https://example.com"));
        assert!(!is_allowed_origin("null"));
    }

    #[test]
    fn strict_redaction_masks_nested_keys_and_headers() {
        let raw = json!({
            "name": "My Provider",
            "api_key": "sk-secret",
            "ANTHROPIC_AUTH_TOKEN": "tok-123",
            "OPENAI_API_KEY": "sk-oa-456",
            "refresh_token": "rt-789",
            "nested": {
                "authorization": "Bearer abc",
                "x-api-key": "xyz",
                "safe_field": "ok"
            },
            "headers": [
                { "name": "Authorization", "value": "Bearer secret" },
                { "name": "Accept", "value": "application/json" }
            ],
            "totalInputTokens": "12345",
            "totalOutputTokens": 678,
            "input_tokens": 90,
            "auth_tokens": ["secret-tok"]
        });
        let redacted = redact_value(&raw);
        assert_eq!(redacted["name"], "My Provider");
        assert_eq!(redacted["api_key"], "***");
        assert_eq!(redacted["ANTHROPIC_AUTH_TOKEN"], "***");
        assert_eq!(redacted["OPENAI_API_KEY"], "***");
        assert_eq!(redacted["refresh_token"], "***");
        assert_eq!(redacted["nested"]["authorization"], "***");
        assert_eq!(redacted["nested"]["x-api-key"], "***");
        assert_eq!(redacted["nested"]["safe_field"], "ok");
        assert_eq!(redacted["headers"][0]["value"], "***");
        assert_eq!(redacted["headers"][1]["value"], "application/json");
        assert_eq!(redacted["totalInputTokens"], "12345");
        assert_eq!(redacted["totalOutputTokens"], 678);
        assert_eq!(redacted["input_tokens"], 90);
        assert_eq!(redacted["auth_tokens"], "***");
    }

    #[test]
    fn skill_install_update_uninstall_unmanaged_and_symlink_guards() {
        let home = temp_test_dir("skill");
        let target_dir = home.join(".agents").join("skills").join("aitoolplus");

        // Initial state: not_installed
        let s0 = inspect_skill_at(&target_dir);
        assert_eq!(s0.state, "not_installed");
        assert!(!s0.installed);

        // Install -> current
        let s1 = install_skill_at(&target_dir).expect("install should succeed");
        assert_eq!(s1.state, "current");
        assert!(s1.installed && s1.current && s1.managed);

        // Mutate SKILL.md while keeping marker -> outdated -> reinstall -> current
        fs::write(target_dir.join("SKILL.md"), "old content").unwrap();
        let s2 = inspect_skill_at(&target_dir);
        assert_eq!(s2.state, "outdated");
        let s3 = install_skill_at(&target_dir).expect("update should succeed");
        assert_eq!(s3.state, "current");

        // Uninstall managed -> removed
        let s4 = uninstall_skill_at(&target_dir).expect("uninstall should succeed");
        assert_eq!(s4.state, "not_installed");

        // Unmanaged conflict -> refuses overwrite and delete
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("SKILL.md"), "user custom skill").unwrap();
        let s5 = inspect_skill_at(&target_dir);
        assert_eq!(s5.state, "unmanaged");
        assert!(install_skill_at(&target_dir).is_err());
        assert!(uninstall_skill_at(&target_dir).is_err());
        assert!(check_skill_target_safe(&target_dir).is_ok());

        // Inspect all targets using temp home override
        let targets = inspect_all_skill_targets(Some(&home));
        assert_eq!(targets[0].id, "agents");
        assert!(targets[0].recommended);
        assert!(targets.len() >= 6);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn capabilities_recommend_matches_english_and_cjk() {
        let en = recommend_capabilities_json("gateway");
        let arr = en.as_array().unwrap();
        assert!(!arr.is_empty());
        assert!(arr.iter().any(|c| c["name"] == "get_gateway_status"));

        let zh = recommend_capabilities_json("切换供应商");
        let zh_arr = zh.as_array().unwrap();
        assert!(!zh_arr.is_empty());
        assert!(zh_arr.iter().any(|c| c["name"] == "apply_provider"));

        let detail = capability_detail_json("delete_provider").expect("detail exists");
        assert_eq!(detail["dangerous"], true);
        assert_eq!(detail["mutating"], true);
    }

    #[test]
    fn ephemeral_http_discovery_and_invoke_roundtrip() {
        let started = start_ephemeral();
        assert!(started.ok && started.status.running);
        let port = started.status.bound_port as u16;
        let inst_id = started.status.instance_id.clone();

        // Health endpoint
        let health_raw = local_http_call_sync(port, None, "GET", "/api/ai/health", "");
        let health: Value = serde_json::from_str(&health_raw).unwrap();
        assert_eq!(health["status"], 200);
        assert_eq!(health["body"]["ok"], true);
        assert_eq!(health["body"]["data"]["service"], "aitoolplus");
        assert_eq!(health["body"]["data"]["instance_id"], inst_id);

        // Forbidden Host (DNS rebinding guard)
        let bad_host_raw = local_http_call_sync(port, Some("evil.example:47340"), "GET", "/api/ai/health", "");
        let bad_host: Value = serde_json::from_str(&bad_host_raw).unwrap();
        assert_eq!(bad_host["status"], 403);

        // Capabilities endpoint
        let caps_raw = local_http_call_sync(port, None, "GET", "/api/ai/capabilities", "");
        let caps: Value = serde_json::from_str(&caps_raw).unwrap();
        assert_eq!(caps["status"], 200);
        assert!(caps["body"]["data"]["capabilities"].as_array().unwrap().len() >= 30);

        // Spawn one-shot responder for POST /api/ai/invoke
        let responder = thread::spawn(move || {
            if let Some(req) = pop_next_request_blocking() {
                assert_eq!(req.tool, "get_status");
                assert_eq!(req.mode, "execute");
                respond(
                    req.id,
                    true,
                    200,
                    String::new(),
                    json!({ "ok": true, "api_key": "should-be-masked" }).to_string(),
                );
            }
        });

        let inv_body = json!({
            "instance_id": inst_id,
            "capability": "get_status",
            "arguments": {}
        })
        .to_string();
        let inv_raw = local_http_call_sync(port, None, "POST", "/api/ai/invoke", &inv_body);
        let _ = responder.join();
        let inv: Value = serde_json::from_str(&inv_raw).unwrap();
        assert_eq!(inv["status"], 200);
        assert_eq!(inv["body"]["data"]["api_key"], "***");

        // Instance mismatch -> 409
        let bad_inst_body = json!({
            "instance_id": "deadbeef00000000",
            "capability": "get_status",
            "arguments": {}
        })
        .to_string();
        let bad_inst_raw = local_http_call_sync(port, None, "POST", "/api/ai/invoke", &bad_inst_body);
        let bad_inst: Value = serde_json::from_str(&bad_inst_raw).unwrap();
        assert_eq!(bad_inst["status"], 409);

        // Stop cleanly
        let stopped = stop_server();
        assert!(stopped.ok && !stopped.status.running);
        assert!(!get_history().is_empty());
    }
}

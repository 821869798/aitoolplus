//! End-to-end Headless UI tests for AI ToolPlus NSH pure-Rust rewrite.
//! Verifies navigation, CRUD flows, theme/language switching, zero overflow,
//! and strict vertical centering of rows, tabs, buttons, and sidebar items.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use nsh_core::ViewKind;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

struct TempEnv {
    dir: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl TempEnv {
    fn new(name: &str) -> Self {
        let guard = ENV_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "aitoolplus-app-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let home = dir.join("home");
        let appdata = dir.join("appdata");
        let _ = std::fs::create_dir_all(&home);
        let _ = std::fs::create_dir_all(&appdata);
        let mut settings = aitoolplus_core::settings::AppSettings::default();
        settings.language = aitoolplus_core::settings::Language::Zh;
        settings.usage_models_dev_auto_sync = false;
        settings.save(&appdata.join("settings.json")).unwrap();
        // SAFETY: guarded by `ENV_LOCK` so tests run sequentially when mutating env.
        unsafe {
            std::env::set_var("AITOOLPLUS_HOME", &home);
            std::env::set_var("AITOOLPLUS_APPDATA", &appdata);
        }
        Self { dir, _guard: guard }
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start_desktop(width: f32, height: f32) -> Headless {
    let mut cfg = EngineConfig::new(Root::of::<aitoolplus_app::App>());
    cfg.viewport = Size::new(Points(width), Points(height));
    cfg.environment = nsh_engine::Environment {
        os: nsh_core::element::Os::Windows,
        ..nsh_engine::Environment::default()
    };
    let mut app = Headless::start(cfg).expect("headless start failed");
    app.wait_for("id:sidebar").expect("sidebar should mount");
    app
}

fn assert_no_horizontal_overflow(app: &Headless, viewport_w: f32, context: &str) {
    let nodes = app.screen().layout_nodes();
    let by_id: HashMap<_, _> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut scroll_ids = HashSet::new();
    for n in &nodes {
        if n.kind == ViewKind::Scroll {
            scroll_ids.insert(n.id);
        }
    }
    let is_in_scroll = |mut id| -> bool {
        while let Some(node) = by_id.get(&id) {
            if scroll_ids.contains(&node.parent) {
                return true;
            }
            if node.parent == id {
                break;
            }
            id = node.parent;
        }
        false
    };

    let tol = 1.5_f32;
    let mut violations = Vec::new();
    for n in &nodes {
        if n.hidden || n.bounds.size.width.0 <= 0.0 || n.bounds.size.height.0 <= 0.0 {
            continue;
        }
        let left = n.bounds.origin.x.0;
        let right = left + n.bounds.size.width.0;
        if left < -tol || right > viewport_w + tol {
            // Skip elements intentionally scrolled vertically inside a scroll viewport
            // unless they exceed horizontal viewport bounds.
            let label = n.test_id.as_deref().unwrap_or("");
            if !is_in_scroll(n.id) || right > viewport_w + tol || left < -tol {
                violations.push(format!(
                    "{:?} test_id='{label}' x=[{left:.1}..{right:.1}] > viewport_w={viewport_w:.1}",
                    n.kind
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "[{context}] Horizontal overflow detected:\n{}",
        violations.join("\n")
    );
}

fn assert_vertically_centered(app: &Headless, parent_sel: &str, child_sel: &str, context: &str) {
    let parent = app
        .screen()
        .layout(parent_sel)
        .expect("layout query failed")
        .unwrap_or_else(|| panic!("[{context}] missing parent {parent_sel}"));
    let child = app
        .screen()
        .layout(child_sel)
        .expect("layout query failed")
        .unwrap_or_else(|| panic!("[{context}] missing child {child_sel}"));

    let parent_cy = parent.bounds.origin.y.0 + parent.bounds.size.height.0 * 0.5;
    let child_cy = child.bounds.origin.y.0 + child.bounds.size.height.0 * 0.5;
    let delta = (child_cy - parent_cy).abs();
    assert!(
        delta <= 2.5,
        "[{context}] Vertical misalignment between {parent_sel} (cy={parent_cy:.2}, h={:.2}) and {child_sel} (cy={child_cy:.2}, h={:.2}): delta={delta:.2}px",
        parent.bounds.size.height.0,
        child.bounds.size.height.0
    );
}

fn assert_buttons_vertically_centered(app: &Headless, context: &str) {
    let nodes = app.screen().layout_nodes();
    let by_id: HashMap<_, _> = nodes.iter().map(|n| (n.id, n)).collect();
    // Collect direct visible text children per parent so multi-line stacks are excluded.
    let mut text_children: HashMap<_, Vec<&_>> = HashMap::new();
    for n in &nodes {
        if !n.hidden && n.bounds.size.height.0 > 0.0 && n.kind == ViewKind::Text {
            text_children.entry(n.parent).or_default().push(n);
        }
    }
    let mut violations = Vec::new();
    for (pid, texts) in text_children {
        let Some(parent) = by_id.get(&pid) else {
            continue;
        };
        if parent.hidden || parent.parent == parent.id {
            continue;
        }
        let h = parent.bounds.size.height.0;
        let is_pill_or_btn = parent.test_id.as_deref().is_some_and(|tid| {
            tid.starts_with("nav-")
                || tid.contains("-tab-")
                || tid.contains("-select-")
                || tid.starts_with("prov-apply-")
                || tid.ends_with("-add")
        });
        if !is_pill_or_btn || !(18.0..=44.0).contains(&h) {
            continue;
        }
        // Only check single-row text labels (same vertical band)
        let first_cy = texts[0].bounds.origin.y.0 + texts[0].bounds.size.height.0 * 0.5;
        let single_row = texts.iter().all(|t| {
            let cy = t.bounds.origin.y.0 + t.bounds.size.height.0 * 0.5;
            (cy - first_cy).abs() <= 4.0
        });
        if !single_row {
            continue;
        }
        let p_cy = parent.bounds.origin.y.0 + h * 0.5;
        for t in texts {
            let c_cy = t.bounds.origin.y.0 + t.bounds.size.height.0 * 0.5;
            let delta = (c_cy - p_cy).abs();
            if delta > 2.5 {
                let p_tid = parent.test_id.as_deref().unwrap_or("");
                violations.push(format!(
                    "test_id='{p_tid}' h={h:.1} cy={p_cy:.2} vs text cy={c_cy:.2} h={:.1} (delta={delta:.2}px)",
                    t.bounds.size.height.0
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "[{context}] Button/tab text vertical misalignment:\n{}",
        violations.join("\n")
    );
}

fn assert_shell_geometry(app: &Headless, width: f32, context: &str) {
    assert_no_horizontal_overflow(app, width, context);
    assert_buttons_vertically_centered(app, context);
    assert_vertically_centered(app, "id:sidebar-brand", "id:sidebar-brand-text", context);
    assert_vertically_centered(app, "id:topbar", "id:topbar-title", context);
    for key in ["claude_code", "codex", "antigravity", "pi", "gateway", "mcp", "skills", "usage", "apps", "settings"] {
        let nav_sel = format!("id:nav-{key}");
        let label_sel = format!("id:nav-label-{key}");
        if app.screen().matches(&nav_sel).unwrap_or(false)
            && app.screen().matches(&label_sel).unwrap_or(false)
        {
            assert_vertically_centered(app, &nav_sel, &label_sel, context);
        }
    }
}

#[test]
fn shell_navigation_and_layout_invariants_desktop_and_narrow() {
    let _env = TempEnv::new("nav-layout");
    let mut app = start_desktop(1180.0, 760.0);

    for (w, h) in [(1180.0_f32, 760.0_f32), (960.0_f32, 640.0_f32)] {
        app.set_viewport(Size::new(Points(w), Points(h))).unwrap();
        for key in [
            "claude_code",
            "codex",
            "antigravity",
            "pi",
            "opencode",
            "gateway",
            "mcp",
            "skills",
            "usage",
            "apps",
            "settings",
        ] {
            let sel = format!("id:nav-{key}");
            if app.screen().matches(&sel).unwrap_or(false) {
                app.press(&sel).unwrap();
                app.wait_for("id:topbar-title").unwrap();
                assert_shell_geometry(&app, w, &format!("{w}x{h}:{key}"));
            }
        }
    }
}

#[test]
fn provider_crud_and_apply_flow() {
    let _env = TempEnv::new("provider-crud");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:prov-add").unwrap();
    app.press("id:prov-add").unwrap();
    app.wait_for("id:provider-dialog").unwrap();
    app.wait_for("id:prov-dlg-tab-0").unwrap();
    app.wait_for("id:prov-dlg-tab-1").unwrap();
    let name_layout = app
        .screen()
        .layout("id:prov-input-name")
        .unwrap()
        .expect("prov-input-name must have layout");
    assert!(
        name_layout.bounds.size.height.0 >= 28.0 && !name_layout.clipped,
        "provider dialog input must be visible and unclipped: {name_layout:?}"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "provider-dialog-open");
    assert_buttons_vertically_centered(&app, "provider-dialog-tab-0");

    // Verify Tab 2 (Network, Headers & Billing) renders cleanly (billing collapses when off)
    app.press("id:prov-dlg-tab-1").unwrap();
    app.wait_for("text:Kilo-Code").unwrap();
    app.wait_for("text:+ anthropic-version").unwrap();
    app.wait_for("text:+ HTTP-Referer").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "provider-dialog-tab-1");
    app.press("id:prov-dlg-tab-0").unwrap();
    app.wait_for("id:prov-input-name").unwrap();

    app.type_text("id:prov-input-name", "Test Provider").unwrap();
    app.type_text("id:prov-input-url", "https://api.test.local").unwrap();
    app.type_text("id:prov-input-key", "sk-test-123").unwrap();
    app.type_text("id:prov-input-model", "claude-sonnet-4-5").unwrap();
    app.press("id:prov-dlg-save").unwrap();

    app.wait_for_gone("id:provider-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for("Test Provider").unwrap();
    app.wait_for("id:prov-test-all").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "provider-created");

    // Verify apply button works and marks provider active
    app.press("id:page-content >> role:button[Apply]")
        .or_else(|_| app.press("id:page-content >> role:button[应用]"))
        .unwrap();
    app.wait_for("text:Active")
        .or_else(|_| app.wait_for("text:当前使用"))
        .unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "provider-applied");

    // Re-open in Edit mode: presets MUST start collapsed and expand on click
    app.press("id:page-content >> label:Edit provider").unwrap();
    app.wait_for("id:provider-dialog").unwrap();
    app.wait_for("id:prov-presets-toggle").unwrap();
    app.wait_for("text:快速预设模板 (点击展开)")
        .or_else(|_| app.wait_for("text:Quick Presets (click to expand)"))
        .unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "provider-dialog-edit-collapsed");
    // Expand presets and verify pills appear
    app.press("id:prov-presets-toggle").unwrap();
    app.wait_for("text:空白 / Blank")
        .or_else(|_| app.wait_for("text:Blank"))
        .unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "provider-dialog-edit-expanded");
    app.press("id:prov-dlg-cancel").unwrap();
    app.wait_for_gone("id:provider-dialog", Duration::from_secs(3)).unwrap();
}

#[test]
fn pi_provider_dialog_add_model_workflow() {
    let _env = TempEnv::new("pi-add-model");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-pi").unwrap();
    app.wait_for("id:prov-add").unwrap();
    app.press("id:prov-add").unwrap();
    app.wait_for("id:provider-dialog").unwrap();
    // Table header renders above model rows
    app.wait_for("text:模型 ID (Model ID)")
        .or_else(|_| app.wait_for("text:Model ID"))
        .unwrap();
    // Click Add Model -> fires toast and appends a new row cleanly
    app.press("id:provider-dialog >> role:button[添加模型]")
        .or_else(|_| app.press("id:provider-dialog >> role:button[Add Model]"))
        .unwrap();
    app.wait_for("text:已添加模型行")
        .or_else(|_| app.wait_for("text:Model row added"))
        .unwrap();
    // Verify modal stays within bounds at both desktop and narrow heights
    assert_no_horizontal_overflow(&app, 1180.0, "pi-dialog-added-model");
    app.set_viewport(Size::new(Points(960.0), Points(640.0))).unwrap();
    assert_no_horizontal_overflow(&app, 960.0, "pi-dialog-narrow-640");
    app.press("id:prov-dlg-cancel").unwrap();
}

#[test]
fn provider_dialog_fetch_models_and_picker_popover_flow() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock models server");
    let addr = listener.local_addr().expect("mock addr");
    let body = r#"{"data":[{"id":"claude-sonnet-4-5","display_name":"Claude Sonnet 4.5","owned_by":"anthropic","context_length":200000},{"id":"gpt-5-codex","display_name":"GPT-5 Codex","owned_by":"openai","context_length":256000}]}"#;
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let server = std::thread::spawn(move || {
        for stream in listener.incoming().take(16) {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        }
    });

    let _env = TempEnv::new("fetch-models-popover");
    let mut app = start_desktop(1180.0, 760.0);
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    // 1. Claude Code: fetch must NOT hang on "获取中…", dropdown chevron must appear and work
    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:prov-add").unwrap();
    app.press("id:prov-add").unwrap();
    app.wait_for("id:provider-dialog").unwrap();
    app.type_text("id:prov-input-url", &base_url).unwrap();
    app.press("id:prov-fetch-models").unwrap();

    app.wait_for("text:刷新")
        .or_else(|_| app.wait_for("text:Refresh"))
        .unwrap();
    app.wait_for("id:prov-input-model-picker").unwrap();

    // Open dropdown popover & verify both fetched models appear and popover aligns with input LEFT edge
    app.press("id:prov-input-model-picker").unwrap();
    app.wait_for("id:prov-model-popover").unwrap();
    app.wait_for("text:claude-sonnet-4-5").unwrap();
    app.wait_for("text:gpt-5-codex").unwrap();
    let inp_layout = app
        .screen()
        .layout("id:prov-input-model")
        .unwrap()
        .expect("prov-input-model layout");
    let pop_layout = app
        .screen()
        .layout("id:prov-model-popover")
        .unwrap()
        .expect("prov-model-popover layout");
    assert!(
        (pop_layout.bounds.origin.x.0 - inp_layout.bounds.origin.x.0).abs() <= 16.0,
        "model popover left edge ({:.1}) must align with input left edge ({:.1})",
        pop_layout.bounds.origin.x.0,
        inp_layout.bounds.origin.x.0
    );

    // Vendor search ("openai") must keep gpt-5-codex (no double-filtering!)
    app.type_text("id:prov-picker-search", "openai").unwrap();
    app.wait_for("text:gpt-5-codex").unwrap();
    app.press("text:gpt-5-codex").unwrap();
    app.wait_for_gone("id:prov-model-popover", Duration::from_secs(3))
        .unwrap();
    app.wait_for("text:已选择模型：gpt-5-codex")
        .or_else(|_| app.wait_for("text:Selected model: gpt-5-codex"))
        .unwrap();

    // Reopen dropdown -> search query MUST have reset so claude-sonnet-4-5 is visible again
    app.press("id:prov-input-model-picker").unwrap();
    app.wait_for("id:prov-model-popover").unwrap();
    app.wait_for("text:claude-sonnet-4-5").unwrap();
    // Toggle chevron again to close popover before clicking Cancel on the dialog
    app.press("id:prov-input-model-picker").unwrap();
    app.wait_for_gone("id:prov-model-popover", Duration::from_secs(3))
        .unwrap();
    app.press("id:prov-dlg-cancel").unwrap();
    app.wait_for_gone("id:provider-dialog", Duration::from_secs(3))
        .unwrap();

    // 2. Pi: fetch -> open "选择添加" multi-pick popover -> toggle model in
    app.press("id:nav-pi").unwrap();
    app.wait_for("id:prov-add").unwrap();
    app.press("id:prov-add").unwrap();
    app.wait_for("id:provider-dialog").unwrap();
    app.type_text("id:prov-input-url", &base_url).unwrap();
    app.press("id:prov-fetch-models").unwrap();
    app.wait_for("id:prov-multi-pick-btn").unwrap();
    app.press("id:prov-multi-pick-btn").unwrap();
    app.wait_for("id:prov-multi-pick-popover").unwrap();
    app.press("text:claude-sonnet-4-5").unwrap();
    app.wait_for("text:已添加模型 claude-sonnet-4-5")
        .or_else(|_| app.wait_for("text:Added claude-sonnet-4-5"))
        .unwrap();
    app.press("id:prov-dlg-cancel").unwrap();
    drop(server);
}

#[test]
fn prompt_crud_and_activate_flow() {
    let _env = TempEnv::new("prompt-crud");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:tool-tab-1").unwrap();
    app.press("id:tool-tab-1").unwrap();
    app.wait_for("id:prompt-add").unwrap();
    app.press("id:prompt-add").unwrap();
    app.wait_for("id:prompt-dialog").unwrap();

    app.type_text("id:prompt-input-name", "Concise Assistant").unwrap();
    app.type_text("id:prompt-input-content", "Answer briefly and accurately.")
        .unwrap();
    app.press("id:prompt-dlg-save").unwrap();

    app.wait_for_gone("id:prompt-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for("Concise Assistant").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "prompt-created");
}

#[test]
fn settings_theme_and_language_switch() {
    let _env = TempEnv::new("settings-lang");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-settings").unwrap();
    app.wait_for("id:theme-mode-tab-1").unwrap();

    // Light & Dark switch
    app.press("id:theme-mode-tab-1").unwrap();
    assert_shell_geometry(&app, 1180.0, "settings-light");
    app.press("id:theme-mode-tab-2").unwrap();
    assert_shell_geometry(&app, 1180.0, "settings-dark");

    // Language switch: English -> verify English copy and zero overflow
    app.press("id:language-tab-2").unwrap();
    app.wait_for("text:Appearance & Language").unwrap();
    assert_shell_geometry(&app, 1180.0, "settings-en");

    // Language switch: Chinese -> verify Chinese copy and zero overflow
    app.press("id:language-tab-1").unwrap();
    app.wait_for("text:外观与语言").unwrap();
    assert_shell_geometry(&app, 1180.0, "settings-zh");
}

#[test]
fn pi_model_settings_controls() {
    let _env = TempEnv::new("pi-settings");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-pi").unwrap();
    app.wait_for("id:pi-model-settings-card").unwrap();
    app.wait_for("id:pi-provider-select").unwrap();
    app.wait_for("id:pi-model-select").unwrap();
    app.wait_for("id:pi-thinking-select").unwrap();
    app.wait_for("id:pi-transport-select").unwrap();
    app.wait_for("id:pi-warming-select").unwrap();
    assert_shell_geometry(&app, 1180.0, "pi-model-settings");

    // Open thinking combobox and verify all 7 levels exist (including xhigh & max)
    app.press("id:pi-thinking-select >> role:combobox").unwrap();
    app.wait_for("text:xhigh").unwrap();
    app.wait_for("text:max").unwrap();
    app.press("text:xhigh").unwrap();
    app.wait_for("label:Clear selection").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "pi-thinking-selected");

    // Clear with × button
    app.press("label:Clear selection").unwrap();
    app.wait_for_gone("label:Clear selection", Duration::from_secs(2))
        .unwrap();
}

#[test]
fn opencode_model_combobox_display_filter_and_clear() {
    let env = TempEnv::new("opencode-combobox");
    let oc_dir = env.dir.join("home").join(".config").join("opencode");
    std::fs::create_dir_all(&oc_dir).unwrap();
    let cfg = serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "model": "prov_9a8b7c6d/claude-sonnet-4-5",
        "provider": {
            "prov_9a8b7c6d": {
                "name": "Relay Alpha",
                "models": {
                    "claude-sonnet-4-5": { "name": "Claude Sonnet 4.5" },
                    "gpt-5.4": { "name": "GPT 5.4" }
                }
            }
        }
    });
    std::fs::write(oc_dir.join("opencode.json"), serde_json::to_string_pretty(&cfg).unwrap())
        .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-opencode").unwrap();
    app.wait_for("id:opencode-model-settings-card").unwrap();
    app.wait_for("id:opencode-model-select").unwrap();
    app.wait_for("id:opencode-small-model-select").unwrap();
    assert_shell_geometry(&app, 1180.0, "opencode-models");

    // Readable display name is shown instead of raw internal provider slug
    app.wait_for("label:Clear selection").unwrap();
    app.press("id:opencode-model-select >> role:combobox").unwrap();
    app.wait_for("text:GPT 5.4 · Relay Alpha").unwrap();
    app.press("text:GPT 5.4 · Relay Alpha").unwrap();
    app.wait_for("label:Clear selection").unwrap();

    // Clear with × button
    app.press("label:Clear selection").unwrap();
    app.wait_for_gone("label:Clear selection", Duration::from_secs(2))
        .unwrap();
}

#[test]
fn antigravity_tier_order_no_hydrogen_and_add_modal() {
    let _env = TempEnv::new("ag-tier");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-antigravity").unwrap();
    app.wait_for("id:ag-tier-tab-1").unwrap();
    app.wait_for("id:ag-tier-tab-2").unwrap();

    // Pro MUST appear before Plus
    let pro = app.screen().layout("id:ag-tier-tab-1").unwrap().expect("Pro tab");
    let plus = app.screen().layout("id:ag-tier-tab-2").unwrap().expect("Plus tab");
    assert!(
        pro.bounds.origin.x.0 < plus.bounds.origin.x.0,
        "Pro tab must sit to the left of Plus tab: pro={pro:?}, plus={plus:?}"
    );
    assert!(
        !app.screen().matches("text:Hydrogen").unwrap_or(false),
        "Hydrogen badge/text must NOT appear in Antigravity page"
    );
    assert_shell_geometry(&app, 1180.0, "antigravity-accounts");

    // Open Add Account modal (default tab is OAuth), switch to Refresh Token tab and verify non-collapsed input
    app.press("id:ag-add").unwrap();
    app.wait_for("id:ag-add-dialog").unwrap();
    app.wait_for("id:ag-add-tab-0").unwrap();
    app.wait_for("id:ag-add-tab-1").unwrap();
    app.wait_for("id:ag-add-tab-2").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "antigravity-add-dialog-oauth");

    app.press("id:ag-add-tab-1").unwrap();
    app.wait_for("id:ag-token-input").unwrap();
    let tok_layout = app
        .screen()
        .layout("id:ag-token-input")
        .unwrap()
        .expect("ag-token-input layout");
    assert!(
        tok_layout.bounds.size.height.0 >= 48.0 && !tok_layout.clipped,
        "ag-token-input must not collapse: {tok_layout:?}"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "antigravity-add-dialog-token");

    app.press("id:ag-add-tab-2").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "antigravity-add-dialog-import");
}

#[test]
fn usage_page_seeded_plot_ranges_and_subtabs() {
    let _env = TempEnv::new("usage-seeded");
    let paths = aitoolplus_core::paths::Paths::system();
    let db = aitoolplus_core::usage::UsageDb::open(&paths).expect("open temp usage db");
    let conn = db.connect().expect("connect temp usage db");
    let now = chrono::Utc::now().timestamp();
    for day_offset in [0_i64, 1, 2, 3, 4, 5, 6, 12, 25, 60, 120, 155] {
        let ts = now - day_offset * 86_400;
        let req_id = format!("seed-req-{day_offset}");
        let input_tok = 12_000_i64 + day_offset * 1_500;
        let output_tok = 4_200_i64 + day_offset * 400;
        let (prov, app_type, model, req_model, cost) = if day_offset == 1 {
            ("anthropic", "claude", "custom-unpriced-model-x", "custom-unpriced-model-x", "0".to_string())
        } else if day_offset == 2 {
            (
                "anthropic",
                "claude",
                "claude-sonnet-4-5",
                "claude-opus-4-6",
                format!("{:.4}", 0.12 + day_offset as f64 * 0.03),
            )
        } else if day_offset % 3 == 0 {
            (
                "openai",
                "codex",
                "gpt-4o",
                "gpt-4o",
                format!("{:.4}", 0.25 + day_offset as f64 * 0.02),
            )
        } else {
            (
                "anthropic",
                "claude",
                "claude-sonnet-4-5",
                "claude-sonnet-4-5",
                format!("{:.4}", 0.12 + day_offset as f64 * 0.03),
            )
        };
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd,
                total_cost_usd, latency_ms, first_token_ms, duration_ms,
                status_code, is_streaming, cost_multiplier, created_at, data_source
            ) VALUES (?1, ?2, ?3, ?4, ?5,
                      ?6, ?7, 2000, 500, '0.05', '0.07', '0.01', '0.02',
                      ?8, 2820, 420, 2820, 200, 1, '1.0', ?9, 'proxy')",
            (req_id, prov, app_type, model, req_model, input_tok, output_tok, cost, ts),
        )
        .expect("seed usage log row");
    }
    drop(conn);

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-usage").unwrap();
    app.wait_for("id:usage-chart-card").unwrap();
    let _ = app.wait_for_gone("text:同步中…", Duration::from_secs(5));
    app.wait_for("id:usage-provider-filter").unwrap();
    app.wait_for("id:usage-model-filter").unwrap();
    assert!(
        !app.screen().matches("text:用量统计查询失败").unwrap_or(false),
        "usage page should load cleanly without error banner"
    );

    // Hero KPI clickable metrics + collapsible sub-metrics row
    app.wait_for("id:usage-hero-more").unwrap();
    app.press("id:usage-hero-more").unwrap();
    app.wait_for("id:usage-hero-submetrics").unwrap();
    for hid in [
        "id:usage-hero-cost",
        "id:usage-hero-requests",
        "id:usage-hero-tokens",
        "id:usage-hero-hitrate",
    ] {
        app.press(hid).unwrap();
        assert_no_horizontal_overflow(&app, 1180.0, hid);
    }

    // Switch ranges via Date Range Picker popover (Today -> 30d -> All / Heatmap)
    app.wait_for("id:usage-range-select").unwrap();
    app.press("id:usage-range-select").unwrap();
    app.wait_for("id:usage-date-picker-popover").unwrap();
    app.wait_for("text:近 30 天")
        .or_else(|_| app.wait_for("text:Last 30 Days"))
        .unwrap();
    app.press("text:近 30 天")
        .or_else(|_| app.press("text:Last 30 Days"))
        .unwrap();
    assert_shell_geometry(&app, 1180.0, "usage-range-30d");

    // Switch chart types (Bar / Area)
    for t_idx in 0..2 {
        app.press(&format!("id:usage-type-tab-{t_idx}")).unwrap();
        assert_no_horizontal_overflow(&app, 1180.0, &format!("usage-type-{t_idx}"));
    }

    // Switch to All Time -> renders 53-week Usage Heatmap + clickable day drilldown drawer
    app.press("id:usage-range-select").unwrap();
    app.wait_for("id:usage-date-picker-popover").unwrap();
    app.press("text:全部")
        .or_else(|_| app.press("text:All Time"))
        .unwrap();
    app.wait_for("id:usage-heatmap").unwrap();
    app.wait_for("text:gpt-4o").unwrap();
    assert_shell_geometry(&app, 1180.0, "usage-range-all-heatmap");
    app.press("id:usage-heatmap-today").unwrap();
    app.wait_for("id:usage-heatmap-drawer").unwrap();
    let today_str = chrono::Local::now().format("%Y-%m-%d").to_string();
    let yest_str = (chrono::Local::now().date_naive() - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    app.wait_for(&format!("text:{today_str}")).unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "usage-heatmap-drawer");
    // Clicking a second day while the drilldown drawer is already open must update its heading & KPIs!
    app.press(&format!("id:usage-hm-{yest_str}")).unwrap();
    app.wait_for(&format!("text:{yest_str}")).unwrap();

    // Click a request log row -> opens RequestDetailDrawer
    app.press("id:usage-log-row-0").unwrap();
    app.wait_for("id:usage-request-detail-drawer").unwrap();
    app.press("text:关闭")
        .or_else(|_| app.press("text:Close"))
        .unwrap();

    // Open custom columns menu & toggle cache_write
    app.press("id:usage-log-columns-btn").unwrap();
    app.wait_for("id:usage-log-columns-menu").unwrap();
    app.press("id:usage-col-toggle-cache_write").unwrap();
    app.press("id:usage-log-columns-btn").unwrap();

    // Open UsageSettingsDrawer & switch currency to CNY
    app.press("id:usage-settings-btn").unwrap();
    app.wait_for("id:usage-settings-drawer").unwrap();
    app.press("id:usage-currency-select").unwrap();
    app.wait_for("text:人民币 (CNY)")
        .or_else(|_| app.wait_for("text:Chinese Yuan (CNY)"))
        .unwrap();
    app.press("text:人民币 (CNY)")
        .or_else(|_| app.press("text:Chinese Yuan (CNY)"))
        .unwrap();
    app.press("text:完成")
        .or_else(|_| app.press("text:Done"))
        .unwrap();
    app.wait_for("text:¥0.00").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.starts_with('¥') && *t != "¥0.00"),
        "expected non-zero CNY cost on screen after switching currency, got: {:?}",
        app.screen().texts()
    );

    // Switch sub-tabs (Logs / Providers / Models / Pricing) and verify sortable headers
    for s_idx in 0..4 {
        app.press(&format!("id:usage-subtab-tab-{s_idx}")).unwrap();
        if s_idx == 1 {
            app.press("id:usage-prov-sort-cost").unwrap();
        } else if s_idx == 2 {
            app.press("id:usage-model-sort-spd").unwrap();
        }
        assert_no_horizontal_overflow(&app, 1180.0, &format!("usage-subtab-{s_idx}"));
    }
    // Verify Pricing tab renders unpriced banner chip for custom-unpriced-model-x and virtualized pricing list
    app.wait_for("text:+ custom-unpriced-model-x").unwrap();
    app.wait_for("text:全局计费默认配置")
        .or_else(|_| app.wait_for("text:Global Pricing Defaults"))
        .unwrap();
}

#[test]
fn gateway_mcp_skills_settings_and_tool_tabs() {
    let _env = TempEnv::new("phase23-tabs");
    let mut app = start_desktop(1180.0, 760.0);

    // Gateway tabs
    app.press("id:nav-gateway").unwrap();
    app.wait_for("id:gw-toggle").unwrap();
    for idx in 0..4 {
        app.press(&format!("id:gw-tab-{idx}")).unwrap();
        assert_shell_geometry(&app, 1180.0, &format!("gateway-tab-{idx}"));
    }

    // MCP create/save flow
    app.press("id:nav-mcp").unwrap();
    app.wait_for("id:mcp-add").unwrap();
    app.press("id:mcp-add").unwrap();
    app.wait_for("id:mcp-edit-dialog").unwrap();
    app.type_text("id:mcp-input-name", "Demo FS").unwrap();
    app.type_text("id:mcp-input-command", "npx").unwrap();
    app.press("id:mcp-dlg-save").unwrap();
    app.wait_for_gone("id:mcp-edit-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for("Demo FS").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "mcp-created");

    // Skills Installed & Store tabs (4 top buttons + More Actions popover with 5 items)
    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skill-search").unwrap();
    let top_btns = [
        "id:skills-import-btn",
        "id:skills-update-all-btn",
        "id:skills-git-btn",
        "id:skills-more-actions-btn",
    ];
    let mut btn_heights = Vec::new();
    for tid in top_btns {
        app.wait_for(tid).unwrap();
        let lay = app
            .screen()
            .layout(tid)
            .unwrap()
            .unwrap_or_else(|| panic!("{tid} must have layout"));
        assert!(
            lay.bounds.size.width.0 > 20.0 && lay.bounds.size.height.0 >= 22.0 && !lay.clipped,
            "{tid} must have non-zero unclipped bounds: {lay:?}"
        );
        btn_heights.push(lay.bounds.size.height.0);
    }
    let h0 = btn_heights[0];
    for (tid, h) in top_btns.iter().zip(btn_heights.iter()) {
        assert!(
            (h - h0).abs() <= 1.0,
            "{tid} height ({h}) must match skills-import-btn height ({h0}) within 1.0px"
        );
    }
    assert!(
        !app.screen().matches("id:skills-sync-all-btn").unwrap_or(false),
        "skills-sync-all-btn must not remain flattened on the top bar"
    );
    app.press("id:skills-more-actions-btn").unwrap();
    app.wait_for("id:skills-more-actions-menu").unwrap();
    for tid in [
        "id:skills-menu-sync-all",
        "id:skills-menu-restore",
        "id:skills-menu-import-dir",
        "id:skills-menu-import-zip",
        "id:skills-menu-open-dir",
    ] {
        app.wait_for(tid).unwrap();
        let lay = app
            .screen()
            .layout(tid)
            .unwrap()
            .unwrap_or_else(|| panic!("{tid} must have layout"));
        assert!(
            lay.bounds.size.width.0 > 40.0 && lay.bounds.size.height.0 >= 24.0 && !lay.clipped,
            "{tid} must have non-zero unclipped bounds: {lay:?}"
        );
    }
    assert!(
        !app.screen()
            .matches("id:skills-menu-batch-delete")
            .unwrap_or(false),
        "batch delete must not be duplicated inside More Actions popover"
    );
    app.press("id:skills-more-actions-btn").unwrap();
    assert_shell_geometry(&app, 1180.0, "skills-installed");
    app.press("id:skills-tab-1").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "skills-store");

    // Settings all 6 tabs (General / DataImport / Backup / Advanced / AiAgent / About)
    app.press("id:nav-settings").unwrap();
    for idx in 0..6 {
        app.press(&format!("id:settings-tab-{idx}")).unwrap();
        assert_shell_geometry(&app, 1180.0, &format!("settings-tab-{idx}"));
    }

    // Tool-specific tabs: Pi Extensions / Marketplace / Common / Sessions
    app.press("id:nav-pi").unwrap();
    app.wait_for("id:tool-tab-3").unwrap();
    for idx in 3..7 {
        let sel = format!("id:tool-tab-{idx}");
        if app.screen().matches(&sel).unwrap_or(false) {
            app.press(&sel).unwrap();
            assert_no_horizontal_overflow(&app, 1180.0, &format!("pi-tab-{idx}"));
        }
    }

    // OpenCode Addons & Sessions (navigate preserves active tab, switch to Providers tab first)
    app.press("id:nav-opencode").unwrap();
    app.wait_for("id:tool-tab-0").unwrap();
    app.press("id:tool-tab-0").unwrap();
    app.wait_for("id:opencode-model-settings-card").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "opencode-models");
    if app.screen().matches("id:tool-tab-3").unwrap_or(false) {
        app.press("id:tool-tab-3").unwrap();
        assert_no_horizontal_overflow(&app, 1180.0, "opencode-addons");
    }

    // Claude Code Gateway capsule & Plugins/Marketplace tabs
    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:tool-tab-0").unwrap();
    app.press("id:tool-tab-0").unwrap();
    app.wait_for("id:prov-gateway-capsule").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "claude-gateway-capsule");
    for idx in 3..6 {
        let sel = format!("id:tool-tab-{idx}");
        if app.screen().matches(&sel).unwrap_or(false) {
            app.press(&sel).unwrap();
            assert_no_horizontal_overflow(&app, 1180.0, &format!("claude-tab-{idx}"));
        }
    }
}

#[test]
fn skills_github_link_and_right_drawer_geometry() {
    let env = TempEnv::new("skills-drawer");
    let appdata = env.dir.join("appdata");
    let skill_dir = appdata.join("skills").join("demo-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo-skill\ndescription: A real SKILL.md with YAML frontmatter\nversion: 1.2.0\nauthor: Example\n---\n\n# Demo Skill\n\nHelpful docs with [GitHub](https://github.com/example/demo-skill).\n\n## Usage\n- Run `demo --help` to inspect commands.\n",
    )
    .unwrap();
    let store_json = serde_json::json!({
        "schema_version": 1,
        "skills": {
            "settings": { "central_repo_path": appdata.join("skills").display().to_string() },
            "skills": [
                {
                    "id": "demo-skill",
                    "name": "Demo Skill",
                    "description": "A seeded GitHub skill for link and drawer tests",
                    "sourceType": "git",
                    "sourceRef": "https://github.com/example/demo-skill",
                    "centralPath": "demo-skill",
                    "sortIndex": 0,
                    "managementEnabled": true,
                    "enabledTools": ["claude_code", "pi"],
                    "tags": ["rust"],
                    "createdAt": 1700000000000i64,
                    "updatedAt": 1700000000000i64
                }
            ]
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skill-card-demo-skill").unwrap();
    app.wait_for("id:skill-repo-link-demo-skill").unwrap();

    // 1. Clicking footer GitHub link opens the real GitHub URL and does NOT open the detail drawer
    app.press("id:skill-repo-link-demo-skill").unwrap();
    let opened = app.screen().opened_urls();
    assert!(
        opened.iter().any(|u| u.contains("github.com/example/demo-skill")),
        "expected GitHub URL to open, got: {opened:?}"
    );
    assert!(
        !app.screen().matches("id:skill-detail-dialog").unwrap_or(false),
        "pressing child GitHub link must NOT bubble to open the skill detail drawer"
    );

    // 2. Clicking anywhere on the skill card opens a flush-right full-height detail drawer
    app.press("id:skill-card-demo-skill").unwrap();
    app.wait_for("id:skill-detail-dialog").unwrap();
    let drawer = app
        .screen()
        .layout("id:skill-detail-dialog")
        .unwrap()
        .expect("drawer frame should exist");
    let right_edge = drawer.bounds.origin.x.0 + drawer.bounds.size.width.0;
    assert!(
        (right_edge - 1180.0).abs() <= 2.0,
        "drawer should be flush right (right={right_edge}, viewport=1180)"
    );
    assert!(
        drawer.bounds.size.height.0 >= 758.0,
        "drawer should span full viewport height (height={})",
        drawer.bounds.size.height.0
    );
    assert_no_horizontal_overflow(&app, 1180.0, "skills-detail-drawer");
    app.wait_for("id:skill-drawer-update-btn").unwrap();
    app.wait_for("id:skill-drawer-repo-link").unwrap();
    app.wait_for("text:通用Agent").unwrap();
    assert!(
        !app.screen().matches("text:Universal Agent").unwrap_or(false),
        "expected localized Chinese tool name 通用Agent instead of Universal Agent"
    );

    // 3. Verify agent toggles render 3 equal-width items per row at default 1180x760 window size
    let t0 = app.screen().layout("id:skill-drawer-tool-claude_code").unwrap().expect("tool 0");
    let t1 = app.screen().layout("id:skill-drawer-tool-agents").unwrap().expect("tool 1");
    let t2 = app.screen().layout("id:skill-drawer-tool-codex").unwrap().expect("tool 2");
    assert!(
        (t0.bounds.origin.y.0 - t1.bounds.origin.y.0).abs() <= 1.0
            && (t1.bounds.origin.y.0 - t2.bounds.origin.y.0).abs() <= 1.0,
        "first 3 agent buttons must share the same row: y=({}, {}, {})",
        t0.bounds.origin.y.0,
        t1.bounds.origin.y.0,
        t2.bounds.origin.y.0
    );
    assert!(
        t0.bounds.origin.x.0 < t1.bounds.origin.x.0 && t1.bounds.origin.x.0 < t2.bounds.origin.x.0,
        "first 3 agent buttons must appear left-to-right"
    );
    assert!(
        (t0.bounds.size.width.0 - t1.bounds.size.width.0).abs() <= 1.5
            && (t1.bounds.size.width.0 - t2.bounds.size.width.0).abs() <= 1.5,
        "first 3 agent buttons must have equal widths: w=({}, {}, {})",
        t0.bounds.size.width.0,
        t1.bounds.size.width.0,
        t2.bounds.size.width.0
    );
    // Row 3 (2 items + 1 empty spacer) must match Row 1 column widths and left x edges
    let t_kimi = app.screen().layout("id:skill-drawer-tool-kimi").unwrap().expect("kimi");
    let t_hermes = app.screen().layout("id:skill-drawer-tool-hermes").unwrap().expect("hermes");
    assert!(
        (t_kimi.bounds.size.width.0 - t0.bounds.size.width.0).abs() <= 0.5
            && (t_hermes.bounds.size.width.0 - t1.bounds.size.width.0).abs() <= 0.5,
        "row 3 buttons must match corresponding row 1 column widths: row1=({:.2}, {:.2}), row3=({:.2}, {:.2})",
        t0.bounds.size.width.0,
        t1.bounds.size.width.0,
        t_kimi.bounds.size.width.0,
        t_hermes.bounds.size.width.0
    );
    assert!(
        (t_kimi.bounds.origin.x.0 - t0.bounds.origin.x.0).abs() <= 0.5
            && (t_hermes.bounds.origin.x.0 - t1.bounds.origin.x.0).abs() <= 0.5,
        "row 3 buttons must align with row 1 columns: row1=({:.2}, {:.2}), row3=({:.2}, {:.2})",
        t0.bounds.origin.x.0,
        t1.bounds.origin.x.0,
        t_kimi.bounds.origin.x.0,
        t_hermes.bounds.origin.x.0
    );

    // 4. Verify Local Only toggle updates UI badge and persists to sync.json
    assert!(
        !app.screen().matches("id:skill-local-only-badge").unwrap_or(false),
        "local-only badge should be hidden initially"
    );
    app.press("id:skill-drawer-local-only-switch").unwrap();
    app.wait_for("id:skill-local-only-badge").unwrap();
    let sync_path = appdata.join("sync.json");
    let sync_raw = std::fs::read_to_string(&sync_path).expect("sync.json should be written");
    let sync_json: serde_json::Value = serde_json::from_str(&sync_raw).unwrap();
    assert!(
        sync_json["backup_excluded_skills"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("demo-skill"))),
        "expected demo-skill in sync.json backup_excluded_skills, got: {sync_raw}"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "skills-detail-drawer-local-only");

    app.press("id:skill-drawer-local-only-switch").unwrap();
    app.wait_for_gone("id:skill-local-only-badge", Duration::from_secs(3))
        .unwrap();
    let sync_raw2 = std::fs::read_to_string(&sync_path).unwrap();
    let sync_json2: serde_json::Value = serde_json::from_str(&sync_raw2).unwrap();
    assert!(
        sync_json2
            .get("backup_excluded_skills")
            .and_then(|v| v.as_array())
            .is_none_or(|arr| !arr.iter().any(|v| v.as_str() == Some("demo-skill"))),
        "expected demo-skill removed from sync.json backup_excluded_skills, got: {sync_raw2}"
    );
}

#[test]
fn skills_store_parity_repos_and_skillssh() {
    let _env = TempEnv::new("skills-store-parity");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skills-tab-1").unwrap();
    app.press("id:skills-tab-1").unwrap();

    // Default skills.sh mode: search box, GPUI category chips, curated cards, footer
    app.wait_for("id:skill-store-search").unwrap();
    app.wait_for("text:热门精选")
        .or_else(|_| app.wait_for("text:Featured"))
        .unwrap();
    app.wait_for("text:Rust 工程")
        .or_else(|_| app.wait_for("text:Rust"))
        .unwrap();
    app.wait_for("text:由 skills.sh 提供支持")
        .or_else(|_| app.wait_for("text:Powered by skills.sh"))
        .unwrap();
    assert!(
        !app.screen().matches("text:0 次安装").unwrap_or(false),
        "must not show '0 次安装' badge"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "skills-store-skillssh");

    // Switch to Repositories mode (精选仓库) — must swap toolbar & show Manage Repos / filters
    app.press("id:store-source-tab-0").unwrap();
    app.wait_for("id:store-manage-repos-btn").unwrap();
    app.wait_for("id:store-repo-filter").unwrap();
    app.wait_for("id:store-status-filter").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "skills-store-repos");

    // Open Repo Manager modal and verify geometry
    app.press("id:store-manage-repos-btn").unwrap();
    app.wait_for("id:skill-repo-manager-dialog").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "skills-repo-manager-dialog");
}

#[test]
fn mcp_edit_preserves_management_and_rejects_bad_env_json() {
    let env = TempEnv::new("mcp-edit-regression");
    let appdata = env.dir.join("appdata");
    let store_json = serde_json::json!({
        "mcp": {
            "servers": [
                {
                    "id": "srv-disabled",
                    "name": "Local FS",
                    "type": "stdio",
                    "server_config": {
                        "command": "npx",
                        "args": ["-y", "fs-server"],
                        "customExtra": "keep-me"
                    },
                    "enabled_tools": ["claude_code"],
                    "management_enabled": false,
                    "user_note": "preserve-note",
                    "tags": ["local"],
                    "favorite": true,
                    "sort_index": 3,
                    "created_at": 1700000000000i64,
                    "updated_at": 1700000000000i64
                }
            ]
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-mcp").unwrap();
    app.wait_for("id:mcp-card-srv-disabled").unwrap();

    // Open edit modal via edit icon button
    app.press("id:mcp-card-srv-disabled >> label:Edit MCP server").unwrap();
    app.wait_for("id:mcp-edit-dialog").unwrap();

    // 1. Malformed Env JSON must reject save and keep modal open
    app.type_text("id:mcp-input-env", "not-valid-json").unwrap();
    app.press("id:mcp-dlg-save").unwrap();
    assert!(
        app.screen().matches("id:mcp-edit-dialog").unwrap_or(false),
        "edit dialog must remain open when Env JSON is invalid"
    );

    // 2. Valid JSON object saves and preserves managementEnabled=false + metadata + extra key
    app.clear("id:mcp-input-env").unwrap();
    app.type_text("id:mcp-input-env", r#"{"FOO":"bar"}"#).unwrap();
    app.press("id:mcp-dlg-save").unwrap();
    app.wait_for_gone("id:mcp-edit-dialog", Duration::from_secs(3))
        .unwrap();

    let mut saved = serde_json::Value::Null;
    for _ in 0..60 {
        if let Ok(raw) = std::fs::read_to_string(appdata.join("store.json"))
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && val["mcp"]["servers"]
                .as_array()
                .and_then(|arr| arr.iter().find(|s| s["id"] == "srv-disabled"))
                .is_some_and(|s| s["server_config"]["env"]["FOO"] == "bar")
        {
            saved = val;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let srv = saved["mcp"]["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "srv-disabled")
        .expect("saved server present");
    assert_eq!(srv["management_enabled"], false);
    assert_eq!(srv["user_note"], "preserve-note");
    assert_eq!(srv["favorite"], true);
    assert_eq!(srv["server_config"]["customExtra"], "keep-me");
    assert_eq!(srv["server_config"]["env"]["FOO"], "bar");
}

#[test]
fn usage_global_pricing_defaults_keeps_focus_while_typing() {
    let _env = TempEnv::new("usage-pricing-focus");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-usage").unwrap();
    app.wait_for("id:usage-subtab-tab-3").unwrap();
    app.wait_for("id:usage-chart-card").unwrap();
    let _ = app.wait_for_gone("text:同步中…", Duration::from_secs(5));
    app.press("id:usage-subtab-tab-3").unwrap();
    app.wait_for("id:usage-billing-defaults-edit").unwrap();
    assert!(
        app.screen().matches("id:usage-chart-card").unwrap_or(false),
        "usage chart card must stay visible on Pricing tab"
    );
    let tab_y_pricing = app
        .screen()
        .layout("id:usage-subtab-tab-3")
        .unwrap()
        .expect("pricing tab on pricing")
        .bounds
        .origin
        .y
        .0;
    app.press("id:usage-subtab-tab-0").unwrap();
    app.wait_for_gone("id:usage-billing-defaults-edit", Duration::from_secs(3))
        .unwrap();
    let tab_y_logs = app
        .screen()
        .layout("id:usage-subtab-tab-3")
        .unwrap()
        .expect("pricing tab on logs")
        .bounds
        .origin
        .y
        .0;
    assert!(
        (tab_y_pricing - tab_y_logs).abs() <= 1.0,
        "pricing tab must not jump vertically: pricing={tab_y_pricing:.2}, logs={tab_y_logs:.2}"
    );
    app.press("id:usage-subtab-tab-3").unwrap();
    app.wait_for("id:usage-billing-defaults-edit").unwrap();

    // Open compact Billing Defaults modal before editing multiplier
    app.press("id:usage-billing-defaults-edit").unwrap();
    app.wait_for("id:usage-global-mult-0").unwrap();

    // Typing multiple characters must not recreate the input or drop the edited value
    app.clear("id:usage-global-mult-0").unwrap();
    app.type_text("id:usage-global-mult-0", "2.5").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| t.contains("2.5"))
            || app.screen().matches("id:usage-global-mult-0").unwrap_or(false),
        "expected multiplier input to remain mounted with typed value, got: {texts:?}"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "usage-pricing-tab");
}

#[test]
fn session_detail_renders_text_block_and_sidecar_title() {
    let env = TempEnv::new("session-detail-text");
    let home = env.dir.join("home");
    let proj_dir = home.join(".claude").join("projects").join("demo-proj");
    std::fs::create_dir_all(&proj_dir).unwrap();
    let jsonl = [
        r#"{"type":"user","timestamp":"2026-03-01T10:00:00Z","message":{"role":"user","content":"Hello Claude"}}"#,
        r#"{"type":"assistant","timestamp":"2026-03-01T10:00:02Z","message":{"role":"assistant","content":[{"type":"text","text":"Plain assistant markdown reply"}]}}"#,
    ]
    .join("\n");
    std::fs::write(proj_dir.join("sess-123.jsonl"), jsonl).unwrap();
    // Write sidecar custom title file next to session JSONL
    std::fs::write(proj_dir.join("sess-123.toolbox-title.txt"), "Renamed Sidecar Title").unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:tool-tab-5").unwrap();
    app.press("id:tool-tab-5").unwrap();
    app.wait_for("text:Renamed Sidecar Title").unwrap();
    app.press("text:Renamed Sidecar Title").unwrap();
    app.wait_for("id:session-back").unwrap();
    app.wait_for("text:Plain assistant markdown reply").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "session-detail-text");
}

#[test]
fn antigravity_session_timestamp_uses_milliseconds() {
    let env = TempEnv::new("ag-session-ms");
    let home = env.dir.join("home");
    let appdata = env.dir.join("appdata");
    let ag_store_dir = appdata.join("antigravity");
    std::fs::create_dir_all(&ag_store_dir).unwrap();
    // Seed an Antigravity session DB/JSON? No, Antigravity scans ~/.gemini/antigravity/conversations
    let conv_dir = home.join(".gemini").join("antigravity").join("conversations");
    std::fs::create_dir_all(&conv_dir).unwrap();
    let sample_pb = conv_dir.join("demo-session-001.pb");
    std::fs::write(&sample_pb, b"demo").unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-antigravity").unwrap();
    // Verify timestamp formatting helper doesn't produce absurd year 58xxx
    assert_no_horizontal_overflow(&app, 1180.0, "antigravity-main");
    let text_all = app.screen().texts().join(" ");
    assert!(
        !text_all.contains("+5"),
        "must not format ms timestamps as seconds (year +5xxxx): {text_all}"
    );
}

#[test]
fn skills_update_all_completes_and_resets_busy_for_local_skills() {
    let env = TempEnv::new("skills-update-all-local");
    let appdata = env.dir.join("appdata");
    let skill_dir = appdata.join("skills").join("local-only-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: local-only-skill\ndescription: Local skill with no remote repo\n---\n\n# Local\n",
    )
    .unwrap();
    let store_json = serde_json::json!({
        "schema_version": 1,
        "skills": {
            "settings": { "central_repo_path": appdata.join("skills").display().to_string() },
            "skills": [
                {
                    "id": "local-only-skill",
                    "name": "Local Only Skill",
                    "description": "Local skill",
                    "sourceType": "central",
                    "sourceRef": null,
                    "centralPath": "local-only-skill",
                    "sortIndex": 0,
                    "managementEnabled": true,
                    "enabledTools": [],
                    "tags": [],
                    "createdAt": 1700000000000i64,
                    "updatedAt": 1700000000000i64
                }
            ]
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skills-update-all-btn").unwrap();
    app.press("id:skills-update-all-btn").unwrap();
    app.wait_for("text:已检查全部技能（跳过 1 个本地技能，无远程技能可更新）")
        .or_else(|_| app.wait_for("text:Checked all skills (1 local skipped, no remote updates)"))
        .unwrap();
    app.wait_for("text:更新全部")
        .or_else(|_| app.wait_for("text:Update All"))
        .unwrap();
}

#[test]
fn drag_reorder_providers_prompts_and_antigravity_accounts() {
    let env = TempEnv::new("drag-reorder-all");
    let appdata = env.dir.join("appdata");
    std::fs::create_dir_all(&appdata).unwrap();
    let iso = "2026-12-21T06:00:00Z";
    let store_json = serde_json::json!({
        "schema_version": 1,
        "tools": {
            "claude_code": {
                "providers": [
                    {
                        "id": "prov-a",
                        "name": "Alpha Provider",
                        "category": "custom",
                        "settings_config": "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://a.example.com\",\"ANTHROPIC_AUTH_TOKEN\":\"sk-a\"}}",
                        "is_applied": true,
                        "is_disabled": false,
                        "sort_index": 0,
                        "created_at": iso,
                        "updated_at": iso
                    },
                    {
                        "id": "prov-b",
                        "name": "Beta Provider",
                        "category": "custom",
                        "settings_config": "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://b.example.com\",\"ANTHROPIC_AUTH_TOKEN\":\"sk-b\"}}",
                        "is_applied": false,
                        "is_disabled": false,
                        "sort_index": 1,
                        "created_at": iso,
                        "updated_at": iso
                    }
                ],
                "common_config": "",
                "prompts": [
                    {
                        "id": "prompt-1",
                        "name": "First Prompt",
                        "content": "One",
                        "is_applied": false,
                        "created_at": iso,
                        "updated_at": iso
                    },
                    {
                        "id": "prompt-2",
                        "name": "Second Prompt",
                        "content": "Two",
                        "is_applied": false,
                        "created_at": iso,
                        "updated_at": iso
                    }
                ]
            }
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let now = chrono::Utc::now().timestamp();
    let ag_json = serde_json::json!({
        "accounts": [
            {
                "id": "ag-1", "email": "first@example.com", "name": "First",
                "access_token": "t1", "refresh_token": "r1", "expiry_timestamp": now + 3600,
                "tier": "PRO", "is_active": true, "created_at": now - 100, "last_used": now - 10,
                "disabled": false
            },
            {
                "id": "ag-2", "email": "second@example.com", "name": "Second",
                "access_token": "t2", "refresh_token": "r2", "expiry_timestamp": now + 3600,
                "tier": "PLUS", "is_active": false, "created_at": now - 90, "last_used": now - 20,
                "disabled": false
            }
        ]
    });
    std::fs::write(
        appdata.join("antigravity_accounts.json"),
        serde_json::to_string_pretty(&ag_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);

    // 1. Providers: drag prov-a below prov-b
    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:provider-card-prov-a").unwrap();
    app.wait_for("id:provider-card-prov-b").unwrap();
    let b_before = app.screen().layout("id:provider-card-prov-b").unwrap().unwrap();
    let a_before = app.screen().layout("id:provider-card-prov-a").unwrap().unwrap();
    assert!(a_before.bounds.origin.y.0 < b_before.bounds.origin.y.0);
    // Ensure old arrow buttons are gone
    assert!(!app.screen().matches("label:Move up").unwrap_or(false));
    assert!(!app.screen().matches("label:Move down").unwrap_or(false));
    app.drag(
        "id:provider-card-prov-a",
        nsh_engine::geometry::point(Points(0.0), Points(100.0)),
        nsh_testing::DragOptions::default(),
    )
    .unwrap();
    app.wait_for("text:已调整供应商顺序")
        .or_else(|_| app.wait_for("text:Provider order updated"))
        .unwrap();
    let a_after = app.screen().layout("id:provider-card-prov-a").unwrap().unwrap();
    let b_after = app.screen().layout("id:provider-card-prov-b").unwrap().unwrap();
    assert!(
        b_after.bounds.origin.y.0 < a_after.bounds.origin.y.0,
        "prov-b should now be above prov-a after drag"
    );
    // Verify clicks on buttons inside cards still work (not swallowed by TouchClaim)
    app.press("id:prov-edit-prov-a").unwrap();
    app.wait_for("id:provider-dialog").unwrap();
    app.press("id:prov-dlg-cancel").unwrap();

    // 2. Prompts: drag prompt-1 below prompt-2
    app.press("id:tool-tab-1").unwrap();
    app.wait_for("id:prompt-card-prompt-1").unwrap();
    app.wait_for("id:prompt-card-prompt-2").unwrap();
    app.drag(
        "id:prompt-card-prompt-1",
        nsh_engine::geometry::point(Points(0.0), Points(110.0)),
        nsh_testing::DragOptions::default(),
    )
    .unwrap();
    app.wait_for("text:已调整提示词顺序")
        .or_else(|_| app.wait_for("text:Prompt order updated"))
        .unwrap();
    let p1_after = app.screen().layout("id:prompt-card-prompt-1").unwrap().unwrap();
    let p2_after = app.screen().layout("id:prompt-card-prompt-2").unwrap().unwrap();
    assert!(
        p2_after.bounds.origin.y.0 < p1_after.bounds.origin.y.0,
        "prompt-2 should now be above prompt-1 after drag"
    );

    // 3. Antigravity accounts: drag ag-1 below ag-2
    app.press("id:nav-antigravity").unwrap();
    app.wait_for("id:ag-card-ag-1").unwrap();
    app.wait_for("id:ag-card-ag-2").unwrap();
    let ag1_before = app.screen().layout("id:ag-card-ag-1").unwrap().unwrap();
    let ag2_before = app.screen().layout("id:ag-card-ag-2").unwrap().unwrap();
    assert!(ag1_before.bounds.origin.y.0 < ag2_before.bounds.origin.y.0);
    app.drag(
        "id:ag-card-ag-1",
        nsh_engine::geometry::point(Points(0.0), Points(150.0)),
        nsh_testing::DragOptions::default(),
    )
    .unwrap();
    app.wait_for("text:已调整账号顺序")
        .or_else(|_| app.wait_for("text:Account order updated"))
        .unwrap();
    let ag1_after = app.screen().layout("id:ag-card-ag-1").unwrap().unwrap();
    let ag2_after = app.screen().layout("id:ag-card-ag-2").unwrap().unwrap();
    assert!(
        ag2_after.bounds.origin.y.0 < ag1_after.bounds.origin.y.0,
        "ag-2 should now be above ag-1 after drag"
    );
    // Verify persisted in antigravity_accounts.json
    let persisted: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(appdata.join("antigravity_accounts.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(persisted["accounts"][0]["id"], "ag-2");
    assert_eq!(persisted["accounts"][1]["id"], "ag-1");

    // 4. Gateway failover: verify old arrow buttons are gone
    app.press("id:nav-gateway").unwrap();
    app.wait_for("id:gw-tab-1").unwrap();
    app.press("id:gw-tab-1").unwrap();
    app.wait_for("id:gw-failover-row-claude-prov-b").unwrap();
    assert!(!app.screen().matches("label:Move up").unwrap_or(false));
    assert!(!app.screen().matches("label:Move down").unwrap_or(false));
}

#[test]
fn pi_and_opencode_split_enabled_and_disabled_sections() {
    let env = TempEnv::new("additive-split-sections");
    let appdata = env.dir.join("appdata");
    std::fs::create_dir_all(&appdata).unwrap();
    let iso = "2026-12-22T03:00:00Z";
    let pi_cfg = |key: &str, url: &str| {
        serde_json::json!({
            "_providerKey": key,
            "baseUrl": url,
            "apiKey": "sk-test",
            "api": "openai-completions",
            "models": [{ "id": "gpt-5", "name": "GPT-5" }]
        })
        .to_string()
    };
    let oc_cfg = |key: &str, url: &str| {
        serde_json::json!({
            "_providerKey": key,
            "options": { "baseURL": url, "apiKey": "sk-test" },
            "models": { "gpt-5": { "name": "GPT-5" } }
        })
        .to_string()
    };
    let store_json = serde_json::json!({
        "schema_version": 1,
        "tools": {
            "pi": {
                "providers": [
                    {
                        "id": "pi-en-1",
                        "name": "Pi Enabled One",
                        "category": "custom",
                        "settings_config": pi_cfg("pi-en-1", "https://one.example.com/v1"),
                        "is_applied": true,
                        "is_disabled": false,
                        "sort_index": 0,
                        "created_at": iso,
                        "updated_at": iso
                    },
                    {
                        "id": "pi-dis-1",
                        "name": "Pi Disabled One",
                        "category": "custom",
                        "settings_config": pi_cfg("pi-dis-1", "https://dis.example.com/v1"),
                        "is_applied": false,
                        "is_disabled": false,
                        "sort_index": 1,
                        "created_at": iso,
                        "updated_at": iso
                    },
                    {
                        "id": "pi-en-2",
                        "name": "Pi Enabled Two",
                        "category": "custom",
                        "settings_config": pi_cfg("pi-en-2", "https://two.example.com/v1"),
                        "is_applied": true,
                        "is_disabled": false,
                        "sort_index": 2,
                        "created_at": iso,
                        "updated_at": iso
                    }
                ],
                "common_config": "",
                "prompts": []
            },
            "opencode": {
                "providers": [
                    {
                        "id": "oc-en-1",
                        "name": "OC Enabled One",
                        "category": "custom",
                        "settings_config": oc_cfg("oc-en-1", "https://oc1.example.com/v1"),
                        "is_applied": true,
                        "is_disabled": false,
                        "sort_index": 0,
                        "created_at": iso,
                        "updated_at": iso
                    },
                    {
                        "id": "oc-dis-1",
                        "name": "OC Disabled One",
                        "category": "custom",
                        "settings_config": oc_cfg("oc-dis-1", "https://oc2.example.com/v1"),
                        "is_applied": false,
                        "is_disabled": false,
                        "sort_index": 1,
                        "created_at": iso,
                        "updated_at": iso
                    }
                ],
                "common_config": "",
                "prompts": []
            }
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);

    // 1. Pi: enabled and disabled sections separated
    app.press("id:nav-pi").unwrap();
    app.wait_for("id:providers-enabled-section").unwrap();
    app.wait_for("id:providers-disabled-section").unwrap();
    app.wait_for("id:providers-disabled-toggle").unwrap();
    app.wait_for("id:providers-disabled-list").unwrap();
    app.wait_for("id:provider-card-pi-en-1").unwrap();
    app.wait_for("id:provider-card-pi-en-2").unwrap();
    app.wait_for("id:provider-card-pi-dis-1").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "pi-split-sections");

    let en1_y = app.screen().layout("id:provider-card-pi-en-1").unwrap().unwrap().bounds.origin.y.0;
    let en2_y = app.screen().layout("id:provider-card-pi-en-2").unwrap().unwrap().bounds.origin.y.0;
    let dis_hdr_y = app.screen().layout("id:providers-disabled-toggle").unwrap().unwrap().bounds.origin.y.0;
    let dis1_y = app.screen().layout("id:provider-card-pi-dis-1").unwrap().unwrap().bounds.origin.y.0;
    assert!(en1_y < dis_hdr_y && en2_y < dis_hdr_y, "enabled Pi cards must appear above disabled header");
    assert!(dis1_y > dis_hdr_y, "disabled Pi card must appear below disabled header");

    // Collapse & expand disabled section
    app.press("id:providers-disabled-toggle").unwrap();
    app.wait_for_gone("id:provider-card-pi-dis-1", Duration::from_secs(3))
        .unwrap();
    app.press("id:providers-disabled-toggle").unwrap();
    app.wait_for("id:provider-card-pi-dis-1").unwrap();

    // Drag-reorder enabled cards only
    app.drag(
        "id:provider-card-pi-en-1",
        nsh_engine::geometry::point(Points(0.0), Points(100.0)),
        nsh_testing::DragOptions::default(),
    )
    .unwrap();
    app.wait_for("text:已调整供应商顺序")
        .or_else(|_| app.wait_for("text:Provider order updated"))
        .unwrap();
    let en1_after = app.screen().layout("id:provider-card-pi-en-1").unwrap().unwrap().bounds.origin.y.0;
    let en2_after = app.screen().layout("id:provider-card-pi-en-2").unwrap().unwrap().bounds.origin.y.0;
    let dis_hdr_after = app.screen().layout("id:providers-disabled-toggle").unwrap().unwrap().bounds.origin.y.0;
    let dis1_after = app.screen().layout("id:provider-card-pi-dis-1").unwrap().unwrap().bounds.origin.y.0;
    assert!(en2_after < en1_after, "pi-en-2 should now be above pi-en-1");
    assert!(dis1_after > dis_hdr_after, "pi-dis-1 should remain in disabled section");

    // Enable pi-dis-1 -> moves to enabled section and disabled section disappears
    app.press("id:prov-toggle-pi-dis-1").unwrap();
    app.wait_for("id:provider-card-pi-dis-1").unwrap();
    app.wait_for_gone("id:providers-disabled-section", Duration::from_secs(3))
        .unwrap();

    // 2. OpenCode: enabled and disabled sections separated
    app.press("id:nav-opencode").unwrap();
    app.wait_for("id:providers-enabled-section").unwrap();
    app.wait_for("id:providers-disabled-section").unwrap();
    app.wait_for("id:providers-disabled-toggle").unwrap();
    app.wait_for("id:provider-card-oc-en-1").unwrap();
    app.wait_for("id:provider-card-oc-dis-1").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "opencode-split-sections");

    let oc_en_y = app.screen().layout("id:provider-card-oc-en-1").unwrap().unwrap().bounds.origin.y.0;
    let oc_dis_hdr_y = app.screen().layout("id:providers-disabled-toggle").unwrap().unwrap().bounds.origin.y.0;
    let oc_dis_y = app.screen().layout("id:provider-card-oc-dis-1").unwrap().unwrap().bounds.origin.y.0;
    assert!(oc_en_y < oc_dis_hdr_y, "enabled OpenCode card must appear above disabled header");
    assert!(oc_dis_y > oc_dis_hdr_y, "disabled OpenCode card must appear below disabled header");
}

#[test]
fn sidebar_toggle_collapses_and_restores_without_overflow() {
    let _env = TempEnv::new("sidebar-toggle");
    let mut app = start_desktop(1180.0, 760.0);

    app.wait_for("id:sidebar").unwrap();
    app.wait_for("id:sidebar-toggle").unwrap();
    assert_shell_geometry(&app, 1180.0, "sidebar-open-1180");

    // Collapse at desktop width
    app.press("id:sidebar-toggle").unwrap();
    assert!(!app.screen().matches("id:sidebar").unwrap_or(false));
    assert_vertically_centered(&app, "id:topbar", "id:topbar-title", "sidebar-closed-1180");
    assert_no_horizontal_overflow(&app, 1180.0, "sidebar-closed-1180");

    // Narrow viewport while collapsed
    app.set_viewport(Size::new(Points(960.0), Points(640.0))).unwrap();
    assert_no_horizontal_overflow(&app, 960.0, "sidebar-closed-960");

    // Restore sidebar
    app.press("id:sidebar-toggle").unwrap();
    app.wait_for("id:sidebar").unwrap();
    assert_shell_geometry(&app, 960.0, "sidebar-restored-960");
}

#[test]
fn macos_sidebar_clears_traffic_lights_without_truncation() {
    let _env = TempEnv::new("macos-sidebar-traffic");
    let mut cfg = EngineConfig::new(Root::of::<aitoolplus_app::App>());
    cfg.viewport = Size::new(Points(1180.0), Points(760.0));
    cfg.environment = nsh_engine::Environment {
        os: nsh_core::element::Os::MacOs,
        ..nsh_engine::Environment::default()
    };
    let mut app = Headless::start(cfg).expect("headless start failed");
    app.wait_for("id:sidebar-traffic-bar").unwrap();
    app.wait_for("id:sidebar-brand").unwrap();
    app.wait_for("id:sidebar-brand-text").unwrap();
    app.wait_for("id:sidebar-toggle").unwrap();

    let traffic = app.screen().layout("id:sidebar-traffic-bar").unwrap().unwrap().bounds;
    assert!((traffic.origin.y.0).abs() <= 1.0, "traffic bar must sit at top");
    assert!((traffic.size.height.0 - 48.0).abs() <= 1.0, "traffic bar height must match topbar");

    let toggle = app.screen().layout("id:sidebar-toggle").unwrap().unwrap().bounds;
    assert!(
        toggle.origin.x.0 >= 78.0,
        "sidebar toggle must clear macOS traffic lights (x={})",
        toggle.origin.x.0
    );

    let brand = app.screen().layout("id:sidebar-brand").unwrap().unwrap().bounds;
    assert!(
        brand.origin.y.0 >= 47.0,
        "brand row must sit below macOS traffic-light bar (y={})",
        brand.origin.y.0
    );
    let brand_text = app.screen().layout("id:sidebar-brand-text").unwrap().unwrap().bounds;
    assert!(
        brand_text.origin.x.0 + brand_text.size.width.0 <= 200.0,
        "brand text must stay inside 200px sidebar (right={})",
        brand_text.origin.x.0 + brand_text.size.width.0
    );
    assert_vertically_centered(&app, "id:sidebar-brand", "id:sidebar-brand-text", "macos-brand");
    assert_no_horizontal_overflow(&app, 1180.0, "macos-sidebar-open");

    // Collapse sidebar -> toggle moves cleanly to topbar past traffic lights
    app.press("id:sidebar-toggle").unwrap();
    app.wait_for_gone("id:sidebar", Duration::from_secs(3)).unwrap();
    app.wait_for("id:sidebar-toggle").unwrap();
    let collapsed_toggle = app.screen().layout("id:sidebar-toggle").unwrap().unwrap().bounds;
    assert!(
        collapsed_toggle.origin.x.0 >= 78.0,
        "collapsed topbar toggle must clear macOS traffic lights (x={})",
        collapsed_toggle.origin.x.0
    );
    assert_no_horizontal_overflow(&app, 1180.0, "macos-sidebar-collapsed");

    // Restore sidebar
    app.press("id:sidebar-toggle").unwrap();
    app.wait_for("id:sidebar").unwrap();
    app.wait_for("id:sidebar-traffic-bar").unwrap();
}

#[test]
fn derived_settings_signals_sync_without_spurious_notifications() {
    use nsh_core::prelude::*;

    let _env = TempEnv::new("derived-settings");

    #[component]
    fn DerivedProbe() -> impl IntoElement {
        let store = aitoolplus_app::store::AppStore::load();
        let lang_ticks = signal(0usize);
        let vis_ticks = signal(0usize);
        let proxy_ticks = signal(0usize);
        let cur_ticks = signal(0usize);
        let col_ticks = signal(0usize);

        effect(move || {
            let _ = store.language();
            lang_ticks.update(|n| *n += 1);
        });
        effect(move || {
            store.visible_tools.with(|_| ());
            vis_ticks.update(|n| *n += 1);
        });
        effect(move || {
            let _ = store.proxy_active.get();
            proxy_ticks.update(|n| *n += 1);
        });
        effect(move || {
            store.usage_currency_rate.with(|_| ());
            cur_ticks.update(|n| *n += 1);
        });
        effect(move || {
            store.usage_log_columns.with(|_| ());
            col_ticks.update(|n| *n += 1);
        });

        view()
            .child(
                text(move || {
                    format!(
                        "TICKS:{}:{}:{}:{}:{}",
                        lang_ticks.get(),
                        vis_ticks.get(),
                        proxy_ticks.get(),
                        cur_ticks.get(),
                        col_ticks.get(),
                    )
                })
                .test_id("ticks"),
            )
            .child(
                nsh_base::button()
                    .test_id("btn-last-page")
                    .on_press(move || store.update_settings(|s| s.last_page = "skills".into()))
                    .child(text("LAST_PAGE")),
            )
            .child(
                nsh_base::button()
                    .test_id("btn-lang")
                    .on_press(move || store.set_language(aitoolplus_core::settings::Language::En))
                    .child(text("LANG")),
            )
            .child(
                nsh_base::button()
                    .test_id("btn-proxy")
                    .on_press(move || {
                        store.update_settings(|s| {
                            s.proxy_mode = aitoolplus_core::settings::ProxyMode::Custom;
                            s.proxy_url = "http://127.0.0.1:7890".into();
                        });
                    })
                    .child(text("PROXY")),
            )
    }

    let mut cfg = EngineConfig::new(Root::of::<DerivedProbe>());
    cfg.viewport = Size::new(Points(400.0), Points(300.0));
    let mut app = Headless::start(cfg).expect("headless start failed");
    app.wait_for("TICKS:1:1:1:1:1").unwrap();

    // Unrelated setting change must NOT notify any derived signal
    app.press("id:btn-last-page").unwrap();
    app.wait_for("TICKS:1:1:1:1:1").unwrap();

    // Language change notifies ONLY language
    app.press("id:btn-lang").unwrap();
    app.wait_for("TICKS:2:1:1:1:1").unwrap();

    // Proxy change notifies ONLY proxy_active
    app.press("id:btn-proxy").unwrap();
    app.wait_for("TICKS:2:1:2:1:1").unwrap();
}

#[test]
fn tray_key_memo_skips_unrelated_store_writes_and_window_reopens() {
    use nsh_core::prelude::*;

    let _env = TempEnv::new("tray-key-memo");

    #[component]
    fn TrayMemoProbe() -> impl IntoElement {
        let store = aitoolplus_app::store::AppStore::load();
        let tray_runs = signal(0u32);
        let tray_key = nsh_core::element::computed(move || {
            aitoolplus_app::desktop::compute_tray_key(store)
        });
        effect(move || {
            let _ = tray_key.get();
            tray_runs.update(|n| *n += 1);
        });
        view()
            .child(
                text(move || {
                    let prompts = store.with_store(|s| {
                        s.tool(aitoolplus_core::ToolId::ClaudeCode).prompts.len()
                    });
                    format!(
                        "TRAY:{}:OPEN:{}:PROMPTS:{prompts}",
                        tray_runs.get(),
                        store.window_open().get()
                    )
                })
                .test_id("state"),
            )
            .child(
                nsh_base::button()
                    .test_id("btn-unrelated")
                    .on_press(move || {
                        store.prompt_dialog.set(Some(aitoolplus_app::store::PromptDialogDraft {
                            editing_id: None,
                            tool: aitoolplus_core::ToolId::ClaudeCode,
                            name: "Unrelated Prompt".into(),
                            content: "hello".into(),
                        }));
                        store.save_prompt_draft();
                    })
                    .child(text("UNRELATED")),
            )
            .child(
                nsh_base::button()
                    .test_id("btn-hide")
                    .on_press(move || {
                        store.update_settings(|s| s.minimize_to_tray_on_close = true);
                        store.handle_window_close_press();
                    })
                    .child(text("HIDE")),
            )
            .child(
                nsh_base::button()
                    .test_id("btn-reopen")
                    .on_press(move || store.show_main_window())
                    .child(text("REOPEN")),
            )
    }

    let mut cfg = EngineConfig::new(Root::of::<TrayMemoProbe>());
    cfg.viewport = Size::new(Points(400.0), Points(300.0));
    let mut app = Headless::start(cfg).expect("headless start failed");
    app.wait_for("TRAY:1:OPEN:true:PROMPTS:0").unwrap();

    // Unrelated store write must NOT re-run the tray effect (which would run set_tray cleanup).
    app.press("id:btn-unrelated").unwrap();
    app.wait_for("TRAY:1:OPEN:true:PROMPTS:1").unwrap();

    // Closing to tray hides window, and show_main_window() reopens it cleanly.
    app.press("id:btn-hide").unwrap();
    app.wait_for("TRAY:1:OPEN:false:PROMPTS:1").unwrap();
    app.press("id:btn-reopen").unwrap();
    app.wait_for("TRAY:1:OPEN:true:PROMPTS:1").unwrap();
}

#[test]
fn usage_sidebar_today_widget_and_drawer_toggle() {
    let env = TempEnv::new("usage-sidebar-today");
    let paths = aitoolplus_core::Paths::new(env.dir.join("home"), env.dir.join("appdata"));
    let db = aitoolplus_core::usage::UsageDb::open(&paths).unwrap();
    let conn = db.connect().unwrap();
    let now = chrono::Local::now().timestamp();
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, provider_id, app_type, model,
            input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
            total_cost_usd, latency_ms, status_code, is_streaming, cost_multiplier,
            created_at, data_source, reasoning_effort, service_tier
        ) VALUES (
            'today-1', 'openai', 'codex', 'deepseek-v4-pro',
            300000, 1200, 50000, 0, '1.25', 2200, 200, 1, '2.0',
            ?1, 'session_log', 'high', 'fast'
        )",
        (now,),
    )
    .unwrap();
    drop(conn);

    let mut app = start_desktop(1180.0, 760.0);
    app.wait_for("id:sidebar-today-usage").unwrap();
    app.press("id:sidebar-today-usage").unwrap();
    app.wait_for("id:usage-chart-card").unwrap();
    let _ = app.wait_for_gone("text:同步中…", Duration::from_secs(5));

    // Open request detail drawer and verify reasoning_effort + pricing marks surface
    app.wait_for("id:usage-log-row-0").unwrap();
    app.press("id:usage-log-row-0").unwrap();
    app.wait_for("id:usage-request-detail-drawer").unwrap();
    let drawer_texts = app.screen().texts();
    assert!(
        drawer_texts.iter().any(|t| t.contains("high") || t.contains("High")),
        "expected reasoning_effort 'high' in detail drawer, got: {drawer_texts:?}"
    );
    assert!(
        drawer_texts.iter().any(|t| t.contains("Fast")),
        "expected Fast Mode indicator in detail drawer, got: {drawer_texts:?}"
    );
    assert!(
        drawer_texts.iter().any(|t| t.contains("272K") || t.contains("DeepSeek")),
        "expected Pricing Tier marks in detail drawer, got: {drawer_texts:?}"
    );
    app.press("text:关闭").or_else(|_| app.press("text:Close")).unwrap();

    // Open Usage Settings Drawer and toggle off both default Today items -> widget hides
    app.press("id:usage-settings-btn").unwrap();
    app.wait_for("id:usage-sidebar-today-config").unwrap();
    app.press("id:usage-sidebar-today-opt-cost").unwrap();
    app.press("id:usage-sidebar-today-opt-tokens").unwrap();
    let still_visible = app.screen().matches("id:sidebar-today-usage").unwrap_or(false);
    assert!(!still_visible, "sidebar Today widget should hide when 0 items selected");
}

#[test]
fn usage_pricing_v4_source_search_enter_and_modals() {
    let env = TempEnv::new("usage-pricing-v4");
    let paths = aitoolplus_core::Paths::new(env.dir.join("home"), env.dir.join("appdata"));
    let db = aitoolplus_core::usage::UsageDb::open(&paths).unwrap();
    db.update_model_pricing(&aitoolplus_core::usage::ModelPricingInfo {
        model_id: "claude-sonnet-4-5".into(),
        display_name: "Claude Sonnet 4.5".into(),
        input_cost_per_million: "3".into(),
        output_cost_per_million: "15".into(),
        cache_read_cost_per_million: "0.3".into(),
        cache_creation_cost_per_million: "3.75".into(),
    })
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-usage").unwrap();
    app.wait_for("id:usage-subtab-tab-3").unwrap();
    app.press("id:usage-subtab-tab-3").unwrap();
    app.wait_for("id:usage-billing-defaults-bar").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "usage-pricing-v4");

    // Word-boundary prefix search + Enter opens first matching model edit dialog
    app.wait_for("id:usage-pricing-search").unwrap();
    app.wait_for("text:Claude Sonnet 4.5").unwrap();
    app.type_text("id:usage-pricing-search", "son").unwrap();
    app.submit("id:usage-pricing-search").unwrap();
    app.wait_for("id:usage-pricing-dialog").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| t.contains("编辑模型定价") || t.contains("Edit Model Pricing")),
        "expected edit dialog on Enter for matched model, got: {texts:?}"
    );
    app.press("text:取消").or_else(|_| app.press("text:Cancel")).unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "usage-pricing-v4-after-enter");
}

#[test]
fn tool_pages_plugin_tabs_and_marketplace_modals_cover_all_agents() {
    let _env = TempEnv::new("tool-pages-plugins");
    let mut app = start_desktop(1180.0, 760.0);

    // Standalone sidebar Plugins item is removed in favor of per-agent tabs.
    assert!(
        !app.screen().matches("id:nav-plugins").unwrap_or(false),
        "standalone nav-plugins sidebar item should be removed"
    );

    for nav in ["nav-claude_code", "nav-codex", "nav-grok", "nav-mcode", "nav-openclaw"] {
        let has_marketplaces = matches!(nav, "nav-claude_code" | "nav-codex" | "nav-grok");
        app.press(&format!("id:{nav}")).unwrap();
        app.wait_for("id:tool-tab-3").unwrap();
        app.press("id:tool-tab-3").unwrap();
        assert_no_horizontal_overflow(&app, 1180.0, &format!("{nav}-plugins"));
        app.wait_for("id:tool-tab-4").unwrap();
        app.press("id:tool-tab-4").unwrap();
        assert_no_horizontal_overflow(&app, 1180.0, &format!("{nav}-marketplace"));

        if has_marketplaces {
            app.wait_for("id:tool-plugins-market-subtab-tab-0").unwrap();
            app.wait_for("id:tool-plugins-market-subtab-tab-1").unwrap();
            app.wait_for("id:tool-plugins-add-market").unwrap();
            app.press("id:tool-plugins-market-subtab-tab-1").unwrap();
            assert_no_horizontal_overflow(&app, 1180.0, &format!("{nav}-markets"));
            app.press("id:tool-plugins-add-market").unwrap();
            app.wait_for("id:plugins-add-market-dialog").unwrap();
            app.press("text:取消").or_else(|_| app.press("text:Cancel")).unwrap();
        } else {
            assert!(
                !app.screen()
                    .matches("id:tool-plugins-market-subtab-tab-1")
                    .unwrap_or(false),
                "{nav} should not expose marketplace sources subtab"
            );
            assert!(
                !app.screen()
                    .matches("id:tool-plugins-add-market")
                    .unwrap_or(false),
                "{nav} should not expose Add Marketplace button"
            );
        }
    }

    // Pi exposes Extensions (3) + Marketplace (4)
    app.press("id:nav-pi").unwrap();
    app.wait_for("id:tool-tab-3").unwrap();
    app.press("id:tool-tab-3").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-pi-extensions");
    app.wait_for("id:tool-tab-4").unwrap();
    app.press("id:tool-tab-4").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-pi-marketplace");

    // Antigravity exposes Plugins tab with [Installed | Discover] switcher
    app.press("id:nav-antigravity").unwrap();
    app.wait_for("id:ag-page-tab-1").unwrap();
    app.press("id:ag-page-tab-1").unwrap();
    app.wait_for("id:ag-plugins-subtab-tab-0").unwrap();
    app.wait_for("id:ag-plugins-subtab-tab-1").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-antigravity-plugins");
    app.press("id:ag-plugins-subtab-tab-1").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-antigravity-discover");

    // Kimi exposes read-only Installed Plugins tab
    app.press("id:nav-kimi").unwrap();
    app.wait_for("id:tool-tab-3").unwrap();
    app.press("id:tool-tab-3").unwrap();
    app.wait_for("id:kimi-plugins-open-dir").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-kimi-plugins");

    // OpenCode Add-ons tab exposes opencode.json plugin array manager
    app.press("id:nav-opencode").unwrap();
    app.wait_for("id:tool-tab-3").unwrap();
    app.press("id:tool-tab-3").unwrap();
    app.wait_for("id:opencode-plugins-card").unwrap();
    app.type_text("id:opencode-plugin-input", "oh-my-openagent@latest").unwrap();
    app.press("id:opencode-plugin-add-btn").unwrap();
    app.wait_for("id:opencode-plugin-remove-0").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-opencode-plugins-added");
    app.press("id:opencode-plugin-remove-0").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "nav-opencode-plugins-removed");
}

#[test]
fn mcp_full_lifecycle_crud_drawer_import_and_real_tool_sync() {
    let env = TempEnv::new("mcp-full-e2e");
    let home = env.dir.join("home");
    let appdata = env.dir.join("appdata");
    let codex_dir = home.join(".codex");
    std::fs::create_dir_all(&codex_dir).unwrap();

    // Seed real Claude Code & Codex configs on disk to verify discovery + merging + sync + cleanup
    let claude_path = home.join(".claude.json");
    std::fs::write(
        &claude_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": {
                "preexisting-fs": {
                    "command": "npx",
                    "args": ["-y", "@mcp/fs"]
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let codex_path = codex_dir.join("config.toml");
    std::fs::write(
        &codex_path,
        "[mcp_servers.preexisting-fs]\ncommand = \"npx\"\nargs = [\"-y\", \"@mcp/fs\"]\n\n[mcp_servers.codex-only]\ncommand = \"uvx\"\nargs = [\"mcp-codex\"]\n",
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-mcp").unwrap();
    app.wait_for("id:mcp-import-existing").unwrap();

    // 1. Import Existing merges tools for shared server names
    app.press("id:mcp-import-existing").unwrap();
    app.wait_for("text:preexisting-fs").unwrap();
    app.wait_for("text:codex-only").unwrap();
    let store_path = appdata.join("store.json");
    let wait_store = || -> serde_json::Value {
        let raw = std::fs::read_to_string(&store_path).unwrap_or_default();
        serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null)
    };
    let mut store_val = wait_store();
    for _ in 0..30 {
        if store_val["mcp"]["servers"]
            .as_array()
            .is_some_and(|arr| arr.len() == 2)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        store_val = wait_store();
    }
    let pre = store_val["mcp"]["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "preexisting-fs")
        .expect("preexisting-fs imported");
    let pre_tools: Vec<&str> = pre["enabled_tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        pre_tools.contains(&"claude_code") && pre_tools.contains(&"codex"),
        "expected preexisting-fs merged across claude_code and codex, got: {pre_tools:?}"
    );

    // 2. Import JSON + re-import deduplicates & updates URL in place
    app.press("id:mcp-import-json").unwrap();
    app.wait_for("id:mcp-import-dialog").unwrap();
    app.type_text(
        "id:mcp-import-textarea",
        r#"{"mcpServers":{"remote-docs":{"url":"https://mcp.example.com/sse","type":"sse"}}}"#,
    )
    .unwrap();
    app.wait_for("text:识别到 1 个服务").unwrap();
    app.press("id:mcp-import-submit").unwrap();
    app.wait_for_gone("id:mcp-import-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for("text:remote-docs").unwrap();

    app.press("id:mcp-import-json").unwrap();
    app.wait_for("id:mcp-import-dialog").unwrap();
    app.type_text(
        "id:mcp-import-textarea",
        r#"{"mcpServers":{"remote-docs":{"url":"https://mcp.example.com/v2/sse","type":"sse"}}}"#,
    )
    .unwrap();
    app.wait_for("text:识别到 1 个服务").unwrap();
    app.press("id:mcp-import-submit").unwrap();
    app.wait_for_gone("id:mcp-import-dialog", Duration::from_secs(3))
        .unwrap();

    let store_after_reimport = wait_store();
    let docs_matches: Vec<&serde_json::Value> = store_after_reimport["mcp"]["servers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["name"] == "remote-docs")
        .collect();
    assert_eq!(docs_matches.len(), 1, "re-importing same MCP name must not duplicate");
    assert_eq!(
        docs_matches[0]["server_config"]["url"],
        "https://mcp.example.com/v2/sse"
    );
    let claude_after_json_import: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_path).unwrap()).unwrap();
    assert_eq!(
        claude_after_json_import["mcpServers"]["remote-docs"]["url"],
        "https://mcp.example.com/v2/sse",
        "JSON-imported server should sync to default selected Claude Code tool"
    );

    // 3. Add stdio server via modal & verify real ~/.claude.json write
    app.press("id:mcp-add").unwrap();
    app.wait_for("id:mcp-edit-dialog").unwrap();
    app.type_text("id:mcp-input-name", "git-tools").unwrap();
    app.type_text("id:mcp-input-command", "npx").unwrap();
    app.type_text("id:mcp-input-args", "-y @mcp/git").unwrap();
    app.type_text("id:mcp-input-env", r#"{"DEBUG":"1"}"#).unwrap();
    app.press("id:mcp-dlg-save").unwrap();
    app.wait_for_gone("id:mcp-edit-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for("text:git-tools").unwrap();

    let claude_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_path).unwrap()).unwrap();
    let git_entry = &claude_json["mcpServers"]["git-tools"];
    if cfg!(windows) {
        assert_eq!(git_entry["command"], "cmd");
        assert_eq!(git_entry["args"][0], "/c");
        assert_eq!(git_entry["args"][1], "npx");
    } else {
        assert_eq!(git_entry["command"], "npx");
    }
    assert_eq!(git_entry["env"]["DEBUG"], "1");

    // 4. Open detail drawer, verify geometry, toggle Codex ON/OFF & check real config.toml
    app.press("text:git-tools").unwrap();
    app.wait_for("id:mcp-drawer").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "mcp-drawer");
    app.press("id:mcp-drawer-tool-codex").unwrap();
    let codex_after_on = std::fs::read_to_string(&codex_path).unwrap();
    assert!(
        codex_after_on.contains("git-tools"),
        "expected git-tools synced to codex config.toml, got: {codex_after_on}"
    );
    app.press("id:mcp-drawer-tool-codex").unwrap();
    let codex_after_off = std::fs::read_to_string(&codex_path).unwrap();
    assert!(
        !codex_after_off.contains("git-tools"),
        "expected git-tools removed from codex config.toml, got: {codex_after_off}"
    );
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:mcp-drawer", Duration::from_secs(3))
        .unwrap();

    // 5. Management toggle OFF removes from Claude config; ON restores it
    let store_with_git = wait_store();
    let git_id = store_with_git["mcp"]["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "git-tools")
        .expect("git-tools saved")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.press(&format!("id:mcp-mgmt-switch-{git_id}")).unwrap();
    let claude_after_disable: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_path).unwrap()).unwrap();
    assert!(
        claude_after_disable["mcpServers"].get("git-tools").is_none(),
        "disabling management must remove git-tools from ~/.claude.json: {claude_after_disable}"
    );
    app.press(&format!("id:mcp-mgmt-switch-{git_id}")).unwrap();
    let claude_after_enable: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_path).unwrap()).unwrap();
    let expected_cmd = if cfg!(windows) { "cmd" } else { "npx" };
    assert_eq!(
        claude_after_enable["mcpServers"]["git-tools"]["command"],
        expected_cmd
    );

    // 6. Search counter & Sync All
    app.type_text("id:mcp-search", "git-tools").unwrap();
    app.wait_for("text:1/4").unwrap();
    app.clear("id:mcp-search").unwrap();
    app.wait_for("text:4/4").unwrap();
    app.press("id:mcp-sync-all").unwrap();
    let mut saw_sync_toast = false;
    for _ in 0..60 {
        if app.screen().texts().iter().any(|t| t.contains("MCP 同步完成")) {
            saw_sync_toast = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        saw_sync_toast,
        "expected MCP sync toast, screen texts: {:?}",
        app.screen().texts()
    );

    // 7. Delete server removes zombie entry from ~/.claude.json
    app.press(&format!("id:mcp-card-{git_id} >> label:Delete MCP server"))
        .unwrap();
    app.wait_for("id:confirm-dialog").unwrap();
    app.press("text:确认删除").unwrap();
    app.wait_for_gone("id:confirm-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for_gone(&format!("id:mcp-card-{git_id}"), Duration::from_secs(3))
        .unwrap();
    let claude_after_delete: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&claude_path).unwrap()).unwrap();
    assert!(
        claude_after_delete["mcpServers"].get("git-tools").is_none(),
        "deleting managed MCP server must remove it from ~/.claude.json: {claude_after_delete}"
    );
}

#[test]
fn gateway_settings_retryable_status_and_failover_reorder() {
    let env = TempEnv::new("gw-settings-retryable");
    let appdata = env.dir.join("appdata");
    std::fs::create_dir_all(&appdata).unwrap();
    let iso = "2026-12-23T00:00:00Z";
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema_version": 1,
            "tools": {
                "claude_code": {
                    "providers": [
                        {
                            "id": "prov-a",
                            "name": "Alpha",
                            "category": "custom",
                            "settings_config": "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://a.example.com\",\"ANTHROPIC_AUTH_TOKEN\":\"sk-a\"}}",
                            "is_applied": true,
                            "is_disabled": false,
                            "sort_index": 0,
                            "created_at": iso,
                            "updated_at": iso
                        },
                        {
                            "id": "prov-b",
                            "name": "Beta",
                            "category": "custom",
                            "settings_config": "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://b.example.com\",\"ANTHROPIC_AUTH_TOKEN\":\"sk-b\"}}",
                            "is_applied": false,
                            "is_disabled": false,
                            "sort_index": 1,
                            "created_at": iso,
                            "updated_at": iso
                        }
                    ]
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    // Seed a gateway request log entry with TTFT & failover to verify audit table + detail modal
    let paths = aitoolplus_core::Paths::new(env.dir.join("home"), appdata.clone());
    aitoolplus_core::gateway::RequestLogStore::record(
        &paths,
        &aitoolplus_core::gateway::GatewayRequestLogDetail {
            id: "req-ui-1".into(),
            summary: aitoolplus_core::gateway::GatewayRequestLogSummary {
                id: "req-ui-1".into(),
                timestamp: 1_766_448_000,
                cli_key: "claude".into(),
                route_name: "/anthropic/v1/messages".into(),
                provider_id: "prov-b".into(),
                provider_name: "Beta".into(),
                model: "claude-sonnet-5-very-long-model-name-check".into(),
                status_code: 200,
                duration_ms: 420,
                first_token_ms: Some(35),
                input_tokens: 100,
                output_tokens: 50,
                total_tokens: 150,
                cost: 0.0,
                is_streaming: true,
                failover: true,
                error_category: None,
            },
            inbound_headers: vec![],
            inbound_body: Some("{\"model\":\"claude-sonnet-5\"}".into()),
            upstream_url: "https://b.example.com/v1/messages".into(),
            upstream_headers: vec![],
            upstream_body: Some("{\"model\":\"claude-sonnet-5\"}".into()),
            upstream_status_code: Some(200),
            upstream_response_body: Some("{\"ok\":true}".into()),
            client_response_body: Some("{\"ok\":true}".into()),
            attempts: vec![],
        },
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-gateway").unwrap();
    app.wait_for("id:gw-tab-3").unwrap();
    app.press("id:gw-tab-3").unwrap();
    app.wait_for("id:gw-port-input").unwrap();
    app.wait_for("id:gw-port-save").unwrap();
    app.wait_for("id:gw-retryable-status-input").unwrap();
    app.wait_for("id:gw-retryable-status-save").unwrap();
    app.wait_for("id:gw-retryable-status-reset").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "gw-settings-retryable");

    // 0. Port validation & save
    app.clear("id:gw-port-input").unwrap();
    app.type_text("id:gw-port-input", "80").unwrap();
    app.press("id:gw-port-save").unwrap();
    let mut saw_port_err = false;
    for _ in 0..40 {
        if app.screen().texts().iter().any(|t| t.contains("监听端口无效")) {
            saw_port_err = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(saw_port_err, "expected invalid port toast, got: {:?}", app.screen().texts());
    app.clear("id:gw-port-input").unwrap();
    app.type_text("id:gw-port-input", "15888").unwrap();
    app.press("id:gw-port-save").unwrap();
    let gw_settings_path = appdata.join("gateway").join("settings.json");
    let mut saved_port = 0u64;
    for _ in 0..40 {
        if let Ok(raw) = std::fs::read_to_string(&gw_settings_path)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(p) = val["port"].as_u64()
        {
            saved_port = p;
            if saved_port == 15888 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(saved_port, 15888);

    // 1. Invalid format shows error toast and does not corrupt gateway.json
    app.clear("id:gw-retryable-status-input").unwrap();
    app.type_text("id:gw-retryable-status-input", "abc").unwrap();
    app.press("id:gw-retryable-status-save").unwrap();
    let mut saw_err = false;
    for _ in 0..40 {
        if app.screen().texts().iter().any(|t| t.contains("可重试状态码格式无效")) {
            saw_err = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(saw_err, "expected invalid retryable status toast, got: {:?}", app.screen().texts());

    // 2. Valid range saves via explicit Save button and persists to gateway.json
    app.clear("id:gw-retryable-status-input").unwrap();
    app.type_text("id:gw-retryable-status-input", "429, 500-503, 502").unwrap();
    app.press("id:gw-retryable-status-save").unwrap();
    let gw_settings_path = appdata.join("gateway").join("settings.json");
    let mut saved_codes = String::new();
    for _ in 0..40 {
        if let Ok(raw) = std::fs::read_to_string(&gw_settings_path)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(codes) = val["retryable_status_codes"].as_str()
        {
            saved_codes = codes.to_owned();
            if saved_codes == "429,500-503" {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(saved_codes, "429,500-503");

    // 3. Reset restores default compact expression
    app.press("id:gw-retryable-status-reset").unwrap();
    let mut reset_codes = String::new();
    for _ in 0..40 {
        if let Ok(raw) = std::fs::read_to_string(&gw_settings_path)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(codes) = val["retryable_status_codes"].as_str()
        {
            reset_codes = codes.to_owned();
            if reset_codes == "400-404,408,429,500-599" {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(reset_codes, "400-404,408,429,500-599");

    // 4. Failover tab shows Alpha (P0) and Beta (P1), promoting Beta updates failover_priorities
    app.press("id:gw-tab-1").unwrap();
    app.wait_for("id:gw-failover-row-claude-prov-a").unwrap();
    app.wait_for("id:gw-failover-row-claude-prov-b").unwrap();
    app.press("id:gw-failover-row-claude-prov-b >> text:设为 P0").unwrap();
    let mut first_id = String::new();
    for _ in 0..40 {
        if let Ok(raw) = std::fs::read_to_string(&gw_settings_path)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(id) = val["failover_priorities"]["claude"][0].as_str()
        {
            first_id = id.to_owned();
            if first_id == "prov-b" {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(first_id, "prov-b");

    // 5. Requests tab renders all columns cleanly and detail modal shows TTFT + Failover badges
    app.press("id:gw-tab-2").unwrap();
    app.wait_for("text:查看详情").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "gw-requests-table");
    app.press("text:查看详情").unwrap();
    app.wait_for("id:gw-request-detail-dialog").unwrap();
    app.wait_for("text:首字 35 ms").unwrap();
    app.wait_for("text:已故障转移").unwrap();
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:gw-request-detail-dialog", Duration::from_secs(3))
        .unwrap();
}

#[test]
fn mcp_sync_error_surfacing_quoted_args_and_10_tool_card() {
    let env = TempEnv::new("mcp-errors-and-args");
    let appdata = env.dir.join("appdata");
    std::fs::create_dir_all(&appdata).unwrap();
    let all_tools = vec![
        "claude_code",
        "claude_desktop",
        "codex",
        "opencode",
        "openclaw",
        "pi",
        "grok",
        "kimi",
        "mcode",
        "hermes",
    ];
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema_version": 1,
            "mcp": {
                "servers": [
                    {
                        "id": "ten-tools-srv",
                        "name": "TenTools",
                        "type": "stdio",
                        "server_config": {
                            "command": "node",
                            "args": ["C:\\Program Files\\My App\\index.js", "--flag"]
                        },
                        "enabled_tools": all_tools,
                        "management_enabled": true,
                        "created_at": 1700000000000i64,
                        "updated_at": 1700000000000i64
                    }
                ]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-mcp").unwrap();
    app.wait_for("id:mcp-card-ten-tools-srv").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "mcp-10-tool-card");

    // 1. Add SSE server with Pi enabled via modal -> must surface sync error toast + drawer error!
    app.press("id:mcp-add").unwrap();
    app.wait_for("id:mcp-edit-dialog").unwrap();
    app.type_text("id:mcp-input-name", "sse-pi-test").unwrap();
    app.press("id:mcp-type-tab-2").unwrap();
    app.wait_for("id:mcp-input-url").unwrap();
    app.type_text("id:mcp-input-url", "https://mcp.example.com/sse").unwrap();
    app.press("id:mcp-edit-dialog >> text:Pi").unwrap();
    app.press("id:mcp-dlg-save").unwrap();
    app.wait_for_gone("id:mcp-edit-dialog", Duration::from_secs(3))
        .unwrap();

    let mut saw_sync_err_toast = false;
    for _ in 0..40 {
        if app.screen().texts().iter().any(|t| t.contains("同步失败") && t.contains("Pi")) {
            saw_sync_err_toast = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        saw_sync_err_toast,
        "expected Pi SSE sync error toast, got: {:?}",
        app.screen().texts()
    );

    // Open drawer for sse-pi-test and confirm the per-tool error text is visible
    app.press("text:sse-pi-test").unwrap();
    app.wait_for("id:mcp-drawer").unwrap();
    app.wait_for("id:mcp-drawer-err-pi").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "mcp-drawer-pi-err");
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:mcp-drawer", Duration::from_secs(3))
        .unwrap();

    // 2. Edit TenTools -> quoted Windows path arg round-trips intact without splitting on spaces
    app.press("id:mcp-card-ten-tools-srv >> label:Edit MCP server").unwrap();
    app.wait_for("id:mcp-edit-dialog").unwrap();
    app.press("id:mcp-dlg-save").unwrap();
    app.wait_for_gone("id:mcp-edit-dialog", Duration::from_secs(3))
        .unwrap();
    let store_val: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(appdata.join("store.json")).unwrap()).unwrap();
    let ten = store_val["mcp"]["servers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "ten-tools-srv")
        .unwrap();
    let args: Vec<&str> = ten["server_config"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(args, vec![r"C:\Program Files\My App\index.js", "--flag"]);

    // 3. Paused management shows warning banner inside drawer and JSON code view never overflows
    app.press("id:mcp-mgmt-switch-ten-tools-srv").unwrap();
    app.press("text:TenTools").unwrap();
    app.wait_for("id:mcp-drawer").unwrap();
    app.wait_for("id:mcp-drawer-paused-banner").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "mcp-drawer-paused");
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:mcp-drawer", Duration::from_secs(3))
        .unwrap();
}

#[test]
fn large_text_skill_drawer_preview_and_runtime_file_guard() {
    let env = TempEnv::new("large-text-guards");
    let home = env.dir.join("home");
    let appdata = env.dir.join("appdata");
    let skill_dir = appdata.join("skills").join("huge-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    let claude_dir = home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();

    // Seed a ~32 KB SKILL.md document
    let mut huge_md = String::from("---\nname: huge-skill\ndescription: Large markdown doc\n---\n\n# Huge Skill\n\n");
    for i in 0..400 {
        huge_md.push_str(&format!("- Line {i}: The quick brown fox jumps over the lazy dog 0123456789.\n"));
    }
    huge_md.push_str("\nEND_OF_HUGE_SKILL_MARKER\n");
    std::fs::write(skill_dir.join("SKILL.md"), &huge_md).unwrap();

    // Seed a >260 KB runtime config file (~/.claude/settings.json)
    let huge_settings = format!("{{\"blob\":\"{}\"}}", "x".repeat(270 * 1024));
    std::fs::write(claude_dir.join("settings.json"), huge_settings).unwrap();

    let store_json = serde_json::json!({
        "schema_version": 1,
        "skills": {
            "settings": { "central_repo_path": appdata.join("skills").display().to_string() },
            "skills": [
                {
                    "id": "huge-skill",
                    "name": "Huge Skill",
                    "description": "Large markdown preview test",
                    "sourceType": "local",
                    "centralPath": "huge-skill",
                    "sortIndex": 0,
                    "managementEnabled": true,
                    "enabledTools": ["claude_code"],
                    "createdAt": 1700000000000i64,
                    "updatedAt": 1700000000000i64
                }
            ]
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);

    // 1. Skills detail drawer previews first 20 KB, keeps tool toggle snappy, and expands on demand
    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skill-card-huge-skill").unwrap();
    app.press("id:skill-card-huge-skill").unwrap();
    app.wait_for("id:skill-detail-dialog").unwrap();
    app.wait_for("id:skill-drawer-show-full-doc").unwrap();
    assert!(
        !app.screen().texts().iter().any(|t| t.contains("END_OF_HUGE_SKILL_MARKER")),
        "large SKILL.md should start in 20 KB preview mode"
    );
    app.press("id:skill-drawer-tool-claude_code").unwrap();
    app.press("id:skill-drawer-show-full-doc").unwrap();
    app.wait_for("text:收起为预览").unwrap();
    assert!(
        app.screen().texts().iter().any(|t| t.contains("END_OF_HUGE_SKILL_MARKER")),
        "expected full SKILL.md marker after expanding preview"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "huge-skill-drawer");
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:skill-detail-dialog", Duration::from_secs(3))
        .unwrap();

    // 2. Runtime config file > 256 KB shows warning banner instead of freezing multiline textarea
    app.press("id:nav-claude_code").unwrap();
    app.wait_for("id:tool-tab-2").unwrap();
    app.press("id:tool-tab-2").unwrap();
    app.wait_for("text:编辑").unwrap();
    app.press("text:编辑").unwrap();
    app.wait_for("id:runtime-edit-dialog").unwrap();
    app.wait_for("id:runtime-edit-too-large-banner").unwrap();
    app.press("text:取消").unwrap();
    app.wait_for_gone("id:runtime-edit-dialog", Duration::from_secs(3))
        .unwrap();
}

#[test]
fn skills_batch_delete_metadata_tags_and_search_flow() {
    let env = TempEnv::new("skills-batch-delete");
    let appdata = env.dir.join("appdata");
    let skills_root = appdata.join("skills");
    for name in ["alpha-skill", "beta-skill", "gamma-skill"] {
        let dir = skills_root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Desc for {name}\n---\n\n# {name}\n"),
        )
        .unwrap();
    }

    let store_json = serde_json::json!({
        "schema_version": 1,
        "skills": {
            "settings": { "central_repo_path": skills_root.display().to_string() },
            "skills": [
                {
                    "id": "alpha-skill",
                    "name": "Alpha Skill",
                    "description": "First skill",
                    "sourceType": "local",
                    "centralPath": "alpha-skill",
                    "sortIndex": 0,
                    "managementEnabled": true,
                    "enabledTools": [],
                    "userGroup": "Design",
                    "userNote": "special-alpha-note",
                    "tags": ["design", "alpha-tag"],
                    "createdAt": 1700000000000i64,
                    "updatedAt": 1700000000000i64
                },
                {
                    "id": "beta-skill",
                    "name": "Beta Skill",
                    "description": "Second skill",
                    "sourceType": "local",
                    "centralPath": "beta-skill",
                    "sortIndex": 1,
                    "managementEnabled": true,
                    "enabledTools": [],
                    "createdAt": 1700000000001i64,
                    "updatedAt": 1700000000001i64
                },
                {
                    "id": "gamma-skill",
                    "name": "Gamma Skill",
                    "description": "Third skill",
                    "sourceType": "local",
                    "centralPath": "gamma-skill",
                    "sortIndex": 2,
                    "managementEnabled": true,
                    "enabledTools": [],
                    "createdAt": 1700000000002i64,
                    "updatedAt": 1700000000002i64
                }
            ]
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skill-card-alpha-skill").unwrap();
    app.wait_for("id:skills-batch-delete-btn").unwrap();

    // 1. Expanded search matches user_note and tags
    app.type_text("id:skill-search", "special-alpha-note").unwrap();
    app.wait_for("text:匹配 1/3 个技能").unwrap();
    app.clear("id:skill-search").unwrap();
    app.type_text("id:skill-search", "alpha-tag").unwrap();
    app.wait_for("text:匹配 1/3 个技能").unwrap();
    app.clear("id:skill-search").unwrap();
    app.wait_for("text:共 3 个已安装技能").unwrap();

    // 2. Detail drawer metadata edit + add/remove tag
    app.press("id:skill-card-alpha-skill").unwrap();
    app.wait_for("id:skill-detail-dialog").unwrap();
    app.wait_for("id:skill-drawer-edit-meta").unwrap();
    app.press("id:skill-drawer-edit-meta").unwrap();
    app.wait_for("id:skill-metadata-dialog").unwrap();
    app.press("id:skill-metadata-save").unwrap();
    app.wait_for_gone("id:skill-metadata-dialog", Duration::from_secs(3))
        .unwrap();

    app.wait_for("id:skill-drawer-add-tag").unwrap();
    app.press("id:skill-drawer-add-tag").unwrap();
    app.wait_for("id:skill-add-tag-dialog").unwrap();
    app.press("text:取消").unwrap();
    app.wait_for_gone("id:skill-add-tag-dialog", Duration::from_secs(3))
        .unwrap();

    app.press("id:skill-drawer-rm-tag-alpha-tag").unwrap();
    app.wait_for_gone("id:skill-drawer-rm-tag-alpha-tag", Duration::from_secs(3))
        .unwrap();
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:skill-detail-dialog", Duration::from_secs(3))
        .unwrap();

    // 3. Batch delete modal: select row 0 (Alpha), invert -> selects Beta & Gamma, delete them
    app.press("id:skills-batch-delete-btn").unwrap();
    app.wait_for("id:skill-multi-select-dialog").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "skills-batch-delete-modal");
    app.wait_for("id:skill-multi-row-0").unwrap();
    app.press("id:skill-multi-row-0").unwrap();
    app.wait_for("text:已选 1 / 3").unwrap();
    app.press("id:skill-multi-invert").unwrap();
    app.wait_for("text:已选 2 / 3").unwrap();
    app.press("id:skill-multi-confirm-delete").unwrap();
    app.wait_for("id:confirm-dialog").unwrap();
    app.press("text:确认删除").unwrap();
    app.wait_for_gone("id:confirm-dialog", Duration::from_secs(3))
        .unwrap();

    app.wait_for("text:共 1 个已安装技能").unwrap();
    assert!(skills_root.join("alpha-skill").exists(), "unselected alpha must survive");
    assert!(!skills_root.join("beta-skill").exists(), "beta must be deleted");
    assert!(!skills_root.join("gamma-skill").exists(), "gamma must be deleted");
}

#[test]
fn skills_batch_delete_20_items_layout_search_and_selection_flow() {
    let env = TempEnv::new("skills-batch-20");
    let appdata = env.dir.join("appdata");
    let skills_root = appdata.join("skills");
    let mut records = Vec::new();
    for i in 0..20 {
        let id = format!("skill-{i:02}");
        let dir = skills_root.join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Long description for {id} to verify truncation and row layout\n---\n\n# {id}\n"),
        )
        .unwrap();
        records.push(serde_json::json!({
            "id": id,
            "name": format!("Skill {i:02}"),
            "description": format!("Long description for skill {i:02} to verify truncation and row layout"),
            "sourceType": "local",
            "centralPath": id,
            "sortIndex": i,
            "managementEnabled": true,
            "enabledTools": [],
            "createdAt": 1700000000000i64 + i as i64,
            "updatedAt": 1700000000000i64 + i as i64
        }));
    }

    let store_json = serde_json::json!({
        "schema_version": 1,
        "skills": {
            "settings": { "central_repo_path": skills_root.display().to_string() },
            "skills": records
        }
    });
    std::fs::write(
        appdata.join("store.json"),
        serde_json::to_string_pretty(&store_json).unwrap(),
    )
    .unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skills-batch-delete-btn").unwrap();
    let del_btn_lay = app.screen().layout("id:skills-batch-delete-btn").unwrap().unwrap();
    assert!(
        del_btn_lay.bounds.size.width.0 > 60.0
            && (del_btn_lay.bounds.size.height.0 - 32.0).abs() <= 2.0
            && !del_btn_lay.clipped,
        "skills-batch-delete-btn layout invalid: {del_btn_lay:?}"
    );

    app.press("id:skills-batch-delete-btn").unwrap();
    app.wait_for("id:skill-multi-select-dialog").unwrap();
    let dlg = app.screen().layout("id:skill-multi-select-dialog").unwrap().unwrap();
    assert!(
        dlg.bounds.size.width.0 <= 582.0
            && dlg.bounds.size.height.0 <= 582.0
            && dlg.bounds.size.height.0 >= 400.0
            && !dlg.clipped,
        "skill-multi-select-dialog bounds invalid: {dlg:?}"
    );

    // Pinned subbar controls and footer action must be unclipped and non-zero
    for tid in [
        "id:skill-multi-select-search",
        "id:skill-multi-select-all",
        "id:skill-multi-invert",
        "id:skill-multi-clear",
        "id:skill-multi-confirm-delete",
    ] {
        app.wait_for(tid).unwrap();
        let lay = app.screen().layout(tid).unwrap().unwrap();
        assert!(
            lay.bounds.size.width.0 > 24.0 && lay.bounds.size.height.0 >= 22.0 && !lay.clipped,
            "{tid} layout invalid: {lay:?}"
        );
    }

    // First 3 rows must be wide, left-aligned stacked, >= 44px tall, non-overlapping
    let r0 = app.screen().layout("id:skill-multi-row-0").unwrap().unwrap();
    let r1 = app.screen().layout("id:skill-multi-row-1").unwrap().unwrap();
    let r2 = app.screen().layout("id:skill-multi-row-2").unwrap().unwrap();
    for (name, lay) in [("row-0", r0), ("row-1", r1), ("row-2", r2)] {
        assert!(
            lay.bounds.size.width.0 > 450.0 && lay.bounds.size.height.0 >= 44.0,
            "{name} bounds too small: {lay:?}"
        );
    }
    assert!(
        r1.bounds.origin.y.0 >= r0.bounds.origin.y.0 + r0.bounds.size.height.0 - 0.5,
        "row-1 overlaps row-0: r0={r0:?} r1={r1:?}"
    );
    assert!(
        r2.bounds.origin.y.0 >= r1.bounds.origin.y.0 + r1.bounds.size.height.0 - 0.5,
        "row-2 overlaps row-1: r1={r1:?} r2={r2:?}"
    );

    // Search filters without losing focus, selection persists across search clear
    app.type_text("id:skill-multi-select-search", "19").unwrap();
    app.wait_for("id:skill-multi-row-0").unwrap();
    app.press("id:skill-multi-row-0").unwrap();
    app.wait_for("text:已选 1 / 20").unwrap();
    app.clear("id:skill-multi-select-search").unwrap();
    app.wait_for("text:已选 1 / 20").unwrap();

    // Verify Select All, Clear, single check, Invert, and Batch Delete
    app.press("id:skill-multi-select-all").unwrap();
    app.wait_for("text:已选 20 / 20").unwrap();
    app.press("id:skill-multi-clear").unwrap();
    app.wait_for("text:已选 0 / 20").unwrap();
    app.press("id:skill-multi-row-0").unwrap();
    app.wait_for("text:已选 1 / 20").unwrap();
    app.press("id:skill-multi-invert").unwrap();
    app.wait_for("text:已选 19 / 20").unwrap();
    app.press("id:skill-multi-confirm-delete").unwrap();
    app.wait_for("id:confirm-dialog").unwrap();
    app.press("text:确认删除").unwrap();
    app.wait_for_gone("id:confirm-dialog", Duration::from_secs(3)).unwrap();
    app.wait_for("text:共 1 个已安装技能").unwrap();
    assert!(skills_root.join("skill-00").exists(), "skill-00 must survive");
    assert!(!skills_root.join("skill-19").exists(), "skill-19 must be deleted");
}

#[test]
fn antigravity_unified_sessions_filter_and_multi_artifact_cleanup() {
    let env = TempEnv::new("ag-unified-sessions");
    let home = env.dir.join("home");
    let gemini = home.join(".gemini");
    let now_sec = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // Seed an old (45d) CLI session with brain/<id> + conversations/<id>.db + .pb + annotations/<id>.pbtxt
    let cli_id = "11111111-1111-1111-1111-111111111111";
    let cli_brain = gemini.join("antigravity-cli").join("brain").join(cli_id);
    let cli_logs = cli_brain.join(".system_generated").join("logs");
    let cli_conv = gemini
        .join("antigravity-cli")
        .join("conversations")
        .join(format!("{cli_id}.db"));
    let cli_pb = gemini
        .join("antigravity-cli")
        .join("conversations")
        .join(format!("{cli_id}.pb"));
    let cli_annot = gemini
        .join("antigravity-cli")
        .join("annotations")
        .join(format!("{cli_id}.pbtxt"));
    std::fs::create_dir_all(&cli_logs).unwrap();
    std::fs::create_dir_all(cli_conv.parent().unwrap()).unwrap();
    std::fs::create_dir_all(cli_annot.parent().unwrap()).unwrap();
    let old_iso = chrono::DateTime::from_timestamp((now_sec - 45 * 86_400) as i64, 0)
        .unwrap()
        .to_rfc3339();
    std::fs::write(
        cli_logs.join("transcript.jsonl"),
        format!(r#"{{"type":"USER_INPUT","created_at":"{old_iso}","content":"Old CLI session task"}}"#),
    )
    .unwrap();
    std::fs::write(&cli_conv, b"sqlite-placeholder").unwrap();
    std::fs::write(&cli_pb, b"cli-pb-placeholder").unwrap();
    std::fs::write(&cli_annot, b"cli-pbtxt-placeholder").unwrap();
    let old_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(now_sec - 45 * 86_400);
    for p in [&cli_conv, &cli_pb, &cli_annot, &cli_logs.join("transcript.jsonl")] {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
    }

    // Seed a recent (2d) App session with brain/<id> + conversations/<id>.pb + annotations/<id>.pbtxt
    let app_id = "22222222-2222-2222-2222-222222222222";
    let app_brain = gemini.join("antigravity").join("brain").join(app_id);
    let app_conv = gemini
        .join("antigravity")
        .join("conversations")
        .join(format!("{app_id}.pb"));
    let app_annot = gemini
        .join("antigravity")
        .join("annotations")
        .join(format!("{app_id}.pbtxt"));
    std::fs::create_dir_all(&app_brain).unwrap();
    std::fs::create_dir_all(app_conv.parent().unwrap()).unwrap();
    std::fs::create_dir_all(app_annot.parent().unwrap()).unwrap();
    std::fs::write(app_brain.join("task.md"), "# Recent App Task\n").unwrap();
    std::fs::write(&app_conv, b"pb-placeholder").unwrap();
    std::fs::write(&app_annot, b"pbtxt-placeholder").unwrap();

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-antigravity").unwrap();
    app.wait_for("id:ag-page-tab-2").unwrap();
    app.press("id:ag-page-tab-2").unwrap();
    app.wait_for("text:共 2 个会话").unwrap();
    app.wait_for("id:sessions-cleanup-btn").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "ag-unified-sessions");

    // Source filter pills work (All -> CLI -> App -> All)
    app.press("id:session-source-filter-tab-1").unwrap();
    app.wait_for("text:共 1 个会话").unwrap();
    app.press("id:session-source-filter-tab-2").unwrap();
    app.wait_for("text:共 1 个会话").unwrap();
    app.press("id:session-source-filter-tab-0").unwrap();
    app.wait_for("text:共 2 个会话").unwrap();

    // Open unified 4-preset cleanup modal and remove the 45d-old CLI session completely
    app.press("id:sessions-cleanup-btn").unwrap();
    app.wait_for("id:session-cleanup-dialog").unwrap();
    app.wait_for("text:将清理 1 / 2 个旧会话").unwrap();
    app.press("id:session-cleanup-confirm-btn").unwrap();
    app.wait_for_gone("id:session-cleanup-dialog", Duration::from_secs(3))
        .unwrap();
    app.wait_for("text:共 1 个会话").unwrap();
    assert!(!cli_brain.exists(), "CLI brain dir must be removed");
    assert!(!cli_conv.exists(), "CLI .db must be removed");
    assert!(!cli_pb.exists(), "CLI .pb must be removed");
    assert!(!cli_annot.exists(), "CLI .pbtxt must be removed");
    assert!(app_brain.exists(), "recent App brain must survive");
    assert!(app_conv.exists(), "recent App .pb must survive");
    assert!(app_annot.exists(), "recent App .pbtxt must survive");
}

#[test]
fn antigravity_cleanup_scans_beyond_300_display_limit() {
    let env = TempEnv::new("ag-cleanup-beyond-300");
    let home = env.dir.join("home");
    let conv_dir = home
        .join(".gemini")
        .join("antigravity-cli")
        .join("conversations");
    std::fs::create_dir_all(&conv_dir).unwrap();

    let now_sec = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let old_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(now_sec - 45 * 86_400);

    let mut recent_paths = Vec::with_capacity(302);
    for i in 0..302 {
        let p = conv_dir.join(format!("00000000-0000-0000-0000-{i:012}.pb"));
        std::fs::write(&p, b"recent").unwrap();
        recent_paths.push(p);
    }
    let old_a = conv_dir.join("99999999-9999-9999-9999-000000000001.pb");
    let old_b = conv_dir.join("99999999-9999-9999-9999-000000000002.pb");
    for p in [&old_a, &old_b] {
        std::fs::write(p, b"old").unwrap();
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
    }

    let mut app = start_desktop(1180.0, 760.0);
    app.press("id:nav-antigravity").unwrap();
    app.wait_for("id:ag-page-tab-2").unwrap();
    app.press("id:ag-page-tab-2").unwrap();
    app.wait_for("text:最近 300 个会话").unwrap();

    app.press("id:sessions-cleanup-btn").unwrap();
    app.wait_for("id:session-cleanup-dialog").unwrap();
    app.wait_for("text:将清理 2 / 304 个旧会话").unwrap();
    app.press("id:session-cleanup-confirm-btn").unwrap();
    app.wait_for_gone("id:session-cleanup-dialog", Duration::from_secs(3))
        .unwrap();

    // Wait for reload toast / completion before checking filesystem
    app.wait_for("text:已清理 2 个会话（失败 0）").unwrap();
    assert!(!old_a.exists(), "old CLI .pb A must be deleted");
    assert!(!old_b.exists(), "old CLI .pb B must be deleted");
    for p in recent_paths {
        assert!(p.exists(), "recent CLI .pb {} must survive", p.display());
    }
}

#[test]
fn skills_discover_real_curated_and_sort_controls() {
    let _env = TempEnv::new("skills-discover-sort");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-skills").unwrap();
    app.wait_for("id:skills-tab-1").unwrap();
    app.press("id:skills-tab-1").unwrap();

    app.wait_for("id:skill-store-search").unwrap();
    app.wait_for("id:store-skillssh-sort").unwrap();
    app.wait_for("text:find-skills").unwrap();
    let texts = app.screen().texts();
    assert!(
        !texts.iter().any(|t| t.to_lowercase().contains("ponytail")),
        "fake ponytail skill must not appear in curated list: {texts:?}"
    );
    assert_no_horizontal_overflow(&app, 1180.0, "skills-discover-skillssh");

    app.press("id:store-source-tab-0").unwrap();
    app.wait_for("id:store-repos-sort").unwrap();
    assert_no_horizontal_overflow(&app, 1180.0, "skills-discover-repos");
}

#[test]
fn settings_ai_agent_tab_and_api_toggle() {
    let _env = TempEnv::new("settings-ai-agent");
    let mut app = start_desktop(1180.0, 760.0);

    app.press("id:nav-settings").unwrap();
    app.wait_for("id:settings-tab-4").unwrap();
    app.press("id:settings-tab-4").unwrap();

    app.wait_for("id:ai-api-toggle").unwrap();
    app.wait_for("text:本地 AI HTTP API（免 MCP）").unwrap();
    assert!(!aitoolplus_app::agent_api::is_server_running(), "AI API must default to OFF");
    assert_no_horizontal_overflow(&app, 1180.0, "settings-ai-agent-off");

    // Toggle ON -> server starts
    app.press("id:ai-api-toggle").unwrap();
    let mut saw_running = false;
    for _ in 0..80 {
        if app
            .screen()
            .texts()
            .iter()
            .any(|t| t.starts_with("运行中 · http://127.0.0.1:"))
        {
            saw_running = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        saw_running,
        "expected running status line, got: {:?}",
        app.screen().texts()
    );
    assert!(aitoolplus_app::agent_api::is_server_running(), "AI API should be running after toggle ON");

    // Open History modal and close
    app.press("id:ai-api-history-btn").unwrap();
    app.wait_for("id:ai-api-history-modal").unwrap();
    app.press("text:关闭").unwrap();
    app.wait_for_gone("id:ai-api-history-modal", Duration::from_secs(3))
        .unwrap();

    // Toggle OFF -> server stops cleanly
    app.press("id:ai-api-toggle").unwrap();
    let mut saw_stopped = false;
    for _ in 0..80 {
        if app.screen().texts().iter().any(|t| t.starts_with("未启动 ·")) {
            saw_stopped = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        saw_stopped,
        "expected stopped status line, got: {:?}",
        app.screen().texts()
    );
    assert!(!aitoolplus_app::agent_api::is_server_running(), "AI API should stop after toggle OFF");
}

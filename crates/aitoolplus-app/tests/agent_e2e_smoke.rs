//! End-to-end isolated smoke tests across all 11 agents.
//!
//! Uses isolated temporary directories only (never touches user configs).
//! Invokes real installed `codex` and `pi` CLI binaries when available on PATH.

use std::path::Path;
use std::process::Command;

use aitoolplus_app::store::{PiModelDraft, ProviderDialogDraft};
use aitoolplus_core::ToolId;
use aitoolplus_core::adapters::{self, ApplyCtx};
use aitoolplus_core::claude_desktop::{self, ClaudeDesktopPaths};
use aitoolplus_core::config::MergeStrategy;
use aitoolplus_core::dsh::{self, DshRuntimePaths};
use aitoolplus_core::gateway::{self, GatewayCliKey, GatewayProxyMode};
use aitoolplus_core::hermes::{self, HermesRuntimePaths};
use aitoolplus_core::import_current;
use aitoolplus_core::paths::Paths;
use aitoolplus_core::pi_runtime;
use aitoolplus_core::presets;
use aitoolplus_core::providers::{self, ProviderRecord};
use serde_json::{Value, json};

fn make_temp_paths(label: &str) -> (std::path::PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!(
        "aitoolplus-e2e-{label}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let paths = Paths::new(root.join("home"), root.join("data"));
    std::fs::create_dir_all(&paths.home).unwrap();
    std::fs::create_dir_all(&paths.app_data).unwrap();
    (root, paths)
}

fn find_exe(name: &str) -> Option<String> {
    if Command::new(name)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(name.to_string());
    }
    #[cfg(target_os = "windows")]
    {
        let cmd_name = format!("{name}.cmd");
        if Command::new("cmd")
            .args(["/C", &cmd_name, "--version"])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(cmd_name);
        }
    }
    None
}

fn assert_codex_cli_accepts(stage: &str, codex_home: &Path) {
    let Some(bin) = find_exe("codex") else {
        eprintln!("[skip:{stage}] codex binary not found on PATH");
        return;
    };
    let out = if bin.ends_with(".cmd") {
        Command::new("cmd")
            .args(["/C", &bin, "features", "list"])
            .env("CODEX_HOME", codex_home)
            .output()
            .expect("spawn codex.cmd")
    } else {
        Command::new(&bin)
            .args(["features", "list"])
            .env("CODEX_HOME", codex_home)
            .output()
            .expect("spawn codex")
    };
    let cfg_dump = std::fs::read_to_string(codex_home.join("config.toml")).unwrap_or_default();
    assert!(
        out.status.success(),
        "real codex CLI rejected config at stage [{stage}]:\nstdout={}\nstderr={}\nconfig.toml:\n{cfg_dump}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    eprintln!("[ok:{stage}] codex features list exited 0");
}

fn apply_via_adapter(paths: &Paths, tool: ToolId, rec: &ProviderRecord) {
    let adapter = adapters::adapter_for(tool);
    let ctx = ApplyCtx {
        paths,
        common_config: "",
        provider: rec,
        strategy: MergeStrategy::default(),
        provider_optional: false,
    };
    adapter.apply(&ctx).expect("adapter apply");
}

#[test]
fn codex_full_lifecycle_passes_real_codex_cli() {
    let (root, paths) = make_temp_paths("codex");
    let codex_home = paths.tool_root(ToolId::Codex);
    let cfg_path = codex_home.join("config.toml");
    let auth_path = codex_home.join("auth.json");

    // Stage 1: Brand-new provider named `gt-token` via dialog draft
    let mut draft1 = ProviderDialogDraft::for_new(ToolId::Codex);
    draft1.name = "gt-token".into();
    draft1.base_url = "https://gt-token.example/v1".into();
    draft1.api_key = "sk-test-1".into();
    draft1.model = "gpt-5.4".into();
    draft1.codex_wire_api = "responses".into();
    let (s1, m1) = draft1.into_settings_and_meta().unwrap();
    let mut r1 = ProviderRecord::new("gt-token", "custom");
    r1.id = "p-codex-1".into();
    r1.set_settings(&s1);
    r1.set_meta(&m1);
    apply_via_adapter(&paths, ToolId::Codex, &r1);
    assert_codex_cli_accepts("stage1-new-gt-token", &codex_home);

    // Stage 2: Edit existing `[model_providers.custom]` named `gt-token`, update api key
    let mut existing = ProviderRecord::new("gt-token", "custom");
    existing.id = "p-codex-2".into();
    existing.settings_config = json!({
        "auth": { "OPENAI_API_KEY": "sk-old" },
        "config": "model_provider = \"custom\"\nmodel = \"gpt-5.3\"\n\n[model_providers.custom]\nname = \"gt-token\"\nbase_url = \"https://old.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\nexperimental_bearer_token = \"sk-old\"\n"
    })
    .to_string();
    let mut draft2 = ProviderDialogDraft::from_record(ToolId::Codex, &existing);
    draft2.base_url = "https://new.example/v1".into();
    draft2.api_key = "sk-test-2".into();
    let (s2, m2) = draft2.into_settings_and_meta().unwrap();
    let mut r2 = existing.clone();
    r2.set_settings(&s2);
    r2.set_meta(&m2);
    apply_via_adapter(&paths, ToolId::Codex, &r2);
    let disk2 = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(disk2.contains("experimental_bearer_token = \"sk-test-2\""));
    assert_codex_cli_accepts("stage2-edit-update-key", &codex_home);

    // Stage 3: Pre-existing nameless inline table + [projects] + [mcp_servers], Gateway takeover Single & Aggregate
    std::fs::write(
        &cfg_path,
        "model_provider = \"gt-token\"\nmodel_providers = { gt-token = { base_url = \"https://gt.example/v1\", wire_api = \"responses\" } }\n\n[projects.'c:\\work']\ntrust_level = \"trusted\"\n\n[mcp_servers.fs]\ncommand = \"npx\"\n",
    )
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        15721,
        GatewayProxyMode::Single,
        Some(r2.id.clone()),
        Some(r2.name.clone()),
    )
    .unwrap();
    assert_codex_cli_accepts("stage3a-gateway-single", &codex_home);

    // Stage 3b: Populate store.json with r2 so Aggregate mode generates a real non-empty catalog
    let mut store_h = aitoolplus_core::store::StoreHandle::open(&paths).unwrap();
    store_h
        .update(|s| {
            s.tool_mut(ToolId::Codex).providers.push(r2.clone());
        })
        .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        15721,
        GatewayProxyMode::Aggregate,
        Some(r2.id.clone()),
        Some(r2.name.clone()),
    )
    .unwrap();
    let agg_disk = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(agg_disk.contains("supports_websockets = false"));
    assert!(agg_disk.contains("model_catalog_json"));
    assert_codex_cli_accepts("stage3b-gateway-aggregate", &codex_home);

    // Stage 4: Update backup while taken over, then restore direct
    let mut updated_during_gw = r2.clone();
    updated_during_gw.settings_config = json!({
        "auth": { "OPENAI_API_KEY": "sk-gw-updated" },
        "config": "model_provider = \"gt-token\"\nmodel_providers = { gt-token = { base_url = \"https://gw-updated.example/v1\", wire_api = \"responses\" } }\n"
    })
    .to_string();
    gateway::update_live_backup_from_provider(&paths, GatewayCliKey::Codex, &updated_during_gw, "")
        .unwrap();
    gateway::restore_cli_direct(&paths, GatewayCliKey::Codex).unwrap();
    let restored = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(restored.contains("[projects.'c:\\work']"));
    assert!(restored.contains("[mcp_servers.fs]"));
    assert!(restored.contains("name = \"gt-token\""));
    assert!(restored.contains("experimental_bearer_token = \"sk-gw-updated\""));
    assert!(!restored.contains("aitoolplus-gateway"));
    assert_codex_cli_accepts("stage4-gateway-restored", &codex_home);

    // Stage 5: Switch to codex-official with OAuth tokens present in auth.json
    std::fs::write(
        &auth_path,
        json!({
            "OPENAI_API_KEY": "sk-stale-third-party",
            "auth_mode": "apikey",
            "tokens": { "access_token": "oauth-acc", "refresh_token": "oauth-ref" }
        })
        .to_string(),
    )
    .unwrap();
    let official = providers::official_provider_record(ToolId::Codex).unwrap();
    apply_via_adapter(&paths, ToolId::Codex, &official);
    let off_toml = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(!off_toml.contains("[model_providers.openai]"));
    let off_auth: Value = serde_json::from_str(&std::fs::read_to_string(&auth_path).unwrap()).unwrap();
    assert_eq!(off_auth["auth_mode"], "chatgpt");
    assert!(off_auth.get("OPENAI_API_KEY").is_none());
    assert_codex_cli_accepts("stage5-official-direct", &codex_home);

    // Stage 6: Reserved provider name `openai` -> `openai-custom`
    let mut draft_res = ProviderDialogDraft::for_new(ToolId::Codex);
    draft_res.name = "openai".into();
    draft_res.base_url = "https://res.example/v1".into();
    draft_res.api_key = "sk-res".into();
    let (s_res, m_res) = draft_res.into_settings_and_meta().unwrap();
    let mut r_res = ProviderRecord::new("openai", "custom");
    r_res.set_settings(&s_res);
    r_res.set_meta(&m_res);
    apply_via_adapter(&paths, ToolId::Codex, &r_res);
    let res_toml = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(res_toml.contains("[model_providers.openai-custom]"));
    assert!(!res_toml.contains("[model_providers.openai]"));
    assert_codex_cli_accepts("stage6-reserved-name-escaped", &codex_home);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn pi_full_lifecycle_passes_real_pi_cli() {
    let (root, paths) = make_temp_paths("pi");
    let pi_root = paths.tool_root(ToolId::Pi);
    std::fs::create_dir_all(&pi_root).unwrap();

    // Create Pi provider via dialog draft
    let mut draft = ProviderDialogDraft::for_new(ToolId::Pi);
    draft.name = "My Pi Relay".into();
    draft.pi_provider_key = "my_pi_relay".into();
    draft.base_url = "https://pi-relay.example/v1".into();
    draft.api_key = "sk-pi-1".into();
    draft.pi_api_format = "openai-completions".into();
    let mut pm = PiModelDraft::new_default(ToolId::Pi);
    pm.id = "gpt-5.4".into();
    pm.name = "GPT 5.4".into();
    pm.context_window = "200000".into();
    pm.max_tokens = "16384".into();
    draft.pi_models = vec![pm];
    let (settings, meta) = draft.into_settings_and_meta().unwrap();
    let mut rec = ProviderRecord::new("My Pi Relay", "custom");
    rec.id = "pi:my_pi_relay".into();
    rec.set_settings(&settings);
    rec.set_meta(&meta);
    pi_runtime::set_provider_enabled(&paths, &rec, true).unwrap();

    // Seed OAuth login entry in auth.json, then remove provider -> OAuth must survive
    std::fs::write(
        pi_root.join("auth.json"),
        json!({ "my_pi_relay": { "type": "oauth", "access": "pi-oauth-token" } }).to_string(),
    )
    .unwrap();
    pi_runtime::remove_provider(&paths, "pi:my_pi_relay").unwrap();
    let auth_after: Value =
        serde_json::from_str(&std::fs::read_to_string(pi_root.join("auth.json")).unwrap()).unwrap();
    assert_eq!(auth_after["my_pi_relay"]["access"], "pi-oauth-token");

    // External deletion must not be resurrected by import_runtime
    let mut list = vec![rec.clone()];
    list[0].is_applied = true;
    pi_runtime::import_runtime(&paths, &mut list).unwrap();
    let models_after_import: Value =
        serde_json::from_str(&std::fs::read_to_string(pi_root.join("models.json")).unwrap())
            .unwrap();
    assert!(models_after_import["providers"].get("my_pi_relay").is_none());

    // Remove incomplete dummy OAuth file before probing pi --list-models against models.json.
    let _ = std::fs::remove_file(pi_root.join("auth.json"));
    // Re-enable and probe real installed `pi` CLI
    pi_runtime::set_provider_enabled(&paths, &rec, true).unwrap();
    if let Some(bin) = find_exe("pi") {
        let out = if bin.ends_with(".cmd") {
            Command::new("cmd")
                .args(["/C", &bin, "--list-models"])
                .env("PI_CODING_AGENT_DIR", &pi_root)
                .output()
                .expect("spawn pi.cmd")
        } else {
            Command::new(&bin)
                .arg("--list-models")
                .env("PI_CODING_AGENT_DIR", &pi_root)
                .output()
                .expect("spawn pi")
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "real pi CLI rejected models.json:\nstdout={stdout}\nstderr={stderr}"
        );
        assert!(
            stdout.contains("my_pi_relay") || stdout.contains("gpt-5.4"),
            "expected my_pi_relay/gpt-5.4 in pi --list-models:\nstdout={stdout}\nstderr={stderr}"
        );
        eprintln!("[ok:pi] pi --list-models exited 0 and listed my_pi_relay");
    } else {
        eprintln!("[skip:pi] pi binary not found on PATH");
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn all_other_nine_agents_end_to_end_roundtrip() {
    let (root, paths) = make_temp_paths("nine-agents");

    // 1. Claude Code: OpenCode Go preset (x-api-key) + subagent + UA + Gateway takeover/restore
    let cc_preset = presets::presets_for(ToolId::ClaudeCode)
        .into_iter()
        .find(|p| p.name == "OpenCode Go")
        .unwrap();
    let mut cc_draft = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
    cc_draft.apply_preset(0, &cc_preset);
    cc_draft.name = "OpenCode Go".into();
    cc_draft.api_key = "sk-go-xapikey".into();
    cc_draft.subagent_model = "claude-haiku-5-5".into();
    cc_draft.custom_user_agent = "my-ua/2.0".into();
    cc_draft.sonnet_1m = true;
    let (cc_s, cc_m) = cc_draft.into_settings_and_meta().unwrap();
    let mut cc_rec = ProviderRecord::new("OpenCode Go", "custom");
    cc_rec.id = "cc-go".into();
    cc_rec.set_settings(&cc_s);
    cc_rec.set_meta(&cc_m);
    apply_via_adapter(&paths, ToolId::ClaudeCode, &cc_rec);
    let cc_live: Value = serde_json::from_str(
        &std::fs::read_to_string(paths.primary_config(ToolId::ClaudeCode)).unwrap(),
    )
    .unwrap();
    assert_eq!(cc_live["env"]["ANTHROPIC_API_KEY"], "sk-go-xapikey");
    assert!(cc_live["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
    assert_eq!(cc_live["env"]["CLAUDE_CODE_SUBAGENT_MODEL"], "claude-haiku-5-5");
    assert_eq!(cc_live["env"]["USER_AGENT"], "my-ua/2.0");

    let mut cc_store = aitoolplus_core::store::StoreHandle::open(&paths).unwrap();
    cc_store
        .update(|s| {
            s.tool_mut(ToolId::ClaudeCode).providers.push(cc_rec.clone());
        })
        .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Claude,
        15721,
        GatewayProxyMode::Single,
        Some(cc_rec.id.clone()),
        Some(cc_rec.name.clone()),
    )
    .unwrap();
    let cc_gw: Value = serde_json::from_str(
        &std::fs::read_to_string(paths.primary_config(ToolId::ClaudeCode)).unwrap(),
    )
    .unwrap();
    assert_eq!(cc_gw["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "claude-haiku-5-5");
    assert!(
        cc_gw["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"]
            .as_str()
            .unwrap()
            .eq_ignore_ascii_case("claude-sonnet-5[1m]")
    );
    gateway::restore_cli_direct(&paths, GatewayCliKey::Claude).unwrap();
    let cc_restored: Value = serde_json::from_str(
        &std::fs::read_to_string(paths.primary_config(ToolId::ClaudeCode)).unwrap(),
    )
    .unwrap();
    assert_eq!(cc_restored["env"]["ANTHROPIC_API_KEY"], "sk-go-xapikey");

    // 2. Claude Desktop: dialog -> configLibrary profile -> restore_official clears enterpriseConfig
    let cd_paths = ClaudeDesktopPaths::from_paths(&paths);
    let mut cd_draft = ProviderDialogDraft::for_new(ToolId::ClaudeDesktop);
    cd_draft.name = "Desktop GW".into();
    cd_draft.base_url = "https://desktop.example/anthropic".into();
    cd_draft.api_key = "sk-cd".into();
    cd_draft.sonnet_model = "claude-sonnet-4".into();
    cd_draft.sonnet_1m = true;
    let (cd_s, cd_m) = cd_draft.into_settings_and_meta().unwrap();
    let mut cd_rec = ProviderRecord::new("Desktop GW", "custom");
    cd_rec.id = "cd:desktop-gw".into();
    cd_rec.set_settings(&cd_s);
    cd_rec.set_meta(&cd_m);
    apply_via_adapter(&paths, ToolId::ClaudeDesktop, &cd_rec);
    let cd_prof: Value = serde_json::from_str(
        &std::fs::read_to_string(cd_paths.config_library.join("desktop-gw.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(cd_prof["inferenceGatewayBaseUrl"], "https://desktop.example/anthropic");
    assert_eq!(cd_prof["inferenceModels"][0]["prefer1m"], true);
    assert!(cd_prof.get("env").is_none());
    std::fs::write(
        &cd_paths.live_config_3p,
        json!({ "deploymentMode": "3p", "enterpriseConfig": { "inferenceGatewayBaseUrl": "https://x" } }).to_string(),
    )
    .unwrap();
    claude_desktop::restore_official(&cd_paths).unwrap();
    let cd_after: Value =
        serde_json::from_str(&std::fs::read_to_string(&cd_paths.live_config_3p).unwrap()).unwrap();
    assert!(cd_after.get("enterpriseConfig").is_none());
    assert_eq!(cd_after["deploymentMode"], "1p");

    // 3. OpenCode: JSONC with trailing comma + V2 `providers` preserved + cost & variants round-trip
    let oc_dir = paths.tool_root(ToolId::OpenCode);
    std::fs::create_dir_all(&oc_dir).unwrap();
    std::fs::write(
        oc_dir.join("opencode.jsonc"),
        "{\n  // comment\n  \"provider\": {\n    \"oc1\": {\n      \"name\": \"OC One\",\n      \"npm\": \"@ai-sdk/anthropic\",\n      \"options\": { \"baseURL\": \"https://oc1.example\", \"apiKey\": \"sk-oc1\", },\n      \"models\": {\n        \"claude-sonnet-4\": {\n          \"name\": \"Sonnet 4\",\n          \"cost\": { \"input\": 3.0, \"output\": 15.0 },\n          \"variants\": { \"think\": { \"thinking\": { \"type\": \"enabled\", \"budgetTokens\": 4000 } } },\n        },\n      },\n    },\n  },\n  \"providers\": { \"v2native\": { \"package\": \"@ai-sdk/openai\" } },\n}\n",
    )
    .unwrap();
    let mut oc_list = vec![];
    assert!(import_current::import_opencode_current(&paths, &mut oc_list));
    let oc_draft = ProviderDialogDraft::from_record(ToolId::OpenCode, &oc_list[0]);
    let (oc_s, oc_m) = oc_draft.into_settings_and_meta().unwrap();
    let mut oc_rec = oc_list[0].clone();
    oc_rec.set_settings(&oc_s);
    oc_rec.set_meta(&oc_m);
    apply_via_adapter(&paths, ToolId::OpenCode, &oc_rec);
    let oc_after: Value = serde_json::from_str(
        &std::fs::read_to_string(oc_dir.join("opencode.jsonc")).unwrap(),
    )
    .unwrap();
    assert_eq!(oc_after["providers"]["v2native"]["package"], "@ai-sdk/openai");
    assert_eq!(
        oc_after["provider"]["oc1"]["models"]["claude-sonnet-4"]["cost"]["input"],
        3.0
    );
    assert_eq!(
        oc_after["provider"]["oc1"]["models"]["claude-sonnet-4"]["variants"]["think"]["thinking"]["budgetTokens"],
        4000
    );

    // 4. OpenClaw: JSON5 import, primary not hijacked, remove cleans catalog
    let claw_dir = paths.tool_root(ToolId::OpenClaw);
    std::fs::create_dir_all(&claw_dir).unwrap();
    std::fs::write(
        claw_dir.join("openclaw.json"),
        "{\n  // json5 comment\n  agents: { defaults: { model: { primary: 'keep/m0' }, models: { 'alpha/m1': {}, 'keep/m0': {} } } },\n  models: { mode: 'merge', providers: { alpha: { baseUrl: 'https://claw.example', api: 'openai-completions', models: [{ id: 'm1', name: 'M1' }] } } },\n}\n",
    )
    .unwrap();
    let mut claw_list = vec![];
    assert_eq!(adapters::openclaw::import_into(&paths, &mut claw_list).unwrap(), 1);
    let mut claw_rec = claw_list[0].clone();
    claw_rec.set_settings(&json!({
        "_providerKey": "alpha",
        "baseUrl": "https://claw2.example",
        "api": "openai-completions",
        "model": "m1",
        "models": [{ "id": "m1", "name": "M1" }]
    }));
    apply_via_adapter(&paths, ToolId::OpenClaw, &claw_rec);
    let claw_after: Value = serde_json::from_str(
        &std::fs::read_to_string(claw_dir.join("openclaw.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(claw_after["agents"]["defaults"]["model"]["primary"], "keep/m0");
    adapters::openclaw::remove_provider(&paths, "openclaw:alpha").unwrap();
    let claw_rm: Value = serde_json::from_str(
        &std::fs::read_to_string(claw_dir.join("openclaw.json")).unwrap(),
    )
    .unwrap();
    assert!(claw_rm["agents"]["defaults"]["models"].get("alpha/m1").is_none());
    assert!(claw_rm["agents"]["defaults"]["models"].get("keep/m0").is_some());

    // 5. MCode: preserves options.*, compat, enabled: false; defaultModel guard blocks delete
    let mcode_cfg = adapters::mcode::config_path(&paths);
    std::fs::create_dir_all(mcode_cfg.parent().unwrap()).unwrap();
    std::fs::write(&mcode_cfg, "defaultModel: custom_provider:mc/m1\n").unwrap();
    let mut mc_rec = ProviderRecord::new("MC", "custom");
    mc_rec.id = "mcode:mc".into();
    mc_rec.set_settings(&json!({
        "_providerKey": "mc",
        "name": "MC",
        "kind": "custom",
        "enabled": true,
        "api": "openai-completions",
        "options": { "baseURL": "https://mc.example/v1", "apiKey": "sk-mc", "customOpt": 7 },
        "models": { "m1": { "name": "M1", "compat": { "supportsStore": false } } }
    }));
    let mc_draft = ProviderDialogDraft::from_record(ToolId::Mcode, &mc_rec);
    let (mc_s, mc_m) = mc_draft.into_settings_and_meta().unwrap();
    mc_rec.set_settings(&mc_s);
    mc_rec.set_meta(&mc_m);
    apply_via_adapter(&paths, ToolId::Mcode, &mc_rec);
    assert!(adapters::mcode::remove_provider(&paths, "mcode:mc").is_err());

    // 6. Kimi: preserves managed:kimi-code OAuth, uses type=openai & display_name, import round-trips
    let kimi_cfg = paths.primary_config(ToolId::Kimi);
    std::fs::create_dir_all(kimi_cfg.parent().unwrap()).unwrap();
    std::fs::write(
        &kimi_cfg,
        "default_model = \"kimi-code/k2\"\n\n[providers.\"managed:kimi-code\"]\ntype = \"kimi\"\noauth = { access_token = \"tok\" }\n\n[models.\"kimi-code/k2\"]\nprovider = \"managed:kimi-code\"\nmodel = \"k2\"\nmax_context_size = 262144\n",
    )
    .unwrap();
    let mut kimi_rec = ProviderRecord::new("Kimi Relay", "custom");
    kimi_rec.set_settings(&json!({
        "base_url": "https://kimi-relay.example/v1",
        "api_key": "sk-kimi",
        "model": "gpt-5",
        "modelCatalog": [{ "key": "gpt-5", "model": "gpt-5", "display_name": "GPT 5" }]
    }));
    apply_via_adapter(&paths, ToolId::Kimi, &kimi_rec);
    let kimi_toml: toml_edit::DocumentMut =
        std::fs::read_to_string(&kimi_cfg).unwrap().parse().unwrap();
    assert!(
        kimi_toml["providers"]
            .as_table_like()
            .unwrap()
            .contains_key("managed:kimi-code")
    );
    assert_eq!(kimi_toml["providers"]["gpt-5"]["type"].as_str(), Some("openai"));
    assert_eq!(kimi_toml["models"]["gpt-5"]["display_name"].as_str(), Some("GPT 5"));
    let mut kimi_imp = vec![];
    assert!(import_current::import_kimi_current(&paths, &mut kimi_imp));
    assert_eq!(kimi_imp[0].resolve_credentials(ToolId::Kimi).0, "https://kimi-relay.example/v1");

    // 7. Grok: preserves user-local table, writes session_summary, modelCatalog round-trips
    let grok_cfg = paths.primary_config(ToolId::Grok);
    std::fs::create_dir_all(grok_cfg.parent().unwrap()).unwrap();
    std::fs::write(
        &grok_cfg,
        "[model.user-local]\nbase_url = \"http://127.0.0.1:9999/v1\"\nname = \"User Local\"\n",
    )
    .unwrap();
    let mut grok_rec = ProviderRecord::new("Grok P1", "custom");
    grok_rec.set_settings(&json!({
        "model": "gp1",
        "modelCatalog": [{ "key": "gp1", "model": "grok-4", "base_url": "https://grok1.example/v1", "api_key": "gk1" }]
    }));
    apply_via_adapter(&paths, ToolId::Grok, &grok_rec);
    let grok_toml: toml_edit::DocumentMut =
        std::fs::read_to_string(&grok_cfg).unwrap().parse().unwrap();
    assert!(
        grok_toml["model"]
            .as_table_like()
            .unwrap()
            .contains_key("user-local")
    );
    assert_eq!(grok_toml["models"]["session_summary"].as_str(), Some("gp1"));
    let mut grok_imp = vec![];
    assert!(import_current::import_grok_current(&paths, &mut grok_imp));
    assert_eq!(grok_imp[0].resolve_credentials(ToolId::Grok).0, "https://grok1.example/v1");

    // 8. Hermes: duplicate YAML dedup, max_tokens/image_input round-trip, cleared api_key not resurrected, model.context_length preserved
    let h_paths = HermesRuntimePaths::from_paths(&paths);
    std::fs::create_dir_all(&h_paths.root).unwrap();
    std::fs::write(
        &h_paths.config,
        "model:\n  context_length: 128000\nfoo: old\nfoo: new\n",
    )
    .unwrap();
    let mut h_draft = ProviderDialogDraft::for_new(ToolId::Hermes);
    h_draft.name = "Hermes P1".into();
    h_draft.pi_provider_key = "hp1".into();
    h_draft.base_url = "https://hermes.example/v1".into();
    h_draft.api_key = "sk-h-1".into();
    let mut hm = PiModelDraft::new_default(ToolId::Hermes);
    hm.id = "m1".into();
    hm.max_tokens = "16384".into();
    hm.image_input = true;
    h_draft.pi_models = vec![hm];
    let (h_s, h_m) = h_draft.into_settings_and_meta().unwrap();
    let mut h_rec = ProviderRecord::new("Hermes P1", "custom");
    h_rec.id = "hermes:hp1".into();
    h_rec.set_settings(&h_s);
    h_rec.set_meta(&h_m);
    hermes::apply_provider(&h_paths, &h_rec).unwrap();

    // Clear api_key -> must NOT resurrect old secret
    let mut h_edit = ProviderDialogDraft::from_record(ToolId::Hermes, &h_rec);
    assert_eq!(h_edit.pi_models[0].max_tokens, "16384");
    assert!(h_edit.pi_models[0].image_input);
    h_edit.api_key.clear();
    let (h_s2, _) = h_edit.into_settings_and_meta().unwrap();
    h_rec.set_settings(&h_s2);
    hermes::apply_provider(&h_paths, &h_rec).unwrap();
    let h_text = std::fs::read_to_string(&h_paths.config).unwrap();
    assert!(
        !h_text.contains("api_key:"),
        "cleared api_key must not resurrect in Hermes config.yaml:\n{h_text}"
    );
    hermes::set_provider_enabled(&h_paths, &h_rec, false).unwrap();
    let h_after = std::fs::read_to_string(&h_paths.config).unwrap();
    assert!(
        h_after.contains("context_length: 128000"),
        "model.context_length must survive remove_provider:\n{h_after}"
    );
    assert!(
        !h_after.contains("provider:"),
        "removed provider must clear model.provider:\n{h_after}"
    );

    // 9. DSH: refs: null credentials fix + cordis.patch.yml upsert + real schema + import hydrates apiKey
    let d_paths = DshRuntimePaths::from_paths(&paths);
    std::fs::create_dir_all(d_paths.root.join("profiles").join("web")).unwrap();
    std::fs::write(&d_paths.credentials, "version: 1\nrefs: null\nrecords:\n  k: v\n").unwrap();
    std::fs::write(
        d_paths.root.join("profiles").join("web").join("cordis.patch.yml"),
        "- id: other\n  config: {}\n",
    )
    .unwrap();
    let mut d_draft = ProviderDialogDraft::for_new(ToolId::Dsh);
    d_draft.name = "DSH One".into();
    d_draft.pi_provider_key = "dsh-one".into();
    d_draft.base_url = "https://dsh.example/v1".into();
    d_draft.api_key = "sk-dsh-e2e".into();
    d_draft.codex_reasoning_effort = "high".into();
    let mut dm = PiModelDraft::new_default(ToolId::Dsh);
    dm.id = "deepseek-chat".into();
    dm.context_window = "64000".into();
    d_draft.pi_models = vec![dm];
    let (d_s, d_m) = d_draft.into_settings_and_meta().unwrap();
    let mut d_rec = ProviderRecord::new("DSH One", "custom");
    d_rec.id = "dsh:dsh-one".into();
    d_rec.set_settings(&d_s);
    d_rec.set_meta(&d_m);
    dsh::apply_provider(&d_paths, &d_rec).unwrap();
    let mut d_imp = vec![];
    assert_eq!(dsh::import_runtime(&d_paths, &mut d_imp).unwrap(), 1);
    assert_eq!(d_imp[0].resolve_credentials(ToolId::Dsh).1, "sk-dsh-e2e");

    let _ = std::fs::remove_dir_all(&root);
}

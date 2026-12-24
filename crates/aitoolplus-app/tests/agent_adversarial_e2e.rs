//! Deep adversarial E2E self-test suite across all 11 agents, all presets,
//! unicode/collision/clear-field edge cases, MCP coexistence, backup/restore,
//! live Local Gateway HTTP proxying, and real installed CLI binaries.
//!
//! Strictly uses isolated temp directories — never touches user configs.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aitoolplus_app::store::{CustomHeaderDraft, PiModelDraft, ProviderDialogDraft};
use aitoolplus_core::ToolId;
use aitoolplus_core::adapters::{self, ApplyCtx};
use aitoolplus_core::backup;
use aitoolplus_core::cc_switch_import::{self, CcSwitchProviderRow};
use aitoolplus_core::claude_desktop::{self, ClaudeDesktopPaths};
use aitoolplus_core::config::MergeStrategy;
use aitoolplus_core::dsh::{self, DshRuntimePaths};
use aitoolplus_core::gateway::cli_proxy::codex::AI_TOOLBOX_CODEX_MODEL_CATALOG_FILENAME;
use aitoolplus_core::gateway::router::{GatewayRouteTarget, UpstreamAuthType};
use aitoolplus_core::gateway::transformer::types::AiProtocol;
use aitoolplus_core::gateway::{
    self, GatewayCliKey, GatewayProxyMode, GatewayServer, GatewaySettings,
};
use aitoolplus_core::hermes::{self, HermesRuntimePaths};
use aitoolplus_core::mcp::{self, McpServer, McpServerType};
use aitoolplus_core::paths::Paths;
use aitoolplus_core::pi_runtime;
use aitoolplus_core::presets;
use aitoolplus_core::providers::ProviderRecord;
use aitoolplus_core::settings::AppSettings;
use aitoolplus_core::store::{Store, StoreHandle};
use serde_json::{Value, json};

fn make_temp_paths(label: &str) -> (PathBuf, Paths) {
    let root = std::env::temp_dir().join(format!(
        "aitoolplus-adv-{label}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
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

fn run_cli(bin: &str, args: &[&str], envs: &[(&str, &Path)]) -> std::process::Output {
    let mut cmd = if bin.ends_with(".cmd") {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(bin).args(args);
        c
    } else {
        let mut c = Command::new(bin);
        c.args(args);
        c
    };
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn cli")
}

fn assert_codex_cli_ok(stage: &str, codex_home: &Path) {
    let Some(bin) = find_exe("codex") else {
        eprintln!("[skip:{stage}] codex binary not found");
        return;
    };
    let out = run_cli(&bin, &["features", "list"], &[("CODEX_HOME", codex_home)]);
    let cfg = std::fs::read_to_string(codex_home.join("config.toml")).unwrap_or_default();
    assert!(
        out.status.success(),
        "real codex CLI failed at [{stage}]:\nstdout={}\nstderr={}\nconfig.toml:\n{cfg}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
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
    adapter
        .apply(&ctx)
        .unwrap_or_else(|e| panic!("adapter apply failed for {tool:?} ({}): {e}", rec.name));
}

fn slug_for_test(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == '-' || ch == ' ' || ch == '.') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "provider".to_string()
    } else {
        trimmed.to_string()
    }
}

#[test]
fn suite1_all_presets_matrix_and_real_clis() {
    let (root, paths) = make_temp_paths("presets");

    // 1. Codex: EVERY preset through dialog -> adapter -> real `codex features list` + round-trip
    let codex_presets = presets::presets_for(ToolId::Codex);
    assert!(!codex_presets.is_empty());
    let codex_home = paths.tool_root(ToolId::Codex);
    for (idx, preset) in codex_presets.iter().enumerate() {
        if preset.name == "OpenAI 官方" {
            assert_eq!(preset.category, "official");
        } else {
            assert_eq!(
                preset.category, "custom",
                "Codex preset '{}' should be category=custom",
                preset.name
            );
        }
        let mut draft = ProviderDialogDraft::for_new(ToolId::Codex);
        draft.apply_preset(idx, preset);
        if preset.category != "official" {
            draft.api_key = format!("sk-codex-preset-{idx}");
        }
        let expected_wire = draft.codex_wire_api.clone();
        let expected_url = draft.base_url.clone();
        let expected_model = draft.model.clone();
        let (settings, meta) = draft
            .into_settings_and_meta()
            .unwrap_or_else(|e| panic!("Codex preset '{}' failed draft serialize: {e}", preset.name));
        if preset.category != "official" {
            let expected_fmt = if expected_wire == "chat" {
                "openai_chat"
            } else {
                "openai_responses"
            };
            assert_eq!(
                meta.api_format.as_deref(),
                Some(expected_fmt),
                "Codex preset '{}' meta.api_format mismatch",
                preset.name
            );
        }
        let mut rec = ProviderRecord::new(preset.name, preset.category);
        rec.id = format!("codex-preset-{idx}");
        rec.set_settings(&settings);
        rec.set_meta(&meta);
        // Clean directory between presets so stale entries don't mask issues.
        let _ = std::fs::remove_dir_all(&codex_home);
        apply_via_adapter(&paths, ToolId::Codex, &rec);
        assert_codex_cli_ok(&format!("codex-preset-{idx}-{}", preset.name), &codex_home);

        if preset.category != "official" {
            let disk_toml = std::fs::read_to_string(codex_home.join("config.toml")).unwrap();
            assert!(
                disk_toml.contains("wire_api = \"responses\""),
                "Codex preset '{}' must normalize wire_api=responses on disk:\n{disk_toml}",
                preset.name
            );
            assert!(
                !disk_toml.contains("wire_api = \"chat\""),
                "Codex preset '{}' leaked deprecated wire_api=chat to disk:\n{disk_toml}",
                preset.name
            );
            let gw_target = GatewayRouteTarget::from_provider(&rec, GatewayCliKey::Codex)
                .expect("codex gateway target");
            let expected_proto = if expected_wire == "chat" {
                AiProtocol::OpenAiChat
            } else {
                AiProtocol::OpenAiResponses
            };
            assert_eq!(
                gw_target.target_protocol, expected_proto,
                "Codex preset '{}' gateway target_protocol mismatch",
                preset.name
            );
        }

        // Round-trip back into dialog
        if preset.category != "official" {
            let rt = ProviderDialogDraft::from_record(ToolId::Codex, &rec);
            assert_eq!(rt.base_url, expected_url, "Codex preset '{}' base_url rt", preset.name);
            assert_eq!(
                rt.api_key,
                format!("sk-codex-preset-{idx}"),
                "Codex preset '{}' api_key rt",
                preset.name
            );
            if !expected_model.is_empty() {
                assert_eq!(rt.model, expected_model, "Codex preset '{}' model rt", preset.name);
            }
            assert_eq!(
                rt.codex_wire_api, expected_wire,
                "Codex preset '{}' wire_api rt",
                preset.name
            );
        }
        eprintln!("[ok:codex-preset] #{idx} {}", preset.name);
    }

    // 2. Claude Code: EVERY preset through dialog -> adapter -> GatewayRouteTarget check
    let cc_presets = presets::presets_for(ToolId::ClaudeCode);
    assert!(!cc_presets.is_empty());
    let cc_cfg = paths.primary_config(ToolId::ClaudeCode);
    for (idx, preset) in cc_presets.iter().enumerate() {
        if preset.name == "Claude 官方" {
            assert_eq!(preset.category, "official");
        } else {
            assert_ne!(
                preset.category, "official",
                "Claude preset '{}' must not be category=official",
                preset.name
            );
        }
        let mut draft = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
        draft.apply_preset(idx, preset);
        if preset.category != "official" {
            draft.api_key = format!("sk-cc-preset-{idx}");
        }
        let (settings, meta) = draft
            .into_settings_and_meta()
            .unwrap_or_else(|e| panic!("Claude preset '{}' failed draft serialize: {e}", preset.name));
        let mut rec = ProviderRecord::new(preset.name, preset.category);
        rec.id = format!("cc-preset-{idx}");
        rec.set_settings(&settings);
        rec.set_meta(&meta);
        apply_via_adapter(&paths, ToolId::ClaudeCode, &rec);

        let disk: Value = serde_json::from_str(&std::fs::read_to_string(&cc_cfg).unwrap()).unwrap();
        if preset.category != "official" {
            let env = disk["env"].as_object().expect("env object");
            let is_x_api_key = matches!(preset.name, "OpenCode Go" | "Gemini Native");
            let target = GatewayRouteTarget::from_provider(&rec, GatewayCliKey::Claude)
                .expect("gateway route target");
            assert_eq!(
                target.api_key,
                format!("sk-cc-preset-{idx}"),
                "Claude preset '{}' resolved api_key mismatch",
                preset.name
            );
            if is_x_api_key {
                assert_eq!(
                    env.get("ANTHROPIC_API_KEY").and_then(Value::as_str),
                    Some(format!("sk-cc-preset-{idx}").as_str()),
                    "Claude preset '{}' must write ANTHROPIC_API_KEY",
                    preset.name
                );
                assert!(
                    !env.contains_key("ANTHROPIC_AUTH_TOKEN"),
                    "Claude preset '{}' must not write ANTHROPIC_AUTH_TOKEN",
                    preset.name
                );
                assert_eq!(target.auth_type, UpstreamAuthType::AnthropicApiKey);
            } else {
                assert_eq!(
                    env.get("ANTHROPIC_AUTH_TOKEN").and_then(Value::as_str),
                    Some(format!("sk-cc-preset-{idx}").as_str()),
                    "Claude preset '{}' must write ANTHROPIC_AUTH_TOKEN",
                    preset.name
                );
                assert_eq!(target.auth_type, UpstreamAuthType::Bearer);
            }
        }
        eprintln!("[ok:claude-preset] #{idx} {}", preset.name);
    }

    // 3. Pi: EVERY preset through dialog -> set_provider_enabled -> real `pi --list-models` for built-in protocols
    let pi_presets = presets::presets_for(ToolId::Pi);
    assert!(!pi_presets.is_empty());
    let pi_root = paths.tool_root(ToolId::Pi);
    let pi_bin = find_exe("pi");
    for (idx, preset) in pi_presets.iter().enumerate() {
        let _ = std::fs::remove_dir_all(&pi_root);
        std::fs::create_dir_all(&pi_root).unwrap();
        let mut draft = ProviderDialogDraft::for_new(ToolId::Pi);
        draft.apply_preset(idx, preset);
        if preset.name == "Anthropic 官方" || preset.name == "OpenAI 官方" {
            // Official Pi presets may have empty baseUrl/key or rely on defaults; give synthetic values if empty.
            if draft.base_url.trim().is_empty() {
                draft.base_url = format!("https://pi-official-{idx}.example/v1");
            }
        }
        draft.api_key = format!("sk-pi-preset-{idx}");
        if draft.pi_provider_key.trim().is_empty() {
            draft.pi_provider_key = format!("pi_preset_{idx}");
        }
        if draft.pi_models.iter().all(|m| m.id.trim().is_empty()) {
            let mut m = PiModelDraft::new_default(ToolId::Pi);
            m.id = format!("model-{idx}");
            draft.pi_models = vec![m];
        }
        let pkey = draft.pi_provider_key.clone();
        let api_proto = draft.pi_api_format.clone();
        let (settings, meta) = draft
            .into_settings_and_meta()
            .unwrap_or_else(|e| panic!("Pi preset '{}' failed draft serialize: {e}", preset.name));
        let mut rec = ProviderRecord::new(preset.name, "custom");
        rec.id = format!("pi:{pkey}");
        rec.set_settings(&settings);
        rec.set_meta(&meta);
        pi_runtime::set_provider_enabled(&paths, &rec, true)
            .unwrap_or_else(|e| panic!("Pi preset '{}' set_provider_enabled failed: {e}", preset.name));

        // Skip custom extension protocols (`anyrouter-*`) for built-in CLI probe
        if !api_proto.starts_with("anyrouter-") {
            if let Some(ref bin) = pi_bin {
                let out = run_cli(bin, &["--list-models"], &[("PI_CODING_AGENT_DIR", &pi_root)]);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert!(
                    out.status.success(),
                    "real pi CLI rejected preset '{}' ({api_proto}):\nstdout={stdout}\nstderr={stderr}",
                    preset.name
                );
                assert!(
                    stdout.contains(&pkey),
                    "pi --list-models missing key '{pkey}' for preset '{}':\nstdout={stdout}\nstderr={stderr}",
                    preset.name
                );
            }
        }
        eprintln!("[ok:pi-preset] #{idx} {} ({api_proto})", preset.name);
    }

    // 4. MCode: EVERY preset through dialog -> set_provider_enabled -> YAML round-trip
    let mc_presets = presets::presets_for(ToolId::Mcode);
    assert!(!mc_presets.is_empty());
    let mc_cfg = adapters::mcode::config_path(&paths);
    for (idx, preset) in mc_presets.iter().enumerate() {
        let _ = std::fs::remove_file(&mc_cfg);
        let mut draft = ProviderDialogDraft::for_new(ToolId::Mcode);
        draft.apply_preset(idx, preset);
        if draft.base_url.trim().is_empty() {
            // Verify MCode guard rejects empty baseURL for Custom preset, then supply a URL for round-trip check.
            let (empty_s, empty_m) = draft.into_settings_and_meta().unwrap();
            let mut bad_rec = ProviderRecord::new(preset.name, "custom");
            bad_rec.id = format!("mcode:bad-{idx}");
            bad_rec.set_settings(&empty_s);
            bad_rec.set_meta(&empty_m);
            assert!(
                adapters::mcode::set_provider_enabled(&paths, &bad_rec, true).is_err(),
                "MCode must reject empty baseURL for preset '{}'",
                preset.name
            );
            draft.base_url = format!("https://mc-custom-{idx}.example/v1");
        }
        draft.api_key = format!("sk-mc-preset-{idx}");
        if draft.pi_provider_key.trim().is_empty() {
            draft.pi_provider_key = format!("mc_preset_{idx}");
        }
        if draft.pi_models.iter().all(|m| m.id.trim().is_empty()) {
            let mut m = PiModelDraft::new_default(ToolId::Mcode);
            m.id = format!("mc-model-{idx}");
            draft.pi_models = vec![m];
        }
        let expected_url = draft.base_url.clone();
        let (settings, meta) = draft
            .into_settings_and_meta()
            .unwrap_or_else(|e| panic!("MCode preset '{}' failed draft serialize: {e}", preset.name));
        let mut rec = ProviderRecord::new(preset.name, "custom");
        rec.id = format!("mcode:{}", draft.pi_provider_key);
        rec.set_settings(&settings);
        rec.set_meta(&meta);
        adapters::mcode::set_provider_enabled(&paths, &rec, true)
            .unwrap_or_else(|e| panic!("MCode preset '{}' enable failed: {e}", preset.name));
        let raw_yaml = std::fs::read_to_string(&mc_cfg).unwrap();
        let parsed = adapters::adapter_for(ToolId::Mcode)
            .read_current(&paths)
            .unwrap_or_else(|e| panic!("MCode preset '{}' invalid YAML: {e}\n{raw_yaml}", preset.name));
        assert!(parsed.get("custom_provider").is_some(), "MCode preset '{}' missing custom_provider", preset.name);
        let rt = ProviderDialogDraft::from_record(ToolId::Mcode, &rec);
        assert_eq!(rt.base_url, expected_url);
        eprintln!("[ok:mcode-preset] #{idx} {}", preset.name);
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn suite2_unicode_collisions_clear_fields_mcp_and_backup() {
    let (root, paths) = make_temp_paths("adv-matrix");

    // --- A. Unicode, punctuation, and reserved names across ALL 11 tools ---
    let nasty_names = ["智谱 GLM", "我的中转站", "测试 (1)", "!!!", "openai", "ollama", "lmstudio"];
    for (i, name) in nasty_names.iter().enumerate() {
        // Codex (+ real CLI!)
        let codex_home = paths.tool_root(ToolId::Codex);
        let _ = std::fs::remove_dir_all(&codex_home);
        let mut cdx = ProviderDialogDraft::for_new(ToolId::Codex);
        cdx.name = (*name).to_string();
        cdx.base_url = format!("https://nasty-{i}.example/v1");
        cdx.api_key = format!("sk-nasty-{i}");
        cdx.model = "gpt-5.4".into();
        let (s, m) = cdx.into_settings_and_meta().unwrap();
        let mut rec = ProviderRecord::new(*name, "custom");
        rec.id = format!("nasty-codex-{i}");
        rec.set_settings(&s);
        rec.set_meta(&m);
        apply_via_adapter(&paths, ToolId::Codex, &rec);
        assert_codex_cli_ok(&format!("nasty-codex-{i}"), &codex_home);

        // Claude Code
        let mut cc = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
        cc.name = (*name).to_string();
        cc.base_url = format!("https://nasty-cc-{i}.example");
        cc.api_key = format!("sk-nasty-cc-{i}");
        let (s, m) = cc.into_settings_and_meta().unwrap();
        let mut rec = ProviderRecord::new(*name, "custom");
        rec.set_settings(&s);
        rec.set_meta(&m);
        apply_via_adapter(&paths, ToolId::ClaudeCode, &rec);

        // Claude Desktop
        let mut cdesk = ProviderDialogDraft::for_new(ToolId::ClaudeDesktop);
        cdesk.name = (*name).to_string();
        cdesk.base_url = format!("https://nasty-cd-{i}.example");
        cdesk.api_key = format!("sk-nasty-cd-{i}");
        cdesk.sonnet_model = "claude-sonnet-4".into();
        let (s, m) = cdesk.into_settings_and_meta().unwrap();
        let mut rec = ProviderRecord::new(*name, "custom");
        rec.id = format!("cd:{}-{}", slug_for_test(name), i);
        rec.set_settings(&s);
        rec.set_meta(&m);
        apply_via_adapter(&paths, ToolId::ClaudeDesktop, &rec);

        // Grok
        let mut gr = ProviderDialogDraft::for_new(ToolId::Grok);
        gr.name = (*name).to_string();
        gr.base_url = format!("https://nasty-grok-{i}.example/v1");
        gr.api_key = format!("sk-nasty-grok-{i}");
        gr.model = format!("grok-m-{i}");
        let (s, m) = gr.into_settings_and_meta().unwrap();
        let mut rec = ProviderRecord::new(*name, "custom");
        rec.set_settings(&s);
        rec.set_meta(&m);
        apply_via_adapter(&paths, ToolId::Grok, &rec);

        // Kimi
        let mut km = ProviderDialogDraft::for_new(ToolId::Kimi);
        km.name = (*name).to_string();
        km.base_url = format!("https://nasty-kimi-{i}.example/v1");
        km.api_key = format!("sk-nasty-kimi-{i}");
        km.model = format!("kimi-m-{i}");
        let (s, m) = km.into_settings_and_meta().unwrap();
        let mut rec = ProviderRecord::new(*name, "custom");
        rec.set_settings(&s);
        rec.set_meta(&m);
        apply_via_adapter(&paths, ToolId::Kimi, &rec);

        // Keyed/additive tools
        for tool in [
            ToolId::Pi,
            ToolId::OpenCode,
            ToolId::OpenClaw,
            ToolId::Mcode,
            ToolId::Hermes,
            ToolId::Dsh,
        ] {
            let mut d = ProviderDialogDraft::for_new(tool);
            d.name = (*name).to_string();
            d.pi_provider_key = format!("{}-{i}", slug_for_test(name));
            d.base_url = format!("https://nasty-{}-{i}.example/v1", tool.key());
            d.api_key = format!("sk-n-{i}");
            let mut pm = PiModelDraft::new_default(tool);
            pm.id = format!("m-{i}");
            d.pi_models = vec![pm];
            let (s, m) = d.into_settings_and_meta().unwrap();
            let mut rec = ProviderRecord::new(*name, "custom");
            rec.id = format!("{}:{}", tool.key(), d.pi_provider_key);
            rec.set_settings(&s);
            rec.set_meta(&m);
            match tool {
                ToolId::Pi => {
                    pi_runtime::set_provider_enabled(&paths, &rec, true).unwrap();
                }
                ToolId::OpenCode => {
                    adapters::opencode::set_provider_enabled(&paths, &rec, true).unwrap();
                }
                ToolId::OpenClaw => {
                    adapters::openclaw::set_provider_enabled(&paths, &rec, true).unwrap();
                }
                ToolId::Mcode => {
                    adapters::mcode::set_provider_enabled(&paths, &rec, true).unwrap();
                }
                ToolId::Hermes => {
                    let h = HermesRuntimePaths::from_paths(&paths);
                    hermes::set_provider_enabled(&h, &rec, true).unwrap();
                }
                ToolId::Dsh => {
                    let dsh_p = DshRuntimePaths::from_paths(&paths);
                    dsh::set_provider_enabled(&dsh_p, &rec, true).unwrap();
                }
                _ => unreachable!(),
            }
        }
    }

    // --- B. Duplicate + delete isolation for all 7 keyed tools ---
    for tool in [
        ToolId::Pi,
        ToolId::OpenCode,
        ToolId::OpenClaw,
        ToolId::Mcode,
        ToolId::Hermes,
        ToolId::Dsh,
        ToolId::ClaudeDesktop,
    ] {
        let mut orig = ProviderRecord::new("Orig", "custom");
        let pfx = match tool {
            ToolId::ClaudeDesktop => "cd:",
            ToolId::Pi => "pi:",
            ToolId::OpenCode => "opencode:",
            ToolId::OpenClaw => "openclaw:",
            ToolId::Mcode => "mcode:",
            ToolId::Hermes => "hermes:",
            ToolId::Dsh => "dsh:",
            _ => unreachable!(),
        };
        let orig_key = "dup_orig";
        let copy_key = "dup_orig-copy";
        orig.id = format!("{pfx}{orig_key}");
        let mut d = ProviderDialogDraft::for_new(tool);
        d.name = "Orig".into();
        d.pi_provider_key = orig_key.into();
        d.base_url = "https://dup.example/v1".into();
        d.api_key = "sk-dup".into();
        if tool == ToolId::ClaudeDesktop {
            d.sonnet_model = "claude-sonnet-4".into();
        } else {
            let mut pm = PiModelDraft::new_default(tool);
            pm.id = "dup-model".into();
            d.pi_models = vec![pm];
        }
        let (s, m) = d.into_settings_and_meta().unwrap();
        orig.set_settings(&s);
        orig.set_meta(&m);

        let mut copy = orig.clone();
        copy.id = format!("{pfx}{copy_key}");
        copy.name = "Orig (Copy)".into();
        let mut cs = copy.settings();
        let co = cs.as_object_mut().unwrap();
        co.insert("_providerKey".into(), Value::String(copy_key.into()));
        if co.contains_key("name") {
            co.insert("name".into(), Value::String(copy.name.clone()));
        }
        if co.contains_key("displayName") {
            co.insert("displayName".into(), Value::String(copy.name.clone()));
        }
        copy.set_settings(&cs);

        match tool {
            ToolId::Pi => {
                pi_runtime::set_provider_enabled(&paths, &orig, true).unwrap();
                pi_runtime::set_provider_enabled(&paths, &copy, true).unwrap();
                pi_runtime::remove_provider(&paths, copy_key).unwrap();
                let j: Value = serde_json::from_str(
                    &std::fs::read_to_string(paths.tool_root(ToolId::Pi).join("models.json")).unwrap(),
                )
                .unwrap();
                assert!(j["providers"].get(orig_key).is_some(), "Pi orig lost");
                assert!(j["providers"].get(copy_key).is_none(), "Pi copy left");
            }
            ToolId::OpenCode => {
                adapters::opencode::set_provider_enabled(&paths, &orig, true).unwrap();
                adapters::opencode::set_provider_enabled(&paths, &copy, true).unwrap();
                adapters::opencode::remove_provider(&paths, copy_key).unwrap();
                let j: Value = serde_json::from_str(
                    &std::fs::read_to_string(adapters::opencode::resolve_config_file(&paths)).unwrap(),
                )
                .unwrap();
                assert!(j["provider"].get(orig_key).is_some(), "OpenCode orig lost");
                assert!(j["provider"].get(copy_key).is_none(), "OpenCode copy left");
            }
            ToolId::OpenClaw => {
                adapters::openclaw::set_provider_enabled(&paths, &orig, true).unwrap();
                adapters::openclaw::set_provider_enabled(&paths, &copy, true).unwrap();
                adapters::openclaw::remove_provider(&paths, copy_key).unwrap();
                let j: Value = serde_json::from_str(
                    &std::fs::read_to_string(paths.tool_root(ToolId::OpenClaw).join("openclaw.json"))
                        .unwrap(),
                )
                .unwrap();
                assert!(j["models"]["providers"].get(orig_key).is_some(), "OpenClaw orig lost");
                assert!(j["models"]["providers"].get(copy_key).is_none(), "OpenClaw copy left");
            }
            ToolId::Mcode => {
                adapters::mcode::set_provider_enabled(&paths, &orig, true).unwrap();
                adapters::mcode::set_provider_enabled(&paths, &copy, true).unwrap();
                adapters::mcode::remove_provider(&paths, copy_key).unwrap();
                let y = adapters::adapter_for(ToolId::Mcode).read_current(&paths).unwrap();
                let provs = y["custom_provider"].as_object().unwrap();
                assert!(provs.contains_key(orig_key));
                assert!(!provs.contains_key(copy_key));
            }
            ToolId::Hermes => {
                let h = HermesRuntimePaths::from_paths(&paths);
                hermes::set_provider_enabled(&h, &orig, true).unwrap();
                hermes::set_provider_enabled(&h, &copy, true).unwrap();
                let before = std::fs::read_to_string(&h.config).unwrap();
                assert!(before.contains("name: Orig\n"), "Hermes orig missing before delete:\n{before}");
                assert!(before.contains("name: Orig (Copy)"), "Hermes copy missing before delete:\n{before}");
                hermes::remove_provider(&h, "Orig (Copy)").unwrap();
                let raw = std::fs::read_to_string(&h.config).unwrap();
                assert!(raw.contains("name: Orig\n"), "Hermes orig lost:\n{raw}");
                assert!(!raw.contains("Orig (Copy)"), "Hermes copy left:\n{raw}");
            }
            ToolId::Dsh => {
                let dsh_p = DshRuntimePaths::from_paths(&paths);
                dsh::set_provider_enabled(&dsh_p, &orig, true).unwrap();
                dsh::set_provider_enabled(&dsh_p, &copy, true).unwrap();
                dsh::remove_provider(&dsh_p, copy_key).unwrap();
                let raw = dsh::read_settings(&dsh_p).unwrap();
                assert!(raw.contains(orig_key), "DSH orig lost:\n{raw}");
                assert!(!raw.contains(copy_key), "DSH copy left:\n{raw}");
            }
            ToolId::ClaudeDesktop => {
                let cd = ClaudeDesktopPaths::from_paths(&paths);
                claude_desktop::apply_profile(&cd, &orig).unwrap();
                claude_desktop::apply_profile(&cd, &copy).unwrap();
                claude_desktop::remove_provider(&cd, copy_key).unwrap();
                assert!(cd.config_library.join(format!("{orig_key}.json")).exists());
                assert!(!cd.config_library.join(format!("{copy_key}.json")).exists());
            }
            _ => unreachable!(),
        }
    }

    // --- C. Edit & clear optional fields: ZERO resurrection ---
    {
        let (clr_root, clr_paths) = make_temp_paths("clear-fields");
        // Codex clear api_key
        let mut cdx = ProviderDialogDraft::for_new(ToolId::Codex);
        cdx.name = "ClearCodex".into();
        cdx.base_url = "https://clear-codex.example/v1".into();
        cdx.api_key = "sk-clear-me".into();
        cdx.model = "gpt-5.4".into();
        cdx.codex_reasoning_effort = "high".into();
        cdx.custom_user_agent = "ua/1.0".into();
        cdx.custom_headers_list = vec![CustomHeaderDraft {
            key: "X-Clear".into(),
            value: "1".into(),
        }];
        let (s, m) = cdx.into_settings_and_meta().unwrap();
        let mut rec = ProviderRecord::new("ClearCodex", "custom");
        rec.set_settings(&s);
        rec.set_meta(&m);
        apply_via_adapter(&clr_paths, ToolId::Codex, &rec);

        let mut edit = ProviderDialogDraft::from_record(ToolId::Codex, &rec);
        edit.api_key.clear();
        edit.custom_user_agent.clear();
        edit.custom_headers_list.clear();
        edit.codex_reasoning_effort.clear();
        let (s2, m2) = edit.into_settings_and_meta().unwrap();
        assert!(m2.custom_user_agent.is_none());
        assert!(m2.custom_headers.is_none());
        rec.set_settings(&s2);
        rec.set_meta(&m2);
        apply_via_adapter(&clr_paths, ToolId::Codex, &rec);
        let disk = std::fs::read_to_string(clr_paths.primary_config(ToolId::Codex)).unwrap();
        assert!(
            !disk.contains("sk-clear-me"),
            "Codex resurrected cleared api_key:\n{disk}"
        );
        assert!(
            !disk.contains("model_reasoning_effort"),
            "Codex resurrected cleared model_reasoning_effort:\n{disk}"
        );
        assert_codex_cli_ok("clear-fields-codex", &clr_paths.tool_root(ToolId::Codex));

        // Claude Code clear api_key, subagent_model, UA
        let mut cc = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
        cc.name = "ClearCC".into();
        cc.base_url = "https://clear-cc.example".into();
        cc.api_key = "sk-cc-clear".into();
        cc.subagent_model = "claude-haiku-5-5".into();
        cc.custom_user_agent = "cc-ua/1".into();
        let (s, m) = cc.into_settings_and_meta().unwrap();
        let mut cc_rec = ProviderRecord::new("ClearCC", "custom");
        cc_rec.set_settings(&s);
        cc_rec.set_meta(&m);
        apply_via_adapter(&clr_paths, ToolId::ClaudeCode, &cc_rec);

        let mut cc_edit = ProviderDialogDraft::from_record(ToolId::ClaudeCode, &cc_rec);
        cc_edit.api_key.clear();
        cc_edit.subagent_model.clear();
        cc_edit.custom_user_agent.clear();
        let (s2, m2) = cc_edit.into_settings_and_meta().unwrap();
        cc_rec.set_settings(&s2);
        cc_rec.set_meta(&m2);
        apply_via_adapter(&clr_paths, ToolId::ClaudeCode, &cc_rec);
        let cc_disk = std::fs::read_to_string(clr_paths.primary_config(ToolId::ClaudeCode)).unwrap();
        assert!(!cc_disk.contains("sk-cc-clear"), "Claude resurrected api_key:\n{cc_disk}");
        assert!(
            !cc_disk.contains("CLAUDE_CODE_SUBAGENT_MODEL"),
            "Claude resurrected subagent_model:\n{cc_disk}"
        );
        assert!(!cc_disk.contains("USER_AGENT"), "Claude resurrected USER_AGENT:\n{cc_disk}");

        // Pi clear api_key -> must not resurrect from _auth.key
        let mut pi_d = ProviderDialogDraft::for_new(ToolId::Pi);
        pi_d.name = "ClearPi".into();
        pi_d.pi_provider_key = "clearpi".into();
        pi_d.base_url = "https://clear-pi.example/v1".into();
        pi_d.api_key = "sk-pi-clear".into();
        let mut pm = PiModelDraft::new_default(ToolId::Pi);
        pm.id = "m1".into();
        pi_d.pi_models = vec![pm];
        let (ps, pmeta) = pi_d.into_settings_and_meta().unwrap();
        let mut pi_rec = ProviderRecord::new("ClearPi", "custom");
        pi_rec.id = "pi:clearpi".into();
        pi_rec.set_settings(&ps);
        pi_rec.set_meta(&pmeta);
        pi_runtime::set_provider_enabled(&clr_paths, &pi_rec, true).unwrap();

        let mut pi_edit = ProviderDialogDraft::from_record(ToolId::Pi, &pi_rec);
        pi_edit.api_key.clear();
        let (ps2, _) = pi_edit.into_settings_and_meta().unwrap();
        pi_rec.set_settings(&ps2);
        pi_runtime::set_provider_enabled(&clr_paths, &pi_rec, true).unwrap();
        let pi_models =
            std::fs::read_to_string(clr_paths.tool_root(ToolId::Pi).join("models.json")).unwrap();
        let pi_auth =
            std::fs::read_to_string(clr_paths.tool_root(ToolId::Pi).join("auth.json")).unwrap_or_default();
        assert!(!pi_models.contains("sk-pi-clear"), "Pi models.json resurrected apiKey");
        assert!(!pi_auth.contains("sk-pi-clear"), "Pi auth.json resurrected apiKey");

        let _ = std::fs::remove_dir_all(&clr_root);
    }

    // --- D. Interleaved MCP sync + Provider apply coexistence ---
    {
        let (mcp_root, mcp_paths) = make_temp_paths("mcp-coexist");
        let srv = McpServer::new(
            "coexist-fs",
            McpServerType::Stdio,
            json!({ "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "."] }),
        );

        // Codex: provider A -> MCP -> provider B -> GW Single -> GW Aggregate -> Restore Direct
        let codex_home = mcp_paths.tool_root(ToolId::Codex);
        std::fs::create_dir_all(&codex_home).unwrap();
        std::fs::write(
            codex_home.join("config.toml"),
            "[projects.'c:\\repo']\ntrust_level = \"trusted\"\n",
        )
        .unwrap();
        let mut p_a = ProviderRecord::new("Alpha", "custom");
        p_a.id = "mcp-codex-a".into();
        let mut da = ProviderDialogDraft::for_new(ToolId::Codex);
        da.name = "Alpha".into();
        da.base_url = "https://alpha.example/v1".into();
        da.api_key = "sk-a".into();
        da.model = "gpt-5.4".into();
        let (sa, ma) = da.into_settings_and_meta().unwrap();
        p_a.set_settings(&sa);
        p_a.set_meta(&ma);
        apply_via_adapter(&mcp_paths, ToolId::Codex, &p_a);
        mcp::sync_server_to_tool(&mcp_paths, &srv, ToolId::Codex).unwrap();
        assert_codex_cli_ok("mcp-codex-after-sync", &codex_home);

        let mut p_b = ProviderRecord::new("Beta", "custom");
        p_b.id = "mcp-codex-b".into();
        let mut db = ProviderDialogDraft::for_new(ToolId::Codex);
        db.name = "Beta".into();
        db.base_url = "https://beta.example/v1".into();
        db.api_key = "sk-b".into();
        db.model = "gpt-5.4".into();
        let (sb, mb) = db.into_settings_and_meta().unwrap();
        p_b.set_settings(&sb);
        p_b.set_meta(&mb);
        apply_via_adapter(&mcp_paths, ToolId::Codex, &p_b);

        let mut sh = StoreHandle::open(&mcp_paths).unwrap();
        sh.update(|s| {
            s.tool_mut(ToolId::Codex).providers = vec![p_a.clone(), p_b.clone()];
        })
        .unwrap();
        gateway::engage_cli_proxy(
            &mcp_paths,
            GatewayCliKey::Codex,
            15721,
            GatewayProxyMode::Single,
            Some(p_b.id.clone()),
            Some(p_b.name.clone()),
        )
        .unwrap();
        assert_codex_cli_ok("mcp-codex-gw-single", &codex_home);
        gateway::engage_cli_proxy(
            &mcp_paths,
            GatewayCliKey::Codex,
            15721,
            GatewayProxyMode::Aggregate,
            Some(p_b.id.clone()),
            Some(p_b.name.clone()),
        )
        .unwrap();
        assert_codex_cli_ok("mcp-codex-gw-aggregate", &codex_home);
        gateway::restore_cli_direct(&mcp_paths, GatewayCliKey::Codex).unwrap();
        let final_toml = std::fs::read_to_string(codex_home.join("config.toml")).unwrap();
        assert!(final_toml.contains("[mcp_servers.coexist-fs]"), "Codex MCP lost:\n{final_toml}");
        assert!(final_toml.contains("[projects.'c:\\repo']"), "Codex projects lost:\n{final_toml}");
        assert_codex_cli_ok("mcp-codex-restored", &codex_home);

        // OpenCode: JSONC comments + V2 providers + MCP + 2 providers
        let oc_dir = mcp_paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&oc_dir).unwrap();
        std::fs::write(
            oc_dir.join("opencode.jsonc"),
            "{\n  // comment\n  \"providers\": { \"v2keep\": { \"package\": \"@ai-sdk/openai\" } },\n  \"provider\": {},\n}\n",
        )
        .unwrap();
        let mut oc_p1 = ProviderRecord::new("OC1", "custom");
        oc_p1.id = "opencode:oc1".into();
        oc_p1.set_settings(&json!({ "_providerKey": "oc1", "options": { "baseURL": "https://oc1.example" }, "models": { "m1": { "name": "M1" } } }));
        adapters::opencode::set_provider_enabled(&mcp_paths, &oc_p1, true).unwrap();
        mcp::sync_server_to_tool(&mcp_paths, &srv, ToolId::OpenCode).unwrap();
        let mut oc_p2 = ProviderRecord::new("OC2", "custom");
        oc_p2.id = "opencode:oc2".into();
        oc_p2.set_settings(&json!({ "_providerKey": "oc2", "options": { "baseURL": "https://oc2.example" }, "models": { "m2": { "name": "M2" } } }));
        adapters::opencode::set_provider_enabled(&mcp_paths, &oc_p2, true).unwrap();
        let oc_after: Value =
            serde_json::from_str(&std::fs::read_to_string(oc_dir.join("opencode.jsonc")).unwrap())
                .unwrap();
        assert!(oc_after["providers"].get("v2keep").is_some());
        assert!(oc_after["provider"].get("oc1").is_some());
        assert!(oc_after["provider"].get("oc2").is_some());
        let has_mcp = oc_after.get("mcp").and_then(|m| {
            m.get("coexist-fs")
                .or_else(|| m.get("servers").and_then(|s| s.get("coexist-fs")))
        });
        assert!(has_mcp.is_some(), "OpenCode MCP lost: {oc_after}");

        // Grok: user-local + MCP + provider switch
        let grok_cfg = mcp_paths.primary_config(ToolId::Grok);
        std::fs::create_dir_all(grok_cfg.parent().unwrap()).unwrap();
        std::fs::write(&grok_cfg, "[model.user-local]\nbase_url = \"http://127.0.0.1:8888\"\n").unwrap();
        let mut gr1 = ProviderRecord::new("G1", "custom");
        gr1.set_settings(&json!({ "model": "g1", "base_url": "https://g1.example/v1", "api_key": "gk1" }));
        apply_via_adapter(&mcp_paths, ToolId::Grok, &gr1);
        mcp::sync_server_to_tool(&mcp_paths, &srv, ToolId::Grok).unwrap();
        let mut gr2 = ProviderRecord::new("G2", "custom");
        gr2.set_settings(&json!({ "model": "g2", "base_url": "https://g2.example/v1", "api_key": "gk2" }));
        apply_via_adapter(&mcp_paths, ToolId::Grok, &gr2);
        let grok_after = std::fs::read_to_string(&grok_cfg).unwrap();
        assert!(grok_after.contains("[model.user-local]"), "Grok user-local lost");
        assert!(grok_after.contains("coexist-fs"), "Grok MCP lost:\n{grok_after}");

        // Kimi: managed OAuth + MCP json + provider switch
        let kimi_cfg = mcp_paths.primary_config(ToolId::Kimi);
        std::fs::create_dir_all(kimi_cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &kimi_cfg,
            "[providers.\"managed:kimi-code\"]\ntype = \"kimi\"\noauth = { access_token = \"tok\" }\n",
        )
        .unwrap();
        let mut km1 = ProviderRecord::new("K1", "custom");
        km1.set_settings(&json!({ "model": "k1", "base_url": "https://k1.example/v1", "api_key": "kk1" }));
        apply_via_adapter(&mcp_paths, ToolId::Kimi, &km1);
        mcp::sync_server_to_tool(&mcp_paths, &srv, ToolId::Kimi).unwrap();
        let mut km2 = ProviderRecord::new("K2", "custom");
        km2.set_settings(&json!({ "model": "k2", "base_url": "https://k2.example/v1", "api_key": "kk2" }));
        apply_via_adapter(&mcp_paths, ToolId::Kimi, &km2);
        let kimi_after = std::fs::read_to_string(&kimi_cfg).unwrap();
        assert!(kimi_after.contains("managed:kimi-code"), "Kimi OAuth lost");
        assert!(
            mcp_paths.tool_root(ToolId::Kimi).join("mcp.json").exists(),
            "Kimi mcp.json lost"
        );

        // Hermes: MCP + provider enable/disable
        let h = HermesRuntimePaths::from_paths(&mcp_paths);
        let mut hp = ProviderRecord::new("HP", "custom");
        hp.id = "hermes:hp".into();
        hp.set_settings(&json!({ "_providerKey": "hp", "base_url": "https://hp.example/v1", "api_key": "hk", "models": [{ "id": "hm" }] }));
        hermes::set_provider_enabled(&h, &hp, true).unwrap();
        mcp::sync_server_to_tool(&mcp_paths, &srv, ToolId::Hermes).unwrap();
        hermes::set_provider_enabled(&h, &hp, false).unwrap();
        let h_after = std::fs::read_to_string(&h.config).unwrap();
        assert!(h_after.contains("coexist-fs"), "Hermes MCP lost:\n{h_after}");

        let _ = std::fs::remove_dir_all(&mcp_root);
    }

    // --- E. Backup/restore & cc_switch_import additive non-clamping ---
    {
        let (bk_root, bk_paths) = make_temp_paths("backup-cc");
        let settings = AppSettings::default();
        let mut store = Store::default();
        let mut rows = Vec::new();
        for tool_key in ["pi", "opencode", "openclaw", "mcode", "hermes", "dsh"] {
            for n in 1..=2 {
                rows.push(CcSwitchProviderRow {
                    id: format!("{tool_key}-p{n}"),
                    app_type: tool_key.into(),
                    name: format!("{tool_key} P{n}"),
                    settings_config: Some(
                        json!({ "_providerKey": format!("p{n}"), "base_url": format!("https://{tool_key}{n}.example/v1") }).to_string(),
                    ),
                    website_url: None,
                    category: Some("custom".into()),
                    notes: None,
                    meta: None,
                    is_current: Some(1),
                });
            }
        }
        let report = cc_switch_import::apply_cc_switch_providers(&mut store, rows);
        assert_eq!(report.imported_count, 12);
        for tool in [
            ToolId::Pi,
            ToolId::OpenCode,
            ToolId::OpenClaw,
            ToolId::Mcode,
            ToolId::Hermes,
            ToolId::Dsh,
        ] {
            let applied = store.tool(tool).providers.iter().filter(|p| p.is_applied).count();
            assert_eq!(applied, 2, "cc_switch_import clamped additive tool {tool:?} to {applied}");
        }

        let mut sh = StoreHandle::open(&bk_paths).unwrap();
        sh.update(|s| *s = store.clone()).unwrap();
        let codex_cfg = bk_paths.primary_config(ToolId::Codex);
        std::fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
        std::fs::write(&codex_cfg, "model = \"original-model\"\n").unwrap();

        let archive = bk_root.join("backup.zip");
        backup::create_backup(&bk_paths, &settings, &archive).unwrap();
        std::fs::write(&codex_cfg, "model = \"corrupted\"\n").unwrap();
        backup::restore_backup(&bk_paths, &archive, false).unwrap();
        let restored = std::fs::read_to_string(&codex_cfg).unwrap();
        assert_eq!(restored, "model = \"original-model\"\n");

        let _ = std::fs::remove_dir_all(&bk_root);
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[derive(Debug, Clone)]
struct CapturedReq {
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

struct MockUpstream {
    port: u16,
    stop: Arc<AtomicBool>,
    captured: Arc<Mutex<Vec<CapturedReq>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockUpstream {
    fn start(status: u16, resp_json: Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let stop_c = Arc::clone(&stop);
        let cap_c = Arc::clone(&captured);
        let body_str = resp_json.to_string();

        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                        if let Some(req) = read_http_request(&mut stream) {
                            cap_c.lock().unwrap().push(req);
                            let resp = format!(
                                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body_str.len(),
                                body_str
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.flush();
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            port,
            stop,
            captured,
            handle: Some(handle),
        }
    }

    fn url(&self, suffix: &str) -> String {
        format!("http://127.0.0.1:{}{suffix}", self.port)
    }

    fn take(&self) -> Vec<CapturedReq> {
        std::mem::take(&mut *self.captured.lock().unwrap())
    }
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<CapturedReq> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&data[..header_end]).into_owned();
    let mut lines = head.lines();
    let req_line = lines.next()?;
    let path = req_line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vt = v.trim().to_string();
            if kl == "content-length" {
                content_len = vt.parse().unwrap_or(0);
            }
            headers.insert(kl, vt);
        }
    }
    let mut body = data[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(content_len);
    Some(CapturedReq {
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn post_json(port: u16, path: &str, headers: &[(&str, &str)], body: &Value) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect gateway");
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body_str = body.to_string();
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body_str.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(&body_str);
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, resp_body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, resp_body.to_string())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[test]
fn suite3_live_gateway_http_proxy_end_to_end() {
    let (root, paths) = make_temp_paths("live-gw");
    let mock_a = MockUpstream::start(
        200,
        json!({
            "id": "msg_a",
            "type": "message",
            "role": "assistant",
            "model": "claude-sonnet-5",
            "content": [{ "type": "text", "text": "from-mock-a" }],
            "usage": { "input_tokens": 10, "output_tokens": 5 }
        }),
    );
    let mock_b = MockUpstream::start(
        200,
        json!({
            "id": "chatcmpl_b",
            "object": "chat.completion",
            "model": "deepseek-chat",
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": "from-mock-b" }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 8, "completion_tokens": 4, "total_tokens": 12 }
        }),
    );
    let mock_503 = MockUpstream::start(503, json!({ "error": "overloaded" }));

    let gw_port = free_port();
    let mut gw_settings = GatewaySettings::default();
    gw_settings.port = gw_port;
    gw_settings.port_auto_select = true;
    gw_settings.failover_enabled = true;
    gw_settings.save(&paths).unwrap();
    let handle = GatewayServer::start_sync(paths.clone(), gw_settings.clone()).unwrap();
    let port = handle.status().port;

    // --- Scenario 1: Claude x-api-key vs Bearer, [1M] strip, custom_headers, custom_user_agent ---
    let mut cc_x = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
    cc_x.name = "CC-XApiKey".into();
    cc_x.claude_api_key_field = "ANTHROPIC_API_KEY".into();
    cc_x.base_url = mock_a.url("");
    cc_x.api_key = "sk-go-123".into();
    cc_x.sonnet_model = "claude-sonnet-5".into();
    cc_x.sonnet_1m = true;
    cc_x.custom_user_agent = "custom-ua/9.9".into();
    cc_x.custom_headers_list = vec![CustomHeaderDraft {
        key: "X-Custom-Test".into(),
        value: "yes".into(),
    }];
    let (s_x, m_x) = cc_x.into_settings_and_meta().unwrap();
    let mut rec_x = ProviderRecord::new("CC-XApiKey", "custom");
    rec_x.id = "cc-x".into();
    rec_x.is_applied = true;
    rec_x.set_settings(&s_x);
    rec_x.set_meta(&m_x);

    let mut cc_b = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
    cc_b.name = "CC-Bearer".into();
    cc_b.base_url = mock_a.url("");
    cc_b.api_key = "sk-bearer-456".into();
    let (s_b, m_b) = cc_b.into_settings_and_meta().unwrap();
    let mut rec_b = ProviderRecord::new("CC-Bearer", "custom");
    rec_b.id = "cc-b".into();
    rec_b.set_settings(&s_b);
    rec_b.set_meta(&m_b);

    let mut sh = StoreHandle::open(&paths).unwrap();
    sh.update(|s| {
        s.tool_mut(ToolId::ClaudeCode).providers = vec![rec_x.clone(), rec_b.clone()];
    })
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Claude,
        port,
        GatewayProxyMode::Single,
        Some(rec_x.id.clone()),
        Some(rec_x.name.clone()),
    )
    .unwrap();

    let (st1, _) = post_json(
        port,
        "/anthropic/v1/messages",
        &[("user-agent", "client-ua/1.0"), ("x-api-key", "aitoolplus-gateway")],
        &json!({ "model": "claude-sonnet-5[1M]", "max_tokens": 32, "messages": [{ "role": "user", "content": "hi" }] }),
    );
    assert_eq!(st1, 200);
    let cap1 = mock_a.take();
    assert_eq!(cap1.len(), 1);
    assert_eq!(cap1[0].headers.get("x-api-key").map(String::as_str), Some("sk-go-123"));
    assert!(!cap1[0].headers.contains_key("authorization"));
    assert_eq!(cap1[0].headers.get("x-custom-test").map(String::as_str), Some("yes"));
    assert_eq!(cap1[0].headers.get("user-agent").map(String::as_str), Some("custom-ua/9.9"));
    let body1: Value = serde_json::from_str(&cap1[0].body).unwrap();
    assert_eq!(body1["model"], "claude-sonnet-5");

    // Switch primary to Bearer provider
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Claude,
        port,
        GatewayProxyMode::Single,
        Some(rec_b.id.clone()),
        Some(rec_b.name.clone()),
    )
    .unwrap();
    let (st2, _) = post_json(
        port,
        "/anthropic/v1/messages",
        &[("authorization", "Bearer aitoolplus-gateway")],
        &json!({ "model": "claude-sonnet-5", "max_tokens": 32, "messages": [{ "role": "user", "content": "hi" }] }),
    );
    assert_eq!(st2, 200);
    let cap2 = mock_a.take();
    assert_eq!(
        cap2[0].headers.get("authorization").map(String::as_str),
        Some("Bearer sk-bearer-456")
    );
    assert!(!cap2[0].headers.contains_key("x-api-key"));
    gateway::restore_cli_direct(&paths, GatewayCliKey::Claude).unwrap();

    // --- Scenario 2: Codex Native Responses (/openai/v1/responses) ---
    let mut cx_nat = ProviderDialogDraft::for_new(ToolId::Codex);
    cx_nat.name = "NativeCodex".into();
    cx_nat.base_url = mock_a.url("/v1");
    cx_nat.api_key = "sk-codex-nat".into();
    cx_nat.model = "gpt-5.4".into();
    cx_nat.codex_wire_api = "responses".into();
    let (scn, mcn) = cx_nat.into_settings_and_meta().unwrap();
    let mut rec_cn = ProviderRecord::new("NativeCodex", "custom");
    rec_cn.id = "cx-nat".into();
    rec_cn.is_applied = true;
    rec_cn.set_settings(&scn);
    rec_cn.set_meta(&mcn);
    sh.update(|s| {
        s.tool_mut(ToolId::Codex).providers = vec![rec_cn.clone()];
    })
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        port,
        GatewayProxyMode::Single,
        Some(rec_cn.id.clone()),
        Some(rec_cn.name.clone()),
    )
    .unwrap();
    let (st3, _) = post_json(
        port,
        "/openai/v1/responses",
        &[],
        &json!({ "model": "gpt-5.4", "input": "ping" }),
    );
    assert_eq!(st3, 200);
    let cap3 = mock_a.take();
    assert_eq!(cap3[0].path, "/v1/responses");
    assert_eq!(
        cap3[0].headers.get("authorization").map(String::as_str),
        Some("Bearer sk-codex-nat")
    );

    // --- Scenario 3: Codex Chat Protocol Translation (DeepSeek preset -> /v1/chat/completions) ---
    let ds_preset_idx = presets::presets_for(ToolId::Codex)
        .iter()
        .position(|p| p.name == "DeepSeek")
        .unwrap();
    let ds_preset = presets::presets_for(ToolId::Codex)[ds_preset_idx].clone();
    let mut cx_ds = ProviderDialogDraft::for_new(ToolId::Codex);
    cx_ds.apply_preset(ds_preset_idx, &ds_preset);
    cx_ds.base_url = mock_b.url("/v1");
    cx_ds.api_key = "sk-ds-chat".into();
    cx_ds.model = "deepseek-chat".into();
    let (sds, mds) = cx_ds.into_settings_and_meta().unwrap();
    let mut rec_ds = ProviderRecord::new("DeepSeek", "custom");
    rec_ds.id = "cx-ds".into();
    rec_ds.is_applied = true;
    rec_ds.set_settings(&sds);
    rec_ds.set_meta(&mds);
    let ds_target = GatewayRouteTarget::from_provider(&rec_ds, GatewayCliKey::Codex).unwrap();
    assert_eq!(ds_target.target_protocol, AiProtocol::OpenAiChat);
    assert_eq!(ds_target.default_model.as_deref(), Some("deepseek-chat"));

    sh.update(|s| {
        s.tool_mut(ToolId::Codex).providers = vec![rec_ds.clone()];
    })
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        port,
        GatewayProxyMode::Single,
        Some(rec_ds.id.clone()),
        Some(rec_ds.name.clone()),
    )
    .unwrap();
    let (st4, resp4) = post_json(
        port,
        "/openai/v1/responses",
        &[],
        &json!({ "model": "deepseek-chat", "input": [{ "role": "user", "content": "hi" }] }),
    );
    assert_eq!(st4, 200, "resp4={resp4}");
    let cap4 = mock_b.take();
    assert_eq!(cap4[0].path, "/v1/chat/completions");
    let body4: Value = serde_json::from_str(&cap4[0].body).unwrap();
    assert_eq!(body4["model"], "deepseek-chat");
    let out4: Value = serde_json::from_str(&resp4).unwrap();
    assert_eq!(out4["object"], "response");

    // --- Scenario 4: Codex Aggregate colliding Chinese names + inverted failover_priorities ---
    let mut z1 = rec_cn.clone();
    z1.id = "zh-1".into();
    z1.name = "中转一".into();
    z1.sort_index = 0;
    z1.is_applied = false;
    z1.set_settings(&json!({
        "auth": { "OPENAI_API_KEY": "sk-zh-1" },
        "config": format!("model_provider = \"custom\"\nmodel = \"m-alpha\"\n[model_providers.custom]\nname = \"中转一\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n", mock_a.url("/v1"))
    }));

    let mut z2 = rec_cn.clone();
    z2.id = "zh-2".into();
    z2.name = "中转二".into();
    z2.sort_index = 1;
    z2.is_applied = false;
    z2.set_settings(&json!({
        "auth": { "OPENAI_API_KEY": "sk-zh-2" },
        "config": format!("model_provider = \"custom\"\nmodel = \"m-beta\"\n[model_providers.custom]\nname = \"中转二\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n", mock_b.url("/v1"))
    }));
    let mut z2_meta = z2.parsed_meta();
    z2_meta.api_format = Some("openai_responses".into());
    z2.set_meta(&z2_meta);

    // Intentionally invert failover_priorities relative to sort_index!
    gw_settings
        .failover_priorities
        .insert("codex".into(), vec!["zh-2".into(), "zh-1".into()]);
    gw_settings.save(&paths).unwrap();
    sh.update(|s| {
        s.tool_mut(ToolId::Codex).providers = vec![z1.clone(), z2.clone()];
    })
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        port,
        GatewayProxyMode::Aggregate,
        None,
        None,
    )
    .unwrap();
    let codex_home = paths.tool_root(ToolId::Codex);
    assert_codex_cli_ok("gw-aggregate-colliding-zh", &codex_home);

    let catalog: Value = serde_json::from_str(
        &std::fs::read_to_string(codex_home.join(AI_TOOLBOX_CODEX_MODEL_CATALOG_FILENAME)).unwrap(),
    )
    .unwrap();
    let models = catalog["models"].as_array().unwrap();
    let slug_1 = models
        .iter()
        .find(|m| m["display_name"].as_str().unwrap_or("").starts_with("中转一"))
        .unwrap()["slug"]
        .as_str()
        .unwrap()
        .to_string();
    let slug_2 = models
        .iter()
        .find(|m| m["display_name"].as_str().unwrap_or("").starts_with("中转二"))
        .unwrap()["slug"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(slug_1, slug_2);

    let (st_a, _) = post_json(port, "/openai/v1/responses", &[], &json!({ "model": slug_1, "input": "a" }));
    assert_eq!(st_a, 200);
    let cap_a = mock_a.take();
    assert_eq!(cap_a.len(), 1, "slug_1 '{slug_1}' did not route to Mock A!");
    assert_eq!(serde_json::from_str::<Value>(&cap_a[0].body).unwrap()["model"], "m-alpha");

    let (st_b, _) = post_json(port, "/openai/v1/responses", &[], &json!({ "model": slug_2, "input": "b" }));
    assert_eq!(st_b, 200);
    let cap_b = mock_b.take();
    assert_eq!(cap_b.len(), 1, "slug_2 '{slug_2}' did not route to Mock B!");
    assert_eq!(serde_json::from_str::<Value>(&cap_b[0].body).unwrap()["model"], "m-beta");

    // Aggregate -> Single must remove model_catalog_json even though it's an absolute path!
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        port,
        GatewayProxyMode::Single,
        Some("zh-1".into()),
        Some("中转一".into()),
    )
    .unwrap();
    let single_toml = std::fs::read_to_string(codex_home.join("config.toml")).unwrap();
    assert!(
        !single_toml.contains("model_catalog_json"),
        "Aggregate->Single left model_catalog_json:\n{single_toml}"
    );
    assert_codex_cli_ok("gw-aggregate-to-single", &codex_home);

    // --- Scenario 5: Failover (503 -> 200) + Self-loop guard ---
    let mut p_503 = rec_cn.clone();
    p_503.id = "p-503".into();
    p_503.is_applied = true;
    p_503.set_settings(&json!({
        "auth": { "OPENAI_API_KEY": "sk-503" },
        "config": format!("model_provider = \"custom\"\n[model_providers.custom]\nname = \"Bad\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n", mock_503.url("/v1"))
    }));
    let mut p_ok = rec_cn.clone();
    p_ok.id = "p-ok".into();
    p_ok.is_applied = false;
    p_ok.set_settings(&json!({
        "auth": { "OPENAI_API_KEY": "sk-ok" },
        "config": format!("model_provider = \"custom\"\n[model_providers.custom]\nname = \"Good\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n", mock_a.url("/v1"))
    }));
    gw_settings.failover_priorities.clear();
    gw_settings.failover_enabled = true;
    gw_settings.save(&paths).unwrap();
    sh.update(|s| {
        s.tool_mut(ToolId::Codex).providers = vec![p_503, p_ok];
    })
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        port,
        GatewayProxyMode::Failover,
        Some("p-503".into()),
        Some("Bad".into()),
    )
    .unwrap();
    let (st_fo, _) = post_json(port, "/openai/v1/responses", &[], &json!({ "model": "gpt-5.4", "input": "fo" }));
    assert_eq!(st_fo, 200);
    assert_eq!(mock_503.take().len(), 1);
    assert_eq!(mock_a.take().len(), 1);

    // Self-loop guard with failover disabled
    let mut p_loop = rec_cn.clone();
    p_loop.id = "p-loop".into();
    p_loop.is_applied = true;
    p_loop.set_settings(&json!({
        "auth": { "OPENAI_API_KEY": "sk-loop" },
        "config": format!("model_provider = \"custom\"\n[model_providers.custom]\nname = \"Loop\"\nbase_url = \"http://127.0.0.1:{port}/openai/v1\"\nwire_api = \"responses\"\n")
    }));
    gw_settings.failover_enabled = false;
    gw_settings.save(&paths).unwrap();
    sh.update(|s| {
        s.tool_mut(ToolId::Codex).providers = vec![p_loop];
    })
    .unwrap();
    gateway::engage_cli_proxy(
        &paths,
        GatewayCliKey::Codex,
        port,
        GatewayProxyMode::Single,
        Some("p-loop".into()),
        Some("Loop".into()),
    )
    .unwrap();
    let (st_loop, body_loop) = post_json(port, "/openai/v1/responses", &[], &json!({ "model": "gpt-5.4", "input": "loop" }));
    assert!(st_loop >= 400, "expected self-loop error, got {st_loop}: {body_loop}");

    gateway::restore_cli_direct(&paths, GatewayCliKey::Codex).unwrap();
    handle.stop();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn suite4_real_claude_offline_probe() {
    let Some(bin) = find_exe("claude") else {
        eprintln!("[skip:claude] claude binary not found");
        return;
    };
    let (root, paths) = make_temp_paths("claude-cli");
    let mut draft = ProviderDialogDraft::for_new(ToolId::ClaudeCode);
    draft.name = "ProbeCC".into();
    draft.base_url = "https://probe.example".into();
    draft.api_key = "sk-probe".into();
    let (s, m) = draft.into_settings_and_meta().unwrap();
    let mut rec = ProviderRecord::new("ProbeCC", "custom");
    rec.set_settings(&s);
    rec.set_meta(&m);
    apply_via_adapter(&paths, ToolId::ClaudeCode, &rec);

    let cc_dir = paths.tool_root(ToolId::ClaudeCode);
    let out = run_cli(&bin, &["--version"], &[("CLAUDE_CONFIG_DIR", &cc_dir)]);
    assert!(
        out.status.success(),
        "real claude --version failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    eprintln!("[ok:claude] {}", String::from_utf8_lossy(&out.stdout).trim());
    let _ = std::fs::remove_dir_all(&root);
}

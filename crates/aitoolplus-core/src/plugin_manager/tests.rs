use std::collections::{BTreeMap, HashSet};

use super::apps_cli::{
    codex_set_enabled, grok_update_changed, parse_claude_marketplaces, parse_claude_plugins,
    parse_codex_marketplaces, parse_codex_plugins, parse_grok_marketplaces, parse_grok_plugins,
    parse_mcode_plugins, parse_openclaw_catalog, parse_openclaw_installed,
};
use super::apps_http::{
    agy_update_with, merge_agy_catalog_results, name_from_source, parse_agy_installed,
    parse_agy_marketplace, parse_pi_list_output, parse_pi_npm_catalog, pi_can_pass_to_cli,
    pi_set_enabled, pi_update_changed,
};
use super::runner::{
    agy_gemini_root, app_config_dir, failure_detail, parse_json_payload, strip_ansi,
    validate_marketplace_source,
};
use super::{
    ERR_UPDATE_NEEDS_REINSTALL, ERR_UPDATE_UNSUPPORTED_SOURCE, PluginActionOutcome, PluginApp,
    PluginEntry, available_from_catalog, enrich_installed_from_catalog,
};
use crate::paths::Paths;

#[test]
fn parses_real_claude_codex_grok_fixtures() {
    let claude_json = serde_json::json!([{
        "id": "hello@ccs-test",
        "version": "0.1.0",
        "scope": "user",
        "enabled": false,
        "installPath": "C:\\nonexistent\\hello\\0.1.0"
    }]);
    let claude = parse_claude_plugins(&claude_json, true);
    assert_eq!(claude.len(), 1);
    assert_eq!(claude[0].id, "hello@ccs-test");
    assert_eq!(claude[0].marketplace, "ccs-test");
    assert!(claude[0].removable);

    let claude_proj = serde_json::json!([{
        "id": "local-only@ccs-test",
        "scope": "project",
        "projectPath": "D:\\repo",
        "enabled": true
    }]);
    let cp = parse_claude_plugins(&claude_proj, true);
    assert!(!cp[0].manageable);
    assert!(!cp[0].removable);
    assert_eq!(cp[0].project_path.as_deref(), Some("D:\\repo"));

    let claude_mkts = parse_claude_marketplaces(&serde_json::json!([
        {"name": "ccs-test", "source": "directory", "installLocation": "C:\\fixture\\mkt"},
        {"name": "anthropic-agent-skills", "source": "github", "repo": "anthropics/skills", "installLocation": "C:\\Users\\me\\.claude\\plugins\\marketplaces\\anthropic-agent-skills"}
    ]));
    assert_eq!(claude_mkts[0].source, "C:\\fixture\\mkt");
    assert_eq!(claude_mkts[1].source, "anthropics/skills");

    let codex_json = serde_json::json!({
        "installed": [{
            "pluginId": "hello@ccs-test",
            "name": "hello",
            "marketplaceName": "ccs-test",
            "version": "0.1.0",
            "installed": true,
            "enabled": false,
            "installPolicy": "AVAILABLE"
        }],
        "available": [{
            "pluginId": "locked@openai-curated",
            "name": "locked",
            "marketplaceName": "openai-curated",
            "installPolicy": "NOT_AVAILABLE"
        }]
    });
    let codex_inst = parse_codex_plugins(&codex_json, "installed", true);
    assert_eq!(codex_inst.len(), 1);
    let codex_avail = parse_codex_plugins(&codex_json, "available", false);
    assert!(!codex_avail[0].installable);

    let mut configured = BTreeMap::new();
    configured.insert("user-mkt".into(), ("git".into(), "owner/repo".into()));
    let codex_mkts = parse_codex_marketplaces(
        &serde_json::json!({"marketplaces": [
            {"name": "openai-curated", "root": "C:\\builtin"},
            {"name": "user-mkt", "root": "C:\\user"}
        ]}),
        &configured,
    );
    assert!(!codex_mkts[0].removable);
    assert!(codex_mkts[1].removable);

    let grok_json = serde_json::json!([
        {"status": "installed", "name": "hello", "marketplace": "gmkt", "version": "0.1.0", "skill_count": 2, "has_mcp": true},
        {"status": "available", "name": "other", "marketplace": "gmkt", "description": "desc"}
    ]);
    let mut dis = HashSet::new();
    dis.insert("hello".to_string());
    let g_inst = parse_grok_plugins(&grok_json, true, &HashSet::new(), &dis);
    assert_eq!(g_inst.len(), 1);
    assert_eq!(g_inst[0].id, "hello");
    assert!(!g_inst[0].enabled);
    assert!(g_inst[0].capabilities.contains(&"skills".to_string()));
    assert!(g_inst[0].capabilities.contains(&"mcp".to_string()));
    let g_avail = parse_grok_plugins(&grok_json, false, &HashSet::new(), &dis);
    assert_eq!(g_avail.len(), 1);
    assert_eq!(g_avail[0].id, "other");

    let g_mkts = parse_grok_marketplaces(&serde_json::json!([
        {"name": "gmkt", "kind": "local", "source": {"path": "C:\\fixture\\gmkt"}},
        {"name": "gitmkt", "kind": "git", "source": {"git": "git@github.com:o/r.git"}}
    ]));
    assert_eq!(g_mkts[0].source, "C:\\fixture\\gmkt");
    assert_eq!(g_mkts[1].source, "git@github.com:o/r.git");
    assert!(!grok_update_changed("c--mkt-plugins-hello: updated (0.1.0 -> 0.1.0)\n"));
    assert!(grok_update_changed("c--mkt-plugins-hello: updated (0.1.0 -> 0.2.0)\n"));
}

#[test]
fn parses_mcode_openclaw_pi_and_agy_with_cross_id_alignment() {
    let mcode = parse_mcode_plugins(
        &serde_json::json!({"available": [
            {"id": "already@official", "installed": true},
            {"id": "alpha@official", "displayName": "Alpha", "version": "1.2", "capabilities": {"appCount": 1, "mcpServerCount": 2, "skillCount": 3}}
        ]}),
        "available",
        false,
    );
    assert_eq!(mcode.len(), 1);
    assert_eq!(mcode[0].display_name.as_deref(), Some("Alpha"));
    assert_eq!(mcode[0].capabilities, vec!["skills", "mcp", "apps"]);

    let oc_inst = parse_openclaw_installed(&serde_json::json!({"plugins": [
        {"id": "anthropic", "name": "Anthropic", "origin": "bundled", "enabled": true},
        {"id": "airtable", "name": "airtable", "origin": "global", "enabled": true, "bundleCapabilities": ["mcpServers"]}
    ]}));
    assert!(!oc_inst[0].removable);
    assert_eq!(oc_inst[0].marketplace, "");
    assert_eq!(oc_inst[0].display_name.as_deref(), Some("Anthropic"));
    assert!(oc_inst[1].removable);
    assert_eq!(oc_inst[1].marketplace, "");
    assert_eq!(oc_inst[1].display_name, None);
    assert_eq!(oc_inst[1].capabilities, vec!["mcp"]);
    let oc_cat = parse_openclaw_catalog(&serde_json::json!({"entries": [
        {"label": "Airtable", "id": "@openclaw/airtable", "version": "1.0.1"},
        {"label": "AgentMail", "id": "@agentmail/agentmail", "version": "0.2.3"},
        {"label": "Plain", "id": "plain-plugin", "version": "1.0.0"}
    ]}));
    assert_eq!(oc_cat[2].installed_id, None);
    let oc_avail = available_from_catalog(&oc_cat, &oc_inst);
    assert_eq!(oc_avail.len(), 2);
    assert_eq!(oc_avail[0].id, "@agentmail/agentmail");

    let agy_inst = parse_agy_installed(&serde_json::json!([
        {"name": "gcalendar", "enabled": true, "version": "0.0.8", "source": "antigravity-plugins-official", "path": "C:\\home\\.gemini\\config\\plugins\\gcalendar"},
        {"name": "builtin-tool", "enabled": true, "version": "1.0.0", "source": "antigravity", "path": "C:\\app\\Builtin\\Plugins\\builtin-tool"},
        {"name": "agy-fast", "enabled": true, "version": "0.3.5", "rules": ["AGENTS.md"], "mcpServers": ["fast"], "hooks": ["agy-fast-snapshot"], "path": "C:\\home\\.gemini\\config\\plugins\\agy-fast"},
        {"name": "ponytail", "enabled": true, "version": "4.9.0", "source": "antigravity", "skills": ["ponytail"], "path": "C:\\home\\.gemini\\config\\plugins\\ponytail"}
    ]));
    assert!(agy_inst[0].removable);
    assert!(!agy_inst[1].removable);
    assert_eq!(agy_inst[1].marketplace, "");
    assert_eq!(agy_inst[2].marketplace, "");
    assert!(agy_inst[2].removable);
    assert_eq!(agy_inst[2].capabilities, vec!["rules", "mcp", "hooks"]);
    assert_eq!(agy_inst[3].marketplace, "");
    assert!(agy_inst[3].removable);
    assert_eq!(agy_inst[3].capabilities, vec!["skills"]);
    let tmp_paths = Paths::new(std::path::PathBuf::from("C:\\u"), std::path::PathBuf::from("C:\\d"));
    assert_eq!(agy_gemini_root(&tmp_paths), std::path::PathBuf::from("C:\\u\\.gemini"));
    assert_eq!(
        app_config_dir(PluginApp::Antigravity, &tmp_paths),
        std::path::PathBuf::from("C:\\u\\.gemini\\antigravity-cli")
    );
    let agy_cat = parse_agy_marketplace(
        &serde_json::json!({"name": "antigravity-plugins-official", "plugins": [
            {"name": "gcalendar", "version": "0.0.8", "description": "Calendar sync"},
            {"name": "firebase", "version": "2.0.0", "description": "Firebase"}
        ]}),
        "fallback-mkt",
    );
    assert_eq!(agy_cat[0].marketplace, "antigravity-plugins-official");
    let agy_avail = available_from_catalog(&agy_cat, &agy_inst);
    assert_eq!(agy_avail.len(), 1);
    assert_eq!(agy_avail[0].id, "firebase@antigravity-plugins-official");
    let enriched = enrich_installed_from_catalog(&agy_inst, &agy_cat);
    assert_eq!(enriched[0].description.as_deref(), Some("Calendar sync"));

    // Empty success + error on the other catalog must surface the error
    assert_eq!(
        merge_agy_catalog_results(Ok(vec![]), Err("partners 503".into())).unwrap_err(),
        "partners 503"
    );
    // Renamed dir aligns catalog_id from plugin.json manifest
    let agy_tmp = tempfile::tempdir().unwrap();
    let renamed_dir = agy_tmp.path().join("renamed-plug");
    std::fs::create_dir_all(&renamed_dir).unwrap();
    std::fs::write(
        renamed_dir.join("plugin.json"),
        r#"{"name":"firebase","displayName":"Firebase","description":"From manifest","category":"Cloud"}"#,
    )
    .unwrap();
    let renamed = parse_agy_installed(&serde_json::json!([{
        "name": "renamed-plug",
        "enabled": true,
        "path": renamed_dir.to_string_lossy()
    }]));
    assert_eq!(renamed[0].catalog_id.as_deref(), Some("firebase"));
    assert_eq!(renamed[0].display_name.as_deref(), Some("Firebase"));
    assert_eq!(renamed[0].category.as_deref(), Some("Cloud"));
    // agy_update_with error paths
    let legacy = PluginEntry {
        id: "-1870732469773246571".into(),
        marketplace: "antigravity-plugins-official".into(),
        ..agy_inst[0].clone()
    };
    assert_eq!(
        agy_update_with(&legacy, |_, _| None, |_| Ok(PluginActionOutcome::changed()), |_| None)
            .unwrap_err(),
        ERR_UPDATE_NEEDS_REINSTALL
    );
    assert_eq!(
        agy_update_with(&agy_inst[3], |_, _| None, |_| Ok(PluginActionOutcome::changed()), |_| None)
            .unwrap_err(),
        ERR_UPDATE_UNSUPPORTED_SOURCE
    );

    // Pi strict output check (rejects pnpm's `pi` alias) + helpers
    assert!(parse_pi_list_output("Legend: production dependency\n0 packages").is_err());
    let pi_parsed = parse_pi_list_output(
        "User packages:\n  npm:@scope/pkg@1.0.0 (filtered)\n    C:\\pi\\pkg\nProject packages:\n  ./local",
    )
    .unwrap();
    assert_eq!(pi_parsed.len(), 1);
    assert_eq!(pi_parsed[0].0, "npm:@scope/pkg@1.0.0");
    assert_eq!(name_from_source("git:github.com/ZiChuanLan/pi-purge@ffafeb9"), "pi-purge");
    assert_eq!(name_from_source("npm:@scope/pkg@1.2.3"), "@scope/pkg");
    assert!(!pi_can_pass_to_cli("pi"));
    assert!(!pi_can_pass_to_cli("self"));
    assert!(!pi_can_pass_to_cli("--flag"));
    assert!(pi_can_pass_to_cli("npm:@scope/pkg"));
    assert!(pi_update_changed("\x1b[2mUpdating npm:tools...\x1b[0m\nUpdated\n"));
    assert!(!pi_update_changed("Updated npm:tools\n"));

    let pi_cat = parse_pi_npm_catalog(&serde_json::json!({
        "objects": [{"package": {"name": "pi-foo", "version": "0.5.0", "description": "Foo"}}]
    }));
    assert_eq!(pi_cat[0].id, "npm:pi-foo");
    assert_eq!(pi_cat[0].marketplace, "");
    assert_eq!(pi_cat[0].display_name, None);
}

#[test]
fn codex_and_pi_config_toggles_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));

    // Codex TOML toggle preserves unrelated sections
    let codex_cfg = paths.tool_root(crate::tools::ToolId::Codex).join("config.toml");
    std::fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
    std::fs::write(&codex_cfg, "model = \"gpt-5\"\n").unwrap();
    codex_set_enabled(&paths, "hello@mkt", false).unwrap();
    let saved = std::fs::read_to_string(&codex_cfg).unwrap();
    assert!(saved.contains("model = \"gpt-5\""));
    assert!(saved.contains("enabled = false"));
    assert!(!saved.contains("[features]"), "codex toggle must not inject [features]");

    // Pi settings.json toggle stashes & restores user filters cleanly and is idempotent
    let pi_cfg = paths.tool_root(crate::tools::ToolId::Pi).join("settings.json");
    std::fs::create_dir_all(pi_cfg.parent().unwrap()).unwrap();
    std::fs::write(
        &pi_cfg,
        serde_json::json!({
            "packages": [
                "npm:simple-pkg",
                {"source": "npm:filtered-pkg", "skills": ["a"]}
            ]
        })
        .to_string(),
    )
    .unwrap();
    pi_set_enabled(&paths, "npm:simple-pkg", false).unwrap();
    pi_set_enabled(&paths, "npm:filtered-pkg", false).unwrap();
    // Repeated disable must be a no-op and preserve `ccSwitchFilters`
    assert!(!pi_set_enabled(&paths, "npm:filtered-pkg", false).unwrap().changed);
    let mid: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&pi_cfg).unwrap()).unwrap();
    assert_eq!(mid["packages"][0]["skills"], serde_json::json!([]));
    assert_eq!(mid["packages"][1]["ccSwitchFilters"]["skills"], serde_json::json!(["a"]));

    pi_set_enabled(&paths, "npm:simple-pkg", true).unwrap();
    pi_set_enabled(&paths, "npm:filtered-pkg", true).unwrap();
    let restored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&pi_cfg).unwrap()).unwrap();
    assert_eq!(restored["packages"][0], serde_json::json!("npm:simple-pkg"));
    assert_eq!(restored["packages"][1]["skills"], serde_json::json!(["a"]));
    assert!(restored["packages"][1].get("ccSwitchFilters").is_none());
}

#[test]
fn runner_helpers_validate_and_parse_robustly() {
    assert!(validate_marketplace_source("xai-org/plugin-marketplace").is_ok());
    assert!(validate_marketplace_source("--evil").is_err());
    assert!(validate_marketplace_source("a b").is_err());
    assert_eq!(strip_ansi("\x1b[32mOK\x1b[0m"), "OK");
    assert_eq!(
        parse_json_payload("WARNING: noisy line\n{\"ok\":true}").unwrap()["ok"],
        serde_json::json!(true)
    );
    let long_bomb = format!("TypeError: boom\n{}", "x".repeat(5000));
    assert_eq!(failure_detail("", &long_bomb), "TypeError: boom");
    assert_eq!(PluginApp::ALL.len(), 7);
}

#[test]
fn kimi_plugins_reads_installed_json_and_dir_fallback() {
    use super::list_kimi_plugins_from_dir;

    let tmp = tempfile::tempdir().unwrap();
    let pdir = tmp.path().join("plugins");
    std::fs::create_dir_all(&pdir).unwrap();

    // 1. Array installed.json
    std::fs::write(
        pdir.join("installed.json"),
        serde_json::json!([
            {"name": "kimi-search", "version": "1.0.0", "description": "Web search", "enabled": true},
            {"id": "kimi-off", "status": "disabled"}
        ])
        .to_string(),
    )
    .unwrap();
    let arr_res = list_kimi_plugins_from_dir(&pdir);
    assert_eq!(arr_res.len(), 2);
    assert_eq!(arr_res[0].name, "kimi-off");
    assert_eq!(arr_res[0].enabled, Some(false));
    assert_eq!(arr_res[1].name, "kimi-search");
    assert_eq!(arr_res[1].version.as_deref(), Some("1.0.0"));

    // 2. Object map installed.json
    std::fs::write(
        pdir.join("installed.json"),
        serde_json::json!({
            "alpha": {"version": "0.2.0", "description": "Alpha plugin", "enabled": true}
        })
        .to_string(),
    )
    .unwrap();
    let map_res = list_kimi_plugins_from_dir(&pdir);
    assert_eq!(map_res.len(), 1);
    assert_eq!(map_res[0].name, "alpha");
    assert_eq!(map_res[0].description.as_deref(), Some("Alpha plugin"));

    // 3. Fallback managed/ directory scan
    std::fs::remove_file(pdir.join("installed.json")).unwrap();
    let managed = pdir.join("managed").join("kimi-helper");
    std::fs::create_dir_all(&managed).unwrap();
    std::fs::write(
        managed.join("plugin.json"),
        serde_json::json!({"version": "2.1.0", "description": "Helper"}).to_string(),
    )
    .unwrap();
    let dir_res = list_kimi_plugins_from_dir(&pdir);
    assert_eq!(dir_res.len(), 1);
    assert_eq!(dir_res[0].name, "kimi-helper");
    assert_eq!(dir_res[0].version.as_deref(), Some("2.1.0"));
    assert_eq!(dir_res[0].enabled, Some(true));
}

#[test]
#[ignore = "live read-only smoke test against real system CLIs"]
fn live_smoke_check_all_installed_agents() {
    use super::{
        ERR_CLI_NOT_INSTALLED, list_catalog, list_installed, list_marketplaces,
    };

    let paths = Paths::system();
    let mut installed_cli_count = 0usize;

    for &app in PluginApp::ALL {
        println!("\n=== {} ({}) ===", app.display_name(), app.cli_name());
        let located = crate::local_env::locate_cli_binary(app.cli_name());
        println!("  cli: {:?}", located);

        let inst_res = list_installed(app, &paths);
        if let Some(ref bin) = located {
            installed_cli_count += 1;
            let installed = inst_res
                .unwrap_or_else(|e| panic!("{} ({}) list_installed failed: {e}", app.display_name(), bin.display()));
            println!("  installed ({}):", installed.len());
            for p in &installed {
                println!(
                    "    - id={} name={} mkt={:?} ver={:?} en={} rem={} caps={:?} disp={:?}",
                    p.id, p.name, p.marketplace, p.version, p.enabled, p.removable, p.capabilities, p.display_name
                );
            }

            let catalog = list_catalog(app, &paths)
                .unwrap_or_else(|e| panic!("{} list_catalog failed: {e}", app.display_name()));
            let available = available_from_catalog(&catalog, &installed);
            let enriched = enrich_installed_from_catalog(&installed, &catalog);
            println!(
                "  catalog={} available={} enriched_with_desc={}",
                catalog.len(),
                available.len(),
                enriched.iter().filter(|p| p.description.is_some()).count()
            );
            for sample in available.iter().take(3) {
                println!(
                    "    * avail id={} name={} mkt={:?} ver={:?} inst_id={:?} disp={:?}",
                    sample.id, sample.name, sample.marketplace, sample.version, sample.installed_id, sample.display_name
                );
            }

            if app.features().marketplaces {
                let mkts = list_marketplaces(app, &paths)
                    .unwrap_or_else(|e| panic!("{} list_marketplaces failed: {e}", app.display_name()));
                println!("  marketplaces ({}):", mkts.len());
                for m in &mkts {
                    println!(
                        "    # name={} source={:?} rem={} loc={:?}",
                        m.name, m.source, m.removable, m.location
                    );
                }
            }
        } else {
            let err = inst_res.expect_err("missing CLI should return error");
            println!("  not installed -> error={err:?}");
            assert_eq!(err, ERR_CLI_NOT_INSTALLED);
        }
    }

    println!("\n=== Kimi (read-only dir scan) ===");
    let kimi_plugins = super::list_kimi_plugins(&paths);
    println!("  dir={:?} count={}", super::kimi_plugins_dir(&paths), kimi_plugins.len());
    for kp in &kimi_plugins {
        println!("    - {} ver={:?} en={:?}", kp.name, kp.version, kp.enabled);
    }

    println!("\n=== OpenCode (opencode.json plugin array) ===");
    let oc_plugins = crate::opencode_addons::list_opencode_plugins(&paths)
        .expect("list_opencode_plugins should parse real opencode.json cleanly");
    println!(
        "  file={:?} count={}",
        crate::opencode_addons::opencode_config_json_path(&paths),
        oc_plugins.len()
    );
    for op in &oc_plugins {
        println!("    - {} has_options={}", op.name, op.has_options);
    }

    assert!(installed_cli_count > 0, "expected at least one installed agent CLI on system");
}

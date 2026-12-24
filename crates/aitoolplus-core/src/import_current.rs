//! Import a tool's current real config as a provider record (cc-switch
//! first-run parity: your existing live setup shows up immediately).
//!
//! Each base tool gets an `import_current(paths, providers)` that reads its
//! real config file, builds one ProviderRecord named after the live
//! provider/base URL, and marks it applied. Idempotent by stable id:
//! repeated imports refresh the record instead of duplicating.

use serde_json::{Map, Value};

use crate::adapters::ToolAdapter;
use crate::adapters::claude_code::{KNOWN_ENV_FIELDS, build_provider_managed_env};
use crate::paths::Paths;
use crate::providers::ProviderRecord;
use crate::tools::ToolId;

/// Stable id for imported records: `live:<tool>`.
fn live_id(tool: ToolId) -> String {
    format!("live:{}", tool.key())
}

fn upsert_live(
    providers: &mut Vec<ProviderRecord>,
    tool: ToolId,
    name: impl Into<String>,
    category: &str,
    settings: Value,
) -> bool {
    let id = live_id(tool);
    let name = name.into();
    if is_gateway_url(&name) || name == "127.0.0.1" || name.starts_with("127.0.0.1:") {
        tracing::warn!("Rejecting upsert_live: provider name is gateway address ({name})");
        return false;
    }
    let settings_txt = serde_json::to_string_pretty(&settings).unwrap_or_default();
    if is_gateway_url(&settings_txt)
        || settings_txt.contains("aitoolplus-gateway")
        || settings_txt.contains("PROXY_TOKEN_PLACEHOLDER")
        || settings_txt.contains("PROXY_MANAGED")
    {
        tracing::warn!("Rejecting upsert_live: settings contains gateway proxy endpoint ({tool:?})");
        return false;
    }
    // The live runtime is authoritative for what is currently applied.
    for provider in providers.iter_mut() {
        provider.is_applied = false;
    }
    if let Some(existing) = providers.iter_mut().find(|p| p.id == id) {
        let changed = existing.settings_config != settings_txt || existing.name != name;
        existing.name = name;
        existing.category = category.to_string();
        existing.settings_config = settings_txt;
        existing.is_applied = true;
        if changed {
            existing.touch();
        }
        return changed;
    }
    let mut rec = ProviderRecord::new(name, category);
    rec.id = id;
    rec.is_applied = true;
    rec.settings_config = settings_txt;
    rec.notes = Some("导入自当前生效配置 / imported from live config".into());
    providers.push(rec);
    true
}

fn read_json(path: &std::path::Path) -> Option<Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn is_gateway_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.contains("127.0.0.1")
        || lower.contains("localhost")
        || lower.contains("0.0.0.0")
        || lower.contains("[::1]")
        || lower.contains("15721")
        || lower.contains("15728")
}

pub fn is_gateway_token(token: &str) -> bool {
    let t = token.trim();
    t == "aitoolplus-gateway"
        || t == "PROXY_MANAGED"
        || t == "PROXY_API_KEY"
        || t == "PROXY_TOKEN_PLACEHOLDER"
}

/// Claude Code: reconstruct the provider from settings.json's managed env.
pub fn import_claude_current(paths: &Paths, providers: &mut Vec<ProviderRecord>) -> bool {
    let settings_path = paths.primary_config(ToolId::ClaudeCode);
    let Some(settings) = read_json(&settings_path) else {
        return false;
    };
    if settings.get("env").and_then(Value::as_object).is_none() {
        return false;
    }

    let managed = build_provider_managed_env(&settings, &KNOWN_ENV_FIELDS);
    if managed.is_empty() {
        return false;
    }

    let base_url = managed
        .get("ANTHROPIC_BASE_URL")
        .and_then(Value::as_str)
        .unwrap_or("official");

    let auth_token = managed
        .get("ANTHROPIC_AUTH_TOKEN")
        .and_then(Value::as_str)
        .unwrap_or("");

    // Never import local gateway proxy redirection as a user provider! (cc-switch parity)
    if is_gateway_url(base_url) || is_gateway_token(auth_token) {
        tracing::info!("Skipping Claude live import: config is currently taken over by Gateway proxy");
        return false;
    }

    // Also check if manifest exists for Claude
    let claude_manifest = crate::gateway::cli_proxy::manifest::CliProxyManifest::read(paths, crate::gateway::types::GatewayCliKey::Claude);
    if claude_manifest.is_some() {
        tracing::info!("Skipping Claude live import: CLI is currently taken over by Gateway proxy");
        return false;
    }

    let name = if base_url == "official" {
        "官方 / Official".to_string()
    } else {
        host_of(base_url).unwrap_or_else(|| base_url.to_string())
    };

    if is_gateway_url(&name) {
        tracing::warn!("Skipping Claude live import: host is gateway address ({name})");
        return false;
    }

    upsert_live(
        providers,
        ToolId::ClaudeCode,
        name,
        if base_url == "official" {
            "official"
        } else {
            "custom"
        },
        serde_json::json!({ "env": Value::Object(managed) }),
    )
}

/// Codex: read `model_provider` + its `[model_providers.<key>]` table.
pub fn import_codex_current(paths: &Paths, providers: &mut Vec<ProviderRecord>) -> bool {
    let cfg_path = paths.primary_config(ToolId::Codex);
    if !cfg_path.exists() {
        return false;
    }
    let raw = std::fs::read_to_string(&cfg_path).unwrap_or_default();
    let stripped_raw = crate::codex_history::strip_codex_unified_session_bucket(&raw)
        .unwrap_or_else(|_| raw.clone());
    let Ok(doc) = stripped_raw.parse::<toml_edit::DocumentMut>() else {
        return false;
    };

    let selector = doc.get("model_provider").and_then(|v| v.as_str()).unwrap_or("openai");
    let provider_table = doc
        .get("model_providers")
        .and_then(|t| t.get(selector))
        .cloned();
    let base_url = provider_table
        .as_ref()
        .and_then(|t| t.get("base_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    // Check if manifest exists for Codex
    let codex_manifest = crate::gateway::cli_proxy::manifest::CliProxyManifest::read(paths, crate::gateway::types::GatewayCliKey::Codex);
    if codex_manifest.is_some() {
        tracing::info!("Skipping Codex live import: CLI is currently taken over by Gateway proxy");
        return false;
    }

    if base_url.is_empty() && selector == "openai" {
        // official OpenAI needs no table
        return upsert_live(
            providers,
            ToolId::Codex,
            "OpenAI 官方 / Official",
            "official",
            serde_json::json!({ "toml": "" }),
        );
    }
    if base_url.is_empty() {
        return false;
    }
    if is_gateway_url(base_url) || is_gateway_token(selector) {
        tracing::info!("Skipping Codex live import: config is currently taken over by Gateway proxy");
        return false;
    }

    // rebuild the TOML text preserving root model/effort and inline tables
    let mut toml = format!("model_provider = \"{selector}\"\n");
    if let Some(m) = doc.get("model").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
        toml.push_str(&format!("model = \"{}\"\n", m.trim()));
    }
    if let Some(re) = doc
        .get("model_reasoning_effort")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        toml.push_str(&format!("model_reasoning_effort = \"{}\"\n", re.trim()));
    }
    toml.push_str(&format!("\n[model_providers.{selector}]\n"));
    let mut fields = vec![];
    if let Some(table) = provider_table.as_ref().and_then(|t| t.as_table_like()) {
        let mut pairs: Vec<(String, String)> = table
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string().trim().to_string()))
            .collect();
        pairs.sort();
        for (k, v) in pairs {
            if k == "api_key" || k == "experimental_bearer_token" {
                continue;
            }
            if k == "name" || k == "base_url" || k == "wire_api" || k == "env_key" {
                toml.push_str(&format!("{k} = {v}\n"));
            } else {
                fields.push(format!("{k} = {v}"));
            }
        }
    }
    for extra in fields {
        toml.push_str(&extra);
        toml.push('\n');
    }

    let bearer_from_toml = provider_table
        .as_ref()
        .and_then(|t| t.as_table_like())
        .and_then(|t| t.get("experimental_bearer_token").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let legacy_api_key = provider_table
        .as_ref()
        .and_then(|t| t.as_table_like())
        .and_then(|t| t.get("api_key").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let auth_key = std::fs::read_to_string(paths.tool_root(ToolId::Codex).join("auth.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|a| {
            a.get("OPENAI_API_KEY")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
        });
    let api_key = bearer_from_toml.or(auth_key).or(legacy_api_key).unwrap_or_default();

    let host = host_of(base_url).unwrap_or_else(|| base_url.to_string());
    let mut payload = serde_json::json!({ "toml": toml });
    if !api_key.is_empty() {
        payload["auth"] = serde_json::json!({ "OPENAI_API_KEY": api_key });
    }
    upsert_live(providers, ToolId::Codex, host, "custom", payload)
}

/// OpenCode: `opencode.json(c)` top-level provider block.
pub fn import_opencode_current(paths: &Paths, providers: &mut Vec<ProviderRecord>) -> bool {
    let cfg = match crate::adapters::opencode::OpenCodeAdapter.read_current(paths) {
        Ok(value) => value,
        Err(_) => return false,
    };
    let mut imported_any = false;
    let mut next = providers.iter().map(|p| p.sort_index).max().unwrap_or(-1);

    for section_key in ["provider", "providers"] {
        let Some(provider_map) = cfg.get(section_key).and_then(Value::as_object) else {
            continue;
        };
        for (key, entry) in provider_map {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let base_url = obj
                .get("options")
                .and_then(|options| options.get("baseURL"))
                .or_else(|| obj.get("settings").and_then(|s| s.get("baseURL")))
                .or_else(|| obj.get("base_url"))
                .or_else(|| obj.get("baseURL"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if base_url.is_empty() {
                continue;
            }
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| key.clone());
            let mut single = obj.clone();
            single.insert("_providerKey".into(), Value::String(key.clone()));
            let stable_id = format!("opencode:{key}");
            if let Some(existing) = providers.iter_mut().find(|p| {
                p.id == stable_id
                    || p.settings()
                        .get("_providerKey")
                        .and_then(Value::as_str)
                        == Some(key.as_str())
            }) {
                existing.name = name;
                existing.settings_config =
                    serde_json::to_string_pretty(&Value::Object(single)).unwrap_or_default();
                existing.is_applied = true;
                existing.touch();
            } else {
                next += 1;
                let mut rec = ProviderRecord::new(name, "custom");
                rec.id = stable_id;
                rec.sort_index = next;
                rec.is_applied = true;
                rec.settings_config =
                    serde_json::to_string_pretty(&Value::Object(single)).unwrap_or_default();
                providers.push(rec);
            }
            imported_any = true;
        }
    }
    imported_any
}

/// Grok: `config.toml` `[models].default` + the referenced `[model.<key>]`.
pub fn import_grok_current(paths: &Paths, providers: &mut Vec<ProviderRecord>) -> bool {
    let cfg = paths.primary_config(ToolId::Grok);
    if !cfg.exists() {
        return false;
    }
    let raw = std::fs::read_to_string(&cfg).unwrap_or_default();
    let Ok(doc) = raw.parse::<toml_edit::DocumentMut>() else {
        return false;
    };
    let Some(default_key) = doc
        .get("models")
        .and_then(|m| m.get("default"))
        .and_then(|v| v.as_str())
    else {
        return false;
    };
    let Some(model) = doc
        .get("model")
        .and_then(|m| m.get(default_key))
        .and_then(|m| m.as_table_like())
    else {
        return false;
    };
    let base_url = model.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
    if base_url.is_empty() {
        return false;
    }
    let mut fields = Map::new();
    for key in [
        "name",
        "model",
        "base_url",
        "api_key",
        "env_key",
        "api_backend",
    ] {
        if let Some(v) = model.get(key).and_then(|v| v.as_str()) {
            fields.insert(key.into(), Value::String(v.to_string()));
        }
    }
    if let Some(cw) = model.get("context_window").and_then(|v| v.as_integer()) {
        fields.insert("context_window".into(), Value::Number(cw.into()));
    }
    if let Some(effort) = doc
        .get("models")
        .and_then(|m| m.get("default_reasoning_effort"))
        .and_then(|v| v.as_str())
    {
        fields.insert("default_reasoning_effort".into(), Value::String(effort.to_string()));
    }
    if let Some(eh) = model.get("extra_headers").and_then(|v| v.as_table_like()) {
        let mut hmap = Map::new();
        for (hk, hv) in eh.iter() {
            if let Some(vs) = hv.as_str() {
                hmap.insert(hk.to_string(), Value::String(vs.to_string()));
            }
        }
        if !hmap.is_empty() {
            fields.insert("extra_headers".into(), Value::Object(hmap));
        }
    }
    let name = fields
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| host_of(base_url))
        .unwrap_or_else(|| base_url.to_string());
    let mut model_entry = fields;
    model_entry.insert("key".into(), Value::String(default_key.to_string()));
    let catalog = Value::Array(vec![Value::Object(model_entry)]);
    upsert_live(
        providers,
        ToolId::Grok,
        name,
        "custom",
        serde_json::json!({
            "model": default_key,
            "modelCatalog": catalog,
        }),
    )
}

/// Kimi Code: read `~/.kimi-code/config.toml` root `default_model`, `[models.*]`, and `[providers.*]`.
pub fn import_kimi_current(paths: &Paths, providers: &mut Vec<ProviderRecord>) -> bool {
    let cfg = paths.primary_config(ToolId::Kimi);
    if !cfg.exists() {
        return false;
    }
    let raw = std::fs::read_to_string(&cfg).unwrap_or_default();
    let Ok(doc) = raw.parse::<toml_edit::DocumentMut>() else {
        return false;
    };
    let default_model = doc
        .get("default_model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(models_tbl) = doc.get("models").and_then(|v| v.as_table_like()) else {
        return false;
    };
    let selected_key = default_model
        .filter(|dk| models_tbl.contains_key(dk))
        .or_else(|| models_tbl.iter().next().map(|(k, _)| k));
    let Some(mkey) = selected_key else {
        return false;
    };
    let Some(model_tbl) = models_tbl.get(mkey).and_then(|v| v.as_table_like()) else {
        return false;
    };
    let pkey = model_tbl
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or(mkey);
    if pkey.starts_with("managed:") {
        return false;
    }
    let prov_tbl = doc
        .get("providers")
        .and_then(|v| v.as_table_like())
        .and_then(|pt| pt.get(pkey))
        .and_then(|v| v.as_table_like());
    let base_url = prov_tbl
        .and_then(|pt| pt.get("base_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if base_url.is_empty() {
        return false;
    }
    let api_key = prov_tbl
        .and_then(|pt| pt.get("api_key"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let p_type = prov_tbl
        .and_then(|pt| pt.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("openai");
    let model_id = model_tbl
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or(mkey);
    let max_ctx = model_tbl
        .get("max_context_size")
        .and_then(|v| v.as_integer())
        .filter(|&n| n > 0)
        .unwrap_or(262144);
    let display = model_tbl
        .get("display_name")
        .or_else(|| model_tbl.get("displayName"))
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| host_of(base_url))
        .unwrap_or_else(|| mkey.to_string());
    upsert_live(
        providers,
        ToolId::Kimi,
        display.clone(),
        "custom",
        serde_json::json!({
            "type": p_type,
            "base_url": base_url,
            "api_key": api_key,
            "model": mkey,
            "modelCatalog": [{
                "key": mkey,
                "model": model_id,
                "display_name": display,
                "maxContextSize": max_ctx,
            }]
        }),
    )
}

fn host_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/']).next()?;
    Some(host.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("data"));
        (dir, paths)
    }

    #[test]
    fn claude_live_import_and_refresh() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::ClaudeCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("settings.json"),
            r#"{"env": {"ANTHROPIC_AUTH_TOKEN": "tok-1", "ANTHROPIC_BASE_URL": "https://gw.example.com", "ANTHROPIC_MODEL": "m1", "USER_KEEP": "x"}}"#,
        )
        .unwrap();

        let mut providers = vec![];
        assert!(import_claude_current(&paths, &mut providers));
        assert_eq!(providers.len(), 1);
        let p = &providers[0];
        assert_eq!(p.id, "live:claude_code");
        assert_eq!(p.name, "gw.example.com");
        assert!(p.is_applied);
        let s = p.settings();
        assert_eq!(s["env"]["ANTHROPIC_BASE_URL"], "https://gw.example.com");
        assert_eq!(s["env"]["ANTHROPIC_MODEL"], "m1");
        // non-managed keys are not part of the provider record
        assert!(s["env"].get("USER_KEEP").is_none());

        // re-import is idempotent (refresh, no duplicate)
        assert!(!import_claude_current(&paths, &mut providers));
        assert_eq!(providers.len(), 1);

        // switching the live URL refreshes the record
        std::fs::write(
            root.join("settings.json"),
            r#"{"env": {"ANTHROPIC_AUTH_TOKEN": "tok-2", "ANTHROPIC_BASE_URL": "https://other.example.com"}}"#,
        )
        .unwrap();
        assert!(import_claude_current(&paths, &mut providers));
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].name, "other.example.com");
    }

    #[test]
    fn claude_official_detected() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::ClaudeCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("settings.json"),
            r#"{"env": {"ANTHROPIC_AUTH_TOKEN": "tok"}}"#,
        )
        .unwrap();
        let mut providers = vec![];
        assert!(import_claude_current(&paths, &mut providers));
        assert_eq!(providers[0].name, "官方 / Official");
        assert_eq!(providers[0].category, "official");
    }

    #[test]
    fn codex_live_import_with_auth_key() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::Codex);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("config.toml"),
            "model_provider = \"custom\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://gw.example.com/v1\"\nwire_api = \"chat\"\napi_key = \"stale\"\n",
        )
        .unwrap();
        std::fs::write(root.join("auth.json"), r#"{"OPENAI_API_KEY": "fresh-key"}"#).unwrap();

        let mut providers = vec![];
        assert!(import_codex_current(&paths, &mut providers));
        let p = &providers[0];
        assert_eq!(p.name, "gw.example.com");
        let settings = p.settings();
        let toml = settings["toml"].as_str().unwrap();
        assert!(toml.contains("model_provider = \"custom\""));
        assert!(toml.contains("base_url = \"https://gw.example.com/v1\""));
        assert_eq!(settings["auth"]["OPENAI_API_KEY"].as_str(), Some("fresh-key"));
    }

    #[test]
    fn codex_official_openai() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::Codex);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("config.toml"), "model_provider = \"openai\"\n").unwrap();
        let mut providers = vec![];
        assert!(import_codex_current(&paths, &mut providers));
        assert_eq!(providers[0].category, "official");
    }

    #[test]
    fn opencode_live_import_jsonc() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.jsonc"),
            "// c\n{\n  \"provider\": {\n    \"qzzio\": {\n      \"name\": \"我的中转站\",\n      \"npm\": \"@ai-sdk/openai-compatible\",\n      \"options\": { \"baseURL\": \"https://relay.example.com/v1\" },\n      \"models\": {}\n    }\n  }\n}\n",
        )
        .unwrap();
        let mut providers = vec![];
        assert!(import_opencode_current(&paths, &mut providers));
        let p = &providers[0];
        assert_eq!(p.id, "opencode:qzzio");
        assert_eq!(p.name, "我的中转站");
        assert_eq!(p.settings()["_providerKey"], "qzzio");
        assert_eq!(p.settings()["name"], "我的中转站");
        assert_eq!(
            p.settings()["options"]["baseURL"],
            "https://relay.example.com/v1"
        );
    }

    #[test]
    fn grok_live_import() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::Grok);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("config.toml"),
            "[model.gw]\nbase_url = \"https://gw.example.com\"\napi_key = \"k\"\n\n[models]\ndefault = \"gw\"\n",
        )
        .unwrap();
        let mut providers = vec![];
        assert!(import_grok_current(&paths, &mut providers));
        let p = &providers[0];
        assert_eq!(p.name, "gw.example.com");
        assert_eq!(p.settings()["model"], "gw");
        assert_eq!(
            p.settings()["modelCatalog"][0]["base_url"],
            "https://gw.example.com"
        );
    }

    #[test]
    fn imported_records_reapply_without_losing_core_shape() {
        let (_dir, source) = setup();

        // Claude live source -> imported record.
        let claude_root = source.tool_root(ToolId::ClaudeCode);
        std::fs::create_dir_all(&claude_root).unwrap();
        std::fs::write(
            claude_root.join("settings.json"),
            r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"ak","ANTHROPIC_BASE_URL":"https://a.example","ANTHROPIC_MODEL":"m1"},"permissions":{"allow":["Bash"]}}"#,
        )
        .unwrap();
        let mut claude = vec![];
        assert!(import_claude_current(&source, &mut claude));

        let target_dir = tempfile::tempdir().unwrap();
        let target = Paths::new(
            target_dir.path().join("home"),
            target_dir.path().join("data"),
        );
        let ctx = crate::adapters::ApplyCtx {
            paths: &target,
            common_config: "{}",
            provider: &claude[0],
            strategy: crate::config::MergeStrategy::default(),
            provider_optional: false,
        };
        crate::adapters::adapter_for(ToolId::ClaudeCode)
            .apply(&ctx)
            .unwrap();
        let out = read_json(&target.primary_config(ToolId::ClaudeCode)).unwrap();
        assert_eq!(out["env"]["ANTHROPIC_BASE_URL"], "https://a.example");
        assert_eq!(out["env"]["ANTHROPIC_MODEL"], "m1");

        // OpenCode live source -> imported record -> apply keeps provider map.
        let open_root = source.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&open_root).unwrap();
        std::fs::write(
            open_root.join("opencode.json"),
            r#"{"model":"qzzio/gpt-5","provider":{"qzzio":{"name":"Q","options":{"baseURL":"https://q.example/v1","apiKey":"k"},"models":{"gpt-5":{"name":"G"}}}}}"#,
        )
        .unwrap();
        let mut open = vec![];
        assert!(import_opencode_current(&source, &mut open));
        let ctx = crate::adapters::ApplyCtx {
            paths: &target,
            common_config: "{}",
            provider: &open[0],
            strategy: crate::config::MergeStrategy::default(),
            provider_optional: false,
        };
        crate::adapters::adapter_for(ToolId::OpenCode)
            .apply(&ctx)
            .unwrap();
        let out = read_json(&crate::adapters::opencode::resolve_config_file(&target)).unwrap();
        assert_eq!(
            out["provider"]["qzzio"]["options"]["baseURL"],
            "https://q.example/v1"
        );
        assert_eq!(out["provider"]["qzzio"]["models"]["gpt-5"]["name"], "G");
    }

    #[test]
    fn empty_configs_import_nothing() {
        let (_dir, paths) = setup();
        let mut providers = vec![];
        assert!(!import_claude_current(&paths, &mut providers));
        assert!(!import_codex_current(&paths, &mut providers));
        assert!(!import_opencode_current(&paths, &mut providers));
        assert!(!import_grok_current(&paths, &mut providers));
        assert!(providers.is_empty());
    }

    #[test]
    fn gateway_takeover_configs_never_imported_as_providers() {
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::ClaudeCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("settings.json"),
            r#"{"env": {"ANTHROPIC_AUTH_TOKEN": "aitoolplus-gateway", "ANTHROPIC_BASE_URL": "http://127.0.0.1:15728/anthropic", "ANTHROPIC_MODEL": "opus"}}"#,
        )
        .unwrap();
        let mut providers = vec![];
        assert!(!import_claude_current(&paths, &mut providers));
        assert!(providers.is_empty());

        // Also test upsert_live directly rejects 127.0.0.1
        let rejected = upsert_live(
            &mut providers,
            ToolId::ClaudeCode,
            "127.0.0.1",
            "custom",
            serde_json::json!({ "env": { "ANTHROPIC_BASE_URL": "http://127.0.0.1:15728" } }),
        );
        assert!(!rejected);
        assert!(providers.is_empty());
    }
}

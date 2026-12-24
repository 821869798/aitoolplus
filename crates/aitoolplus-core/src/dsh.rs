//! DeepSeek Harness (dsh) runtime adapter.
//!
//! Schema (from ai-toolbox `coding/dsh/AGENTS.md`):
//! - root: DB custom > `DSH_HOME` env > platform default `~/.dsh`
//! - `settings.yaml`: namespaced stack config
//!   - `llm-pi-ai.providers.<route>`: provider dict (key = route id)
//!   - `agent-default-model`: `{ provider, model, reasoningEffort }`
//!   - unknown sections preserved
//! - `.credentials.yaml`: versioned layout `version: 1` + `refs: { REF: secret }`
//!   + `records:` (dsh login flow owned, never written by us)
//! - prompt: `<root>/AGENTS.md`
//! - providers store `apiKeyEnv` refs; secrets live in `refs:`

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::Paths;
use crate::providers::ProviderRecord;
use crate::tools::ToolId;

pub struct DshRuntimePaths {
    pub root: PathBuf,
    pub settings: PathBuf,
    pub credentials: PathBuf,
    pub prompt: PathBuf,
}

impl DshRuntimePaths {
    pub fn from_paths(paths: &Paths) -> Self {
        let root = dsh_root(paths);
        Self {
            settings: root.join("settings.yaml"),
            credentials: root.join(".credentials.yaml"),
            prompt: root.join("AGENTS.md"),
            root,
        }
    }
}

/// Root resolution: env override > platform default. (DB custom handled by
/// caller; `runtime_location`-style sources are out of scope for v1.)
pub fn dsh_root(paths: &Paths) -> PathBuf {
    if let Some(dir) = paths.tool_roots.get(&ToolId::Dsh) {
        return dir.clone();
    }
    if let Ok(env) = std::env::var("DSH_HOME")
        && !env.is_empty()
    {
        return PathBuf::from(env);
    }
    paths.home.join(".dsh")
}

/// A parsed settings.yaml managed section.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct DshSettings {
    /// provider route id -> provider object
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<serde_yaml::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<serde_yaml::Value>,
}

/// Read raw settings.yaml text (missing -> empty).
pub fn read_settings(paths: &DshRuntimePaths) -> Result<String, String> {
    if !paths.settings.exists() {
        return Ok(String::new());
    }
    std::fs::read_to_string(&paths.settings)
        .map_err(|e| format!("read {}: {e}", paths.settings.display()))
}

/// Import providers from `llm-pi-ai.providers.<route>` into UI records.
pub fn import_runtime(
    paths: &DshRuntimePaths,
    providers: &mut Vec<ProviderRecord>,
) -> Result<usize, String> {
    let raw = read_settings(paths)?;
    if raw.trim().is_empty() {
        return Ok(0);
    }
    let doc: serde_yaml::Value =
        serde_yaml::from_str(&raw).map_err(|e| format!("parse settings.yaml: {e}"))?;

    let Some(provider_map) = doc
        .get("llm-pi-ai")
        .and_then(|v| v.get("providers"))
        .and_then(|v| v.as_mapping())
    else {
        return Ok(0);
    };

    let default_block = doc.get("agent-default-model");
    let default_route = default_block
        .and_then(|v| v.get("provider"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let default_model = default_block
        .and_then(|v| v.get("model"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let default_reasoning_effort = default_block
        .and_then(|v| v.get("reasoningEffort"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut added = 0;
    let mut next = providers.iter().map(|p| p.sort_index).max().unwrap_or(-1);
    for (key, value) in provider_map {
        let Some(key) = key.as_str() else { continue };
        let creds_refs: std::collections::HashMap<String, String> = if paths.credentials.exists() {
            std::fs::read_to_string(&paths.credentials)
                .ok()
                .and_then(|s| serde_yaml::from_str::<serde_yaml::Value>(&s).ok())
                .and_then(|d| {
                    d.get("refs").and_then(|r| r.as_mapping()).map(|m| {
                        m.iter()
                            .filter_map(|(k, v)| {
                                Some((k.as_str()?.to_string(), v.as_str()?.to_string()))
                            })
                            .collect()
                    })
                })
                .unwrap_or_default()
        } else {
            Default::default()
        };

        let mut json = yaml_to_json(value)?;
        if let Some(obj) = json.as_object_mut()
            && let Some(env_name) = obj.get("apiKeyEnv").and_then(Value::as_str)
            && let Some(secret) = creds_refs.get(env_name)
        {
            obj.entry("apiKey").or_insert_with(|| Value::String(secret.clone()));
        }
        let is_applied = default_route.as_deref() == Some(key);
        if is_applied && let Some(obj) = json.as_object_mut() {
            if let Some(ref dm) = default_model {
                obj.insert("defaultModel".into(), Value::String(dm.clone()));
            }
            if let Some(ref effort) = default_reasoning_effort {
                obj.insert("reasoningEffort".into(), Value::String(effort.clone()));
            }
        }
        let name = json
            .get("displayName")
            .or_else(|| json.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_string();

        let stable_id = format!("dsh:{key}");
        if let Some(record) = providers.iter_mut().find(|p| p.id == stable_id) {
            record.name = name;
            record.settings_config = serde_json::to_string_pretty(&json).unwrap_or_default();
            record.is_applied = is_applied;
            record.touch();
            continue;
        }
        next += 1;
        let mut record = ProviderRecord::new(name, "custom");
        record.id = stable_id;
        record.sort_index = next;
        record.is_applied = is_applied;
        record.settings_config = serde_json::to_string_pretty(&json).unwrap_or_default();
        providers.push(record);
        added += 1;
    }
    Ok(added)
}

fn normalize_dsh_settings_json(raw: &Value, provider_name: &str, route: &str) -> Value {
    let mut obj = raw.as_object().cloned().unwrap_or_default();

    // Real DSH llm-pi-ai schema uses top-level `displayName`, `api`, `baseURL`,
    // `headers`, `apiKeyEnv`, and `models` array. Migrate legacy `options.*` / `name` / dict models.
    let display = obj
        .get("displayName")
        .or_else(|| obj.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let trimmed = provider_name.trim();
            (!trimmed.is_empty()).then_some(trimmed)
        })
        .unwrap_or(route)
        .to_string();
    obj.insert("displayName".into(), Value::String(display));
    obj.remove("name");

    let api_val = obj
        .get("api")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "openai-completions" | "openai-responses" | "anthropic-messages"))
        .unwrap_or("openai-completions")
        .to_string();
    obj.insert("api".into(), Value::String(api_val));

    let old_opts = obj.remove("options");
    let opts_obj = old_opts.as_ref().and_then(Value::as_object);

    let base_url = obj
        .get("baseURL")
        .or_else(|| obj.get("baseUrl"))
        .or_else(|| obj.get("base_url"))
        .or_else(|| opts_obj.and_then(|o| o.get("baseURL").or_else(|| o.get("baseUrl"))))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    if let Some(u) = base_url {
        obj.insert("baseURL".into(), Value::String(u));
    }

    if !obj.get("headers").is_some_and(Value::is_object)
        && let Some(h) = opts_obj.and_then(|o| o.get("headers")).filter(|v| v.is_object())
    {
        obj.insert("headers".into(), h.clone());
    }

    let api_key_env_val = obj
        .get("apiKeyEnv")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let inline_secret = obj
        .get("apiKey")
        .or_else(|| obj.get("api_key"))
        .or_else(|| opts_obj.and_then(|o| o.get("apiKey")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    if api_key_env_val.is_some() {
        obj.remove("apiKey");
        obj.remove("api_key");
    } else if let Some(k) = inline_secret {
        // Without explicit apiKeyEnv, keep inline apiKey so apply_provider can extract it.
        obj.insert("apiKey".into(), Value::String(k));
    }

    let default_model = obj
        .get("defaultModel")
        .or_else(|| obj.get("model"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    // Convert dict models (legacy OpenCode-style) into real DSH `models` array.
    let models_arr: Vec<Value> = match obj.get("models") {
        Some(Value::Array(arr)) => arr.clone(),
        Some(Value::Object(map)) => map
            .iter()
            .map(|(mid, mv)| {
                let mut entry = serde_json::Map::new();
                entry.insert("id".into(), Value::String(mid.clone()));
                if let Some(mo) = mv.as_object() {
                    if let Some(n) = mo.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                        entry.insert("name".into(), Value::String(n.trim().to_string()));
                    }
                    if let Some(cw) = mo
                        .get("contextWindow")
                        .or_else(|| mo.get("limit").and_then(|l| l.get("context")))
                        .and_then(Value::as_u64)
                    {
                        entry.insert("contextWindow".into(), Value::Number(cw.into()));
                    }
                    if let Some(mt) = mo
                        .get("maxTokens")
                        .or_else(|| mo.get("limit").and_then(|l| l.get("output")))
                        .and_then(Value::as_u64)
                    {
                        entry.insert("maxTokens".into(), Value::Number(mt.into()));
                    }
                    if let Some(inp) = mo
                        .get("input")
                        .or_else(|| mo.get("modalities").and_then(|m| m.get("input")))
                        .and_then(Value::as_array)
                    {
                        entry.insert("input".into(), Value::Array(inp.clone()));
                    }
                    if let Some(re) = mo.get("reasoningEfforts") {
                        entry.insert("reasoningEfforts".into(), re.clone());
                    }
                }
                Value::Object(entry)
            })
            .collect(),
        _ => Vec::new(),
    };
    if !models_arr.is_empty() {
        obj.insert("models".into(), Value::Array(models_arr));
    } else if let Some(ref dm) = default_model {
        obj.insert("models".into(), serde_json::json!([{ "id": dm }]));
    } else {
        obj.remove("models");
    }

    // Strip non-DSH / duplicated flat keys before inserting into YAML.
    for strip_key in ["_providerKey", "baseUrl", "base_url", "api_key", "model"] {
        obj.remove(strip_key);
    }

    Value::Object(obj)
}

pub fn set_provider_enabled(
    paths: &DshRuntimePaths,
    provider: &ProviderRecord,
    enabled: bool,
) -> Result<Vec<PathBuf>, String> {
    if enabled {
        apply_provider(paths, provider)
    } else {
        remove_provider(paths, &provider.id)
    }
}

/// Apply one provider record: upsert `llm-pi-ai.providers.<route>`, write
/// `agent-default-model` from the record, preserve unknown sections.
pub fn apply_provider(
    paths: &DshRuntimePaths,
    provider: &ProviderRecord,
) -> Result<Vec<PathBuf>, String> {
    let route = provider
        .id
        .strip_prefix("dsh:")
        .unwrap_or(&provider.id);

    let raw = read_settings(paths)?;
    let mut doc: serde_yaml::Value = if raw.trim().is_empty() {
        serde_yaml::Value::Mapping(Default::default())
    } else {
        serde_yaml::from_str(&raw).map_err(|e| format!("parse settings.yaml: {e}"))?
    };

    let parsed_settings: Value = serde_json::from_str(&provider.settings_config).unwrap_or_default();
    let normalized = normalize_dsh_settings_json(&parsed_settings, &provider.name, route);

    // Strip `defaultModel` and `reasoningEffort` from the provider entry in settings.yaml
    // (those belong on `agent-default-model`).
    let mut entry_for_yaml = normalized.clone();
    if let Some(obj) = entry_for_yaml.as_object_mut() {
        obj.remove("defaultModel");
        obj.remove("reasoningEffort");
    }
    let provider_yaml = json_to_yaml(&entry_for_yaml)?;
    if !matches!(doc, serde_yaml::Value::Mapping(_)) {
        return Err("settings.yaml root must be a mapping".into());
    }
    if let Some(map) = doc.as_mapping_mut() {
        let llm = map
            .entry(serde_yaml::Value::String("llm-pi-ai".into()))
            .or_insert(serde_yaml::Value::Mapping(Default::default()));
        if let Some(llm_map) = llm.as_mapping_mut() {
            let providers = llm_map
                .entry(serde_yaml::Value::String("providers".into()))
                .or_insert(serde_yaml::Value::Mapping(Default::default()));
            if let Some(pm) = providers.as_mapping_mut() {
                pm.insert(
                    serde_yaml::Value::String(route.into()),
                    provider_yaml.clone(),
                );
            }
        }

        // Default model block: only initialize/update when unset or already pointing at this route.
        let existing_route = map
            .get(&serde_yaml::Value::String("agent-default-model".into()))
            .and_then(|v| v.get("provider"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if existing_route.is_empty() || existing_route == route {
            let mut default = serde_yaml::Value::Mapping(Default::default());
            if let Some(m) = default.as_mapping_mut() {
                m.insert(
                    serde_yaml::Value::String("provider".into()),
                    serde_yaml::Value::String(route.into()),
                );
                let default_model = normalized
                    .get("defaultModel")
                    .or_else(|| normalized.get("model"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        normalized
                            .get("models")
                            .and_then(Value::as_array)
                            .and_then(|arr| arr.first())
                            .and_then(|v| v.get("id"))
                            .and_then(Value::as_str)
                    });
                if let Some(model) = default_model {
                    m.insert(
                        serde_yaml::Value::String("model".into()),
                        serde_yaml::Value::String(model.into()),
                    );
                }
                if let Some(effort) = normalized
                    .get("reasoningEffort")
                    .and_then(Value::as_str)
                    && !effort.is_empty()
                {
                    m.insert(
                        serde_yaml::Value::String("reasoningEffort".into()),
                        serde_yaml::Value::String(effort.into()),
                    );
                }
            }
            map.insert(
                serde_yaml::Value::String("agent-default-model".into()),
                default,
            );
        }
    }

    write_atomic_text(
        &paths.settings,
        &serde_yaml::to_string(&doc).map_err(|e| e.to_string())?,
    )?;

    // Credentials: write `refs.<REF>` when non-empty apiKeyEnv + apiKey supplied.
    let mut files = vec![paths.settings.clone()];
    let settings = provider.settings();
    if let Some(api_key_env) = settings
        .get("apiKeyEnv")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(api_key) = settings
            .get("apiKey")
            .or_else(|| settings.pointer("/options/apiKey"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        upsert_credential_ref(paths, api_key_env, api_key)?;
        files.push(paths.credentials.clone());
    }
    // DSH 0.2.x profiles/*/cordis.patch.yml: also upsert provider if profiles exist.
    let profiles_dir = paths.root.join("profiles");
    if profiles_dir.is_dir() {
        for profile in ["web", "desktop", "headless", "acp"] {
            let patch_path = profiles_dir.join(profile).join("cordis.patch.yml");
            if !patch_path.exists() {
                continue;
            }
            if let Ok(patch_raw) = std::fs::read_to_string(&patch_path)
                && let Ok(mut seq) = serde_yaml::from_str::<serde_yaml::Value>(&patch_raw)
                && let Some(items) = seq.as_sequence_mut()
            {
                let mut found = false;
                for item in items.iter_mut() {
                    if item.get("id").and_then(|v| v.as_str()) == Some("llm-pi-ai")
                        && let Some(im) = item.as_mapping_mut()
                    {
                        let cfg = im
                            .entry(serde_yaml::Value::String("config".into()))
                            .or_insert_with(|| serde_yaml::Value::Mapping(Default::default()));
                        if let Some(cm) = cfg.as_mapping_mut() {
                            let provs = cm
                                .entry(serde_yaml::Value::String("providers".into()))
                                .or_insert_with(|| serde_yaml::Value::Mapping(Default::default()));
                            if let Some(pm) = provs.as_mapping_mut() {
                                pm.insert(
                                    serde_yaml::Value::String(route.into()),
                                    provider_yaml.clone(),
                                );
                                found = true;
                            }
                        }
                    }
                }
                if !found {
                    let mut pm = serde_yaml::Mapping::new();
                    pm.insert(serde_yaml::Value::String(route.into()), provider_yaml.clone());
                    let mut cm = serde_yaml::Mapping::new();
                    cm.insert(
                        serde_yaml::Value::String("providers".into()),
                        serde_yaml::Value::Mapping(pm),
                    );
                    let mut entry = serde_yaml::Mapping::new();
                    entry.insert(
                        serde_yaml::Value::String("id".into()),
                        serde_yaml::Value::String("llm-pi-ai".into()),
                    );
                    entry.insert(
                        serde_yaml::Value::String("config".into()),
                        serde_yaml::Value::Mapping(cm),
                    );
                    items.push(serde_yaml::Value::Mapping(entry));
                }
                if let Ok(text) = serde_yaml::to_string(&seq) {
                    let _ = write_atomic_text(&patch_path, &text);
                    files.push(patch_path);
                }
            }
        }
    }

    Ok(files)
}

/// Remove a provider from DSH settings.yaml.
pub fn remove_provider(
    paths: &DshRuntimePaths,
    provider_id: &str,
) -> Result<Vec<PathBuf>, String> {
    let route = provider_id.strip_prefix("dsh:").unwrap_or(provider_id);
    let raw = read_settings(paths)?;
    if raw.trim().is_empty() {
        return Ok(vec![]);
    }
    let mut doc: serde_yaml::Value = serde_yaml::from_str(&raw).map_err(|e| e.to_string())?;
    let mut changed = false;

    if let Some(map) = doc.as_mapping_mut() {
        if let Some(llm) = map
            .get_mut(&serde_yaml::Value::String("llm-pi-ai".into()))
            .and_then(|v| v.as_mapping_mut())
        {
            if let Some(providers) = llm
                .get_mut(&serde_yaml::Value::String("providers".into()))
                .and_then(|v| v.as_mapping_mut())
            {
                if providers.remove(&serde_yaml::Value::String(route.into())).is_some() {
                    changed = true;
                }
                if providers.is_empty() {
                    llm.remove(&serde_yaml::Value::String("providers".into()));
                }
            }
            if llm.is_empty() {
                map.remove(&serde_yaml::Value::String("llm-pi-ai".into()));
            }
        }
    // Preserve agent-default-model on delete (per cc-switch / ai-toolbox parity); only
    // clean up provider entry under llm-pi-ai.providers.
    }

    if changed {
        write_atomic_text(
            &paths.settings,
            &serde_yaml::to_string(&doc).map_err(|e| e.to_string())?,
        )?;
        Ok(vec![paths.settings.clone()])
    } else {
        Ok(vec![])
    }
}

/// Merge top-level common/other settings into settings.yaml. Provider and
/// credential namespaces are preserved unless explicitly overlaid.
pub fn merge_other_settings(
    paths: &DshRuntimePaths,
    settings: &serde_json::Value,
) -> Result<(), String> {
    if !settings.is_object() {
        return Err("DSH common config must be a JSON object".into());
    }
    let raw = read_settings(paths)?;
    let mut current: serde_yaml::Value = if raw.trim().is_empty() {
        serde_yaml::Value::Mapping(Default::default())
    } else {
        serde_yaml::from_str(&raw).map_err(|error| error.to_string())?
    };
    let mut overlay = serde_yaml::to_value(settings).map_err(|error| error.to_string())?;
    if let Some(omap) = overlay.as_mapping_mut() {
        for protected in ["llm-pi-ai", "agent-default-model"] {
            omap.remove(&serde_yaml::Value::String(protected.into()));
        }
    }
    merge_yaml(&mut current, &overlay);
    write_atomic_text(
        &paths.settings,
        &serde_yaml::to_string(&current).map_err(|error| error.to_string())?,
    )
}

fn merge_yaml(base: &mut serde_yaml::Value, overlay: &serde_yaml::Value) {
    match (base, overlay) {
        (serde_yaml::Value::Mapping(base), serde_yaml::Value::Mapping(overlay)) => {
            for (key, value) in overlay {
                match base.get_mut(key) {
                    Some(current) => merge_yaml(current, value),
                    None => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (base, overlay) => *base = overlay.clone(),
    }
}

/// Versioned credentials document: always emits `version: 1`, preserves
/// `records:`, migrates flat layouts into `refs:`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct CredentialsDocument {
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub refs: serde_yaml::Value,
    #[serde(default)]
    pub records: serde_yaml::Value,
}

fn upsert_credential_ref(
    paths: &DshRuntimePaths,
    env_name: &str,
    secret: &str,
) -> Result<(), String> {
    let raw = if paths.credentials.exists() {
        std::fs::read_to_string(&paths.credentials)
            .map_err(|e| format!("read {}: {e}", paths.credentials.display()))?
    } else {
        String::new()
    };

    let mut doc: serde_yaml::Value = if raw.trim().is_empty() {
        flat_versioned_doc()
    } else {
        let parsed: serde_yaml::Value =
            serde_yaml::from_str(&raw).map_err(|e| format!("parse credentials: {e}"))?;
        normalize_credentials(parsed)
    };

    // Ensure refs mapping exists and set the entry.
    if let Some(map) = doc.as_mapping_mut() {
        if map
            .get(serde_yaml::Value::String("version".into()))
            .is_none()
        {
            map.insert(
                serde_yaml::Value::String("version".into()),
                serde_yaml::Value::Number(1.into()),
            );
        }
        let refs = map
            .entry(serde_yaml::Value::String("refs".into()))
            .or_insert_with(|| serde_yaml::Value::Mapping(Default::default()));
        if !refs.is_mapping() {
            *refs = serde_yaml::Value::Mapping(Default::default());
        }
        if let Some(refs_map) = refs.as_mapping_mut() {
            refs_map.insert(
                serde_yaml::Value::String(env_name.into()),
                serde_yaml::Value::String(secret.into()),
            );
        }
    }

    write_atomic_text(
        &paths.credentials,
        &serde_yaml::to_string(&doc).map_err(|e| e.to_string())?,
    )?;
    restrict_permissions(&paths.credentials);
    Ok(())
}

/// Old flat docs (`REF: secret` at top level) migrate into `refs:`; any
/// `records:` content is preserved untouched.
fn normalize_credentials(parsed: serde_yaml::Value) -> serde_yaml::Value {
    if !matches!(parsed, serde_yaml::Value::Mapping(_)) {
        return flat_versioned_doc();
    }
    let mut out = serde_yaml::Value::Mapping(Default::default());
    let mut refs = serde_yaml::Value::Mapping(Default::default());
    let mut records = serde_yaml::Value::Mapping(Default::default());
    if let Some(map) = parsed.as_mapping() {
        for (k, v) in map {
            match k.as_str() {
                Some("version") => {
                    if let Some(o) = out.as_mapping_mut() {
                        o.insert(k.clone(), v.clone());
                    }
                }
                Some("refs") => {
                    refs = if v.is_mapping() {
                        v.clone()
                    } else {
                        serde_yaml::Value::Mapping(Default::default())
                    };
                }
                Some("records") => {
                    records = if v.is_mapping() {
                        v.clone()
                    } else {
                        serde_yaml::Value::Mapping(Default::default())
                    };
                }
                _ => {
                    if let Some(rm) = refs.as_mapping_mut() {
                        rm.insert(k.clone(), v.clone());
                    }
                }
            }
        }
    }
    if let Some(o) = out.as_mapping_mut() {
        o.insert(
            serde_yaml::Value::String("version".into()),
            serde_yaml::Value::Number(1.into()),
        );
        o.insert(serde_yaml::Value::String("refs".into()), refs);
        o.insert(serde_yaml::Value::String("records".into()), records);
    }
    out
}

fn flat_versioned_doc() -> serde_yaml::Value {
    let mut doc = serde_yaml::Value::Mapping(Default::default());
    if let Some(m) = doc.as_mapping_mut() {
        m.insert(
            serde_yaml::Value::String("version".into()),
            serde_yaml::Value::Number(1.into()),
        );
        m.insert(
            serde_yaml::Value::String("refs".into()),
            serde_yaml::Value::Mapping(Default::default()),
        );
    }
    doc
}

fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(md) = std::fs::metadata(path) {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            let _ = md;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn write_atomic_text(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

// YAML <-> JSON conversions through serde_yaml::Value <-> serde_json::Value.
fn yaml_to_json(y: &serde_yaml::Value) -> Result<Value, String> {
    serde_json::to_value(y).map_err(|e| e.to_string())
}

fn json_to_yaml(j: &Value) -> Result<serde_yaml::Value, String> {
    serde_yaml::to_value(j).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, DshRuntimePaths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = DshRuntimePaths {
            root: dir.path().join(".dsh"),
            settings: dir.path().join(".dsh").join("settings.yaml"),
            credentials: dir.path().join(".dsh").join(".credentials.yaml"),
            prompt: dir.path().join(".dsh").join("AGENTS.md"),
        };
        std::fs::create_dir_all(&paths.root).unwrap();
        (dir, paths)
    }

    #[test]
    fn import_and_apply_roundtrip_preserves_unknown_sections() {
        let (_dir, paths) = setup();
        std::fs::write(
            &paths.settings,
            "unknownTop: keep-me\nllm-pi-ai:\n  providers:\n    deepseek:\n      name: DeepSeek\n      baseUrl: https://api.deepseek.com\nagent-default-model:\n  provider: deepseek\n  model: deepseek-chat\n",
        )
        .unwrap();

        let mut providers = vec![];
        assert_eq!(import_runtime(&paths, &mut providers).unwrap(), 1);
        let p = &providers[0];
        assert_eq!(p.id, "dsh:deepseek");
        assert_eq!(p.name, "DeepSeek");
        assert_eq!(p.settings()["baseUrl"], "https://api.deepseek.com");
        assert!(p.is_applied);

        // Apply an updated record with a new default model.
        let mut rec = p.clone();
        rec.set_settings(&serde_json::json!({
            "name": "DeepSeek",
            "baseUrl": "https://api.deepseek.com",
            "apiKeyEnv": "DEEPSEEK_API_KEY",
            "apiKey": "sk-1",
            "defaultModel": "deepseek-reasoner",
            "reasoningEffort": "high"
        }));
        let files = apply_provider(&paths, &rec).unwrap();
        assert_eq!(files.len(), 2);

        let out = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(out.contains("unknownTop: keep-me"), "unknown section lost");
        assert!(out.contains("provider: deepseek"));
        assert!(out.contains("model: deepseek-reasoner"));
        assert!(out.contains("reasoningEffort: high"));
        assert!(out.contains("baseURL: https://api.deepseek.com"));

        let creds = std::fs::read_to_string(&paths.credentials).unwrap();
        assert!(creds.contains("version: 1"));
        assert!(creds.contains("DEEPSEEK_API_KEY: sk-1"));
    }

    #[test]
    fn flat_credentials_migrate_to_versioned() {
        let (_dir, paths) = setup();
        std::fs::write(&paths.credentials, "OLD_KEY: old-secret\n").unwrap();

        let mut rec = ProviderRecord::new("X", "custom");
        rec.id = "dsh:x".into();
        rec.set_settings(&serde_json::json!({
            "apiKeyEnv": "NEW_KEY", "apiKey": "s1", "defaultModel": "m"
        }));
        apply_provider(&paths, &rec).unwrap();

        let creds = std::fs::read_to_string(&paths.credentials).unwrap();
        assert!(creds.contains("version: 1"), "no version stamp: {creds}");
        assert!(
            creds.contains("OLD_KEY: old-secret"),
            "migration lost old entry"
        );
        assert!(creds.contains("NEW_KEY: s1"));
    }

    #[test]
    fn missing_settings_imports_zero() {
        let (_dir, paths) = setup();
        let mut providers = vec![];
        assert_eq!(import_runtime(&paths, &mut providers).unwrap(), 0);
    }

    #[test]
    fn test_remove_provider_cleans_llm_pi_ai_and_default_model() {
        let (_dir, paths) = setup();
        std::fs::write(
            &paths.settings,
            "llm-pi-ai:\n  providers:\n    to_remove:\n      baseUrl: https://r.com\nagent-default-model:\n  provider: to_remove\n  model: m1\n",
        ).unwrap();

        let removed = remove_provider(&paths, "dsh:to_remove").unwrap();
        assert_eq!(removed.len(), 1);

        let content = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(!content.contains("llm-pi-ai"));
        // Per cc-switch / ai-toolbox parity, deleting a provider must not wipe agent-default-model.
        assert!(content.contains("agent-default-model"));
    }

    #[test]
    fn flat_form_settings_normalize_to_valid_dsh_schema() {
        let (_dir, paths) = setup();
        let mut rec = ProviderRecord::new("DeepSeek Proxy", "custom");
        rec.id = "dsh:deepseek-proxy".into();
        rec.set_settings(&serde_json::json!({
            "baseUrl": "https://proxy.example.com/v1",
            "apiKey": "sk-dsh-1",
            "model": "deepseek-chat"
        }));
        apply_provider(&paths, &rec).unwrap();

        let content = std::fs::read_to_string(&paths.settings).unwrap();
        let parsed: serde_yaml::Value = serde_yaml::from_str(&content).unwrap();
        let p = &parsed["llm-pi-ai"]["providers"]["deepseek-proxy"];
        assert_eq!(p["displayName"].as_str(), Some("DeepSeek Proxy"));
        assert_eq!(p["api"].as_str(), Some("openai-completions"));
        assert_eq!(p["baseURL"].as_str(), Some("https://proxy.example.com/v1"));
        assert_eq!(p["apiKey"].as_str(), Some("sk-dsh-1"));
        assert_eq!(p["models"][0]["id"].as_str(), Some("deepseek-chat"));
        assert_eq!(parsed["agent-default-model"]["provider"].as_str(), Some("deepseek-proxy"));
        assert_eq!(parsed["agent-default-model"]["model"].as_str(), Some("deepseek-chat"));
    }

    #[test]
    fn apply_with_api_key_env_and_options_api_key_keeps_settings_yaml_secret_free() {
        let (_dir, paths) = setup();
        let mut rec = ProviderRecord::new("Env Relay", "custom");
        rec.id = "dsh:env-relay".into();
        rec.set_settings(&serde_json::json!({
            "api": "openai-completions",
            "apiKeyEnv": "MY_DSH_KEY",
            "options": {
                "baseURL": "https://env.example/v1",
                "apiKey": "sk-super-secret-env"
            },
            "defaultModel": "gpt-5.4",
            "models": {
                "gpt-5.4": { "name": "GPT 5.4" }
            }
        }));
        apply_provider(&paths, &rec).unwrap();

        let settings_txt = std::fs::read_to_string(&paths.settings).unwrap();
        let creds_txt = std::fs::read_to_string(&paths.credentials).unwrap();
        assert!(
            !settings_txt.contains("sk-super-secret-env"),
            "settings.yaml must not leak apiKey when apiKeyEnv is set:\n{settings_txt}"
        );
        let parsed: serde_yaml::Value = serde_yaml::from_str(&settings_txt).unwrap();
        assert!(
            parsed["llm-pi-ai"]["providers"]["env-relay"]["options"]
                .get("apiKey")
                .is_none()
        );
        assert!(creds_txt.contains("MY_DSH_KEY: sk-super-secret-env"));
    }

    #[test]
    fn import_runtime_preserves_default_model_and_reasoning_effort() {
        let (_dir, paths) = setup();
        let mut rec = ProviderRecord::new("Multi Model DSH", "custom");
        rec.id = "dsh:multi".into();
        rec.set_settings(&serde_json::json!({
            "api": "openai-responses",
            "options": {
                "baseURL": "https://dsh.example/v1",
                "apiKey": "sk-dsh-multi"
            },
            "defaultModel": "gpt-6.2-astra",
            "reasoningEffort": "max",
            "models": {
                "alpha-first": { "name": "Alpha" },
                "gpt-6.2-astra": { "name": "GPT-6.2 Astra" }
            }
        }));
        apply_provider(&paths, &rec).unwrap();

        let mut imported = Vec::new();
        import_runtime(&paths, &mut imported).unwrap();
        assert_eq!(imported.len(), 1);
        let cfg: Value = serde_json::from_str(&imported[0].settings_config).unwrap();
        assert_eq!(cfg["defaultModel"], "gpt-6.2-astra");
        assert_eq!(cfg["reasoningEffort"], "max");

        // Re-applying the imported record must keep defaultModel and reasoningEffort
        apply_provider(&paths, &imported[0]).unwrap();
        let settings_txt = std::fs::read_to_string(&paths.settings).unwrap();
        let parsed: serde_yaml::Value = serde_yaml::from_str(&settings_txt).unwrap();
        assert_eq!(
            parsed["agent-default-model"]["model"].as_str(),
            Some("gpt-6.2-astra")
        );
        assert_eq!(
            parsed["agent-default-model"]["reasoningEffort"].as_str(),
            Some("max")
        );
    }

    #[test]
    fn credentials_null_refs_does_not_drop_secret_and_cordis_patch_upserts() {
        let (_dir, paths) = setup();
        std::fs::write(
            &paths.credentials,
            "version: 1\nrefs: null\nrecords:\n  login: keep\n",
        )
        .unwrap();
        let patch_path = paths.root.join("profiles").join("web").join("cordis.patch.yml");
        std::fs::create_dir_all(patch_path.parent().unwrap()).unwrap();
        std::fs::write(&patch_path, "- id: other-plugin\n  config: {}\n").unwrap();

        let mut rec = ProviderRecord::new("DSH Relay", "custom");
        rec.id = "dsh:relay".into();
        rec.set_settings(&serde_json::json!({
            "displayName": "DSH Relay",
            "api": "openai-completions",
            "baseURL": "https://dsh.example/v1",
            "apiKeyEnv": "DSH_RELAY_KEY",
            "apiKey": "sk-dsh-secret",
            "models": [{ "id": "deepseek-chat", "contextWindow": 64000 }]
        }));
        apply_provider(&paths, &rec).unwrap();

        let creds: serde_yaml::Value =
            serde_yaml::from_str(&std::fs::read_to_string(&paths.credentials).unwrap()).unwrap();
        assert_eq!(creds["refs"]["DSH_RELAY_KEY"].as_str(), Some("sk-dsh-secret"));
        assert_eq!(creds["records"]["login"].as_str(), Some("keep"));

        let patch: serde_yaml::Value =
            serde_yaml::from_str(&std::fs::read_to_string(&patch_path).unwrap()).unwrap();
        let llm = patch
            .as_sequence()
            .unwrap()
            .iter()
            .find(|v| v.get("id").and_then(|x| x.as_str()) == Some("llm-pi-ai"))
            .unwrap();
        assert_eq!(
            llm["config"]["providers"]["relay"]["baseURL"].as_str(),
            Some("https://dsh.example/v1")
        );
    }
}

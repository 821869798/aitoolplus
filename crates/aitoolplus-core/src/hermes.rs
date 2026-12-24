//! Hermes Agent runtime adapter.
//!
//! Schema (from ai-toolbox `coding/hermes/AGENTS.md`):
//! - root: DB custom > `HERMES_HOME` env > platform default `~/.hermes`
//! - single `config.yaml` is the ONLY source of truth:
//!   - `custom_providers.<id>`: name/base_url/api_key/model/… credentials inline
//!   - top-level `model`: default model selection
//!   - `memory.enabled` + other settings
//! - prompt: `<root>/SOUL.md`
//! - memory: `<root>/memories/MEMORY.md` + `<root>/memories/USER.md`

use std::path::PathBuf;

use serde_json::Value;

use crate::paths::Paths;
use crate::providers::ProviderRecord;
use crate::tools::ToolId;

pub struct HermesRuntimePaths {
    pub root: PathBuf,
    pub config: PathBuf,
    pub prompt: PathBuf,
    pub memory_dir: PathBuf,
}

impl HermesRuntimePaths {
    pub fn from_paths(paths: &Paths) -> Self {
        let root = hermes_root(paths);
        Self {
            config: root.join("config.yaml"),
            prompt: root.join("SOUL.md"),
            memory_dir: root.join("memories"),
            root,
        }
    }
}

pub fn hermes_root(paths: &Paths) -> PathBuf {
    if let Some(dir) = paths.tool_roots.get(&ToolId::Hermes) {
        return dir.clone();
    }
    if let Ok(env) = std::env::var("HERMES_HOME")
        && !env.is_empty()
    {
        return PathBuf::from(env);
    }
    #[cfg(target_os = "windows")]
    {
        let local_base = if crate::paths::home_dir().as_deref() == Some(paths.home.as_path()) {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| paths.home.join("AppData").join("Local"))
        } else {
            paths.home.join("AppData").join("Local")
        };
        let local_dir = local_base.join("hermes");
        if local_dir.exists() || !paths.home.join(".hermes").exists() {
            return local_dir;
        }
    }
    paths.home.join(".hermes")
}

fn deduplicate_top_level_yaml_keys(raw: &str) -> String {
    let mut blocks: Vec<(Option<String>, String)> = Vec::new();
    let mut cur_key: Option<String> = None;
    let mut cur_buf = String::new();
    for line in raw.split_inclusive('\n') {
        let is_top_key = !line.starts_with(' ')
            && !line.starts_with('\t')
            && !line.starts_with('#')
            && !line.starts_with('-')
            && !line.trim().is_empty()
            && line.contains(':');
        if is_top_key {
            if !cur_buf.is_empty() {
                blocks.push((cur_key.take(), std::mem::take(&mut cur_buf)));
            }
            let k = line.split(':').next().unwrap_or("").trim().to_string();
            cur_key = Some(k);
        }
        cur_buf.push_str(line);
    }
    if !cur_buf.is_empty() {
        blocks.push((cur_key, cur_buf));
    }
    let mut last_idx = std::collections::HashMap::new();
    for (idx, (k, _)) in blocks.iter().enumerate() {
        if let Some(ks) = k {
            last_idx.insert(ks.clone(), idx);
        }
    }
    let mut out = String::with_capacity(raw.len());
    for (idx, (k, text)) in blocks.into_iter().enumerate() {
        match k {
            Some(ks) if last_idx.get(&ks) != Some(&idx) => continue,
            _ => out.push_str(&text),
        }
    }
    out
}

fn read_config(paths: &HermesRuntimePaths) -> Result<serde_yaml::Value, String> {
    if !paths.config.exists() {
        return Ok(serde_yaml::Value::Mapping(Default::default()));
    }
    let raw = std::fs::read_to_string(&paths.config)
        .map_err(|e| format!("read {}: {e}", paths.config.display()))?;
    if raw.trim().is_empty() {
        return Ok(serde_yaml::Value::Mapping(Default::default()));
    }
    let cleaned = deduplicate_top_level_yaml_keys(&raw);
    serde_yaml::from_str(&cleaned).map_err(|e| format!("parse config.yaml: {e}"))
}

fn write_config_atomic(paths: &HermesRuntimePaths, doc: &serde_yaml::Value) -> Result<(), String> {
    let text = serde_yaml::to_string(doc).map_err(|e| e.to_string())?;
    if let Some(parent) = paths.config.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if paths.config.exists() {
        let _ = std::fs::copy(&paths.config, paths.config.with_extension("yaml.bak"));
    }
    let tmp = paths.config.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &paths.config).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn slug_key(raw: &str) -> String {
    let key: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = key.trim_matches('-').to_lowercase();
    if trimmed.is_empty() {
        raw.trim().to_lowercase()
    } else {
        trimmed
    }
}

fn normalize_provider_json_for_hermes(incoming: &mut Value) {
    const KEY_ALIASES: &[(&str, &str)] = &[
        ("baseUrl", "base_url"),
        ("apiKey", "api_key"),
        ("apiMode", "api_mode"),
        ("maxTokens", "max_tokens"),
        ("contextLength", "context_length"),
    ];
    let Some(obj) = incoming.as_object_mut() else {
        return;
    };
    for (from, to) in KEY_ALIASES {
        if let Some(val) = obj.remove(*from) {
            obj.entry((*to).to_string()).or_insert(val);
        }
    }
}

/// Import `custom_providers` entries (standard YAML sequence or legacy mapping) into UI records.
pub fn import_runtime(
    paths: &HermesRuntimePaths,
    providers: &mut Vec<ProviderRecord>,
) -> Result<usize, String> {
    let doc = read_config(paths)?;
    let Some(raw_custom) = doc.get("custom_providers") else {
        return Ok(0);
    };

    let entries: Vec<(String, Value)> = if let Some(seq) = raw_custom.as_sequence() {
        seq.iter()
            .filter_map(|item| {
                let json = serde_json::to_value(item).ok()?;
                let name = json
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())?
                    .to_string();
                Some((slug_key(&name), json))
            })
            .collect()
    } else if let Some(map) = raw_custom.as_mapping() {
        map.iter()
            .filter_map(|(k, v)| {
                let key = k.as_str()?;
                let mut json = serde_json::to_value(v).ok()?;
                if let Some(obj) = json.as_object_mut() {
                    obj.entry("name")
                        .or_insert_with(|| Value::String(key.to_string()));
                }
                Some((slug_key(key), json))
            })
            .collect()
    } else {
        return Ok(0);
    };

    let default_provider = doc
        .get("model")
        .and_then(|v| v.get("provider"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let default_model = doc
        .get("model")
        .and_then(|v| v.get("default").or_else(|| v.get("model")))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let mut added = 0;
    let mut next = providers.iter().map(|p| p.sort_index).max().unwrap_or(-1);
    for (key, json) in entries {
        let name = json
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&key)
            .to_string();

        let stable_id = format!("hermes:{key}");
        let is_applied = default_provider
            .as_deref()
            .is_some_and(|dp| dp == name || dp == key || slug_key(dp) == key);
        if let Some(record) = providers.iter_mut().find(|p| p.id == stable_id) {
            record.name = name.clone();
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
    let _ = default_model;
    Ok(added)
}

pub fn set_provider_enabled(
    paths: &HermesRuntimePaths,
    provider: &ProviderRecord,
    enabled: bool,
) -> Result<Vec<PathBuf>, String> {
    if enabled {
        apply_provider(paths, provider)
    } else {
        let settings_name = provider
            .settings()
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let mut candidates: Vec<&str> = vec![&provider.id];
        if !provider.name.trim().is_empty() {
            candidates.push(provider.name.trim());
        }
        if let Some(ref sn) = settings_name {
            candidates.push(sn.as_str());
        }
        remove_provider_by_candidates(paths, &candidates)
    }
}

/// Apply a provider: upsert into `custom_providers` YAML sequence (`[{ name, ... }]`)
/// and update `model.provider` + `model.default`, preserving unrelated fields.
pub fn apply_provider(
    paths: &HermesRuntimePaths,
    provider: &ProviderRecord,
) -> Result<Vec<PathBuf>, String> {
    let key = provider
        .id
        .strip_prefix("hermes:")
        .unwrap_or(&provider.id);

    let mut doc = read_config(paths)?;
    if !matches!(doc, serde_yaml::Value::Mapping(_)) {
        return Err("config.yaml root must be a mapping".into());
    }

    let mut incoming: Value = serde_json::from_str(&provider.settings_config)
        .map_err(|e| format!("invalid provider JSON: {e}"))?;
    normalize_provider_json_for_hermes(&mut incoming);

    let entry_name = incoming
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            if !provider.name.trim().is_empty() {
                provider.name.trim().to_string()
            } else {
                key.to_string()
            }
        });
    let mut first_model_id: Option<String> = incoming
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    if let Some(obj) = incoming.as_object_mut() {
        obj.insert("name".into(), Value::String(entry_name.clone()));
        obj.remove("_providerKey");
        obj.remove("api");
        if let Some(arr) = obj.get("models").and_then(Value::as_array).cloned() {
            let mut models_dict = serde_json::Map::new();
            for item in arr {
                let Some(mid) = item
                    .get("id")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if first_model_id.is_none() {
                    first_model_id = Some(mid.to_string());
                }
                let mut m_entry = item.as_object().cloned().unwrap_or_default();
                m_entry.remove("id");
                if let Some(cw) = item
                    .get("context_length")
                    .or_else(|| item.get("contextWindow"))
                    .and_then(Value::as_u64)
                    .filter(|&n| n > 0)
                {
                    m_entry.remove("contextWindow");
                    m_entry.insert("context_length".into(), Value::Number(cw.into()));
                }
                models_dict.insert(mid.to_string(), Value::Object(m_entry));
            }
            if !models_dict.is_empty() {
                obj.insert("models".into(), Value::Object(models_dict));
            } else {
                obj.remove("models");
            }
        } else if let Some(dict) = obj.get("models").and_then(Value::as_object) {
            if first_model_id.is_none() {
                first_model_id = dict.keys().next().cloned();
            }
        }
        if let Some(ref fm) = first_model_id {
            if !obj.get("model").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
                obj.insert("model".into(), Value::String(fm.clone()));
            }
            let has_nonempty_dict = obj
                .get("models")
                .and_then(Value::as_object)
                .is_some_and(|m| !m.is_empty());
            if !has_nonempty_dict {
                obj.insert("models".into(), serde_json::json!({ fm.clone(): {} }));
            }
        }
    }

    let mut yaml_value = serde_yaml::to_value(&incoming).map_err(|e| e.to_string())?;
    let entry_slug = slug_key(&entry_name);
    let key_slug = slug_key(key);

    if let Some(map) = doc.as_mapping_mut() {
        let mut seq: Vec<serde_yaml::Value> = match map.get(&serde_yaml::Value::String("custom_providers".into())) {
            Some(serde_yaml::Value::Sequence(seq)) => seq.clone(),
            Some(serde_yaml::Value::Mapping(m)) => m
                .iter()
                .map(|(k, v)| {
                    let mut item = v.clone();
                    if let (Some(ks), serde_yaml::Value::Mapping(im)) = (k.as_str(), &mut item) {
                        im.entry(serde_yaml::Value::String("name".into()))
                            .or_insert_with(|| serde_yaml::Value::String(ks.to_string()));
                    }
                    item
                })
                .collect(),
            _ => Vec::new(),
        };

        let prev_key_slug = provider
            .settings()
            .get("_providerKey")
            .and_then(Value::as_str)
            .map(slug_key);
        let matches_entry = |item: &serde_yaml::Value| {
            item.get("name")
                .and_then(|v| v.as_str())
                .is_some_and(|n| {
                    let n_slug = slug_key(n);
                    n == entry_name
                        || n == key
                        || n_slug == entry_slug
                        || n_slug == key_slug
                        || prev_key_slug.as_deref() == Some(n_slug.as_str())
                })
        };
        if let Some(existing) = seq.iter_mut().find(|item| matches_entry(item)) {
            // Preserve only non-managed extra keys; never resurrect cleared api_key/headers/base_url/api_mode/model/models.
            const MANAGED_KEYS: &[&str] = &[
                "name",
                "base_url",
                "api_key",
                "api_mode",
                "headers",
                "model",
                "models",
            ];
            if let (Some(existing_map), serde_yaml::Value::Mapping(new_map)) =
                (existing.as_mapping(), &mut yaml_value)
            {
                for (k, v) in existing_map {
                    let is_managed = k.as_str().is_some_and(|ks| MANAGED_KEYS.contains(&ks));
                    if !is_managed {
                        new_map.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                }
            }
            *existing = yaml_value;
        } else {
            seq.push(yaml_value);
        }

        map.insert(
            serde_yaml::Value::String("custom_providers".into()),
            serde_yaml::Value::Sequence(seq),
        );

        // Preserve unrelated `model:` fields; only update `model.provider`/`model.default` when
        // unset or when updating the currently selected provider (do not hijack on secondary applies).
        let mut model_map = map
            .get(&serde_yaml::Value::String("model".into()))
            .and_then(|v| v.as_mapping())
            .cloned()
            .unwrap_or_default();
        let cur_prov = model_map
            .get(&serde_yaml::Value::String("provider".into()))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let should_update_default = cur_prov.is_empty()
            || cur_prov == entry_name
            || cur_prov == key
            || slug_key(&cur_prov) == entry_slug
            || slug_key(&cur_prov) == key_slug
            || prev_key_slug.as_deref() == Some(slug_key(&cur_prov).as_str());
        if should_update_default {
            model_map.insert(
                serde_yaml::Value::String("provider".into()),
                serde_yaml::Value::String(entry_name),
            );
            if let Some(model) = first_model_id {
                model_map.insert(
                    serde_yaml::Value::String("default".into()),
                    serde_yaml::Value::String(model),
                );
                model_map.remove(&serde_yaml::Value::String("model".into()));
            }
            map.insert(
                serde_yaml::Value::String("model".into()),
                serde_yaml::Value::Mapping(model_map),
            );
        }
    }

    write_config_atomic(paths, &doc)?;
    Ok(vec![paths.config.clone()])
}

/// Remove a provider from Hermes config.yaml custom_providers.
pub fn remove_provider(
    paths: &HermesRuntimePaths,
    provider_id: &str,
) -> Result<Vec<PathBuf>, String> {
    remove_provider_by_candidates(paths, &[provider_id])
}

fn remove_provider_by_candidates(
    paths: &HermesRuntimePaths,
    raw_candidates: &[&str],
) -> Result<Vec<PathBuf>, String> {
    let candidates: Vec<(String, String)> = raw_candidates
        .iter()
        .map(|raw| raw.strip_prefix("hermes:").unwrap_or(raw).trim())
        .filter(|s| !s.is_empty())
        .map(|s| (s.to_string(), slug_key(s)))
        .collect();
    if candidates.is_empty() {
        return Ok(vec![]);
    }
    let matches_any = |target: &str| {
        let t_slug = slug_key(target);
        candidates
            .iter()
            .any(|(raw, slug)| target == raw || (!slug.is_empty() && t_slug == *slug))
    };

    let mut doc = read_config(paths)?;
    let mut changed = false;
    let mut removed_names: Vec<String> = candidates.iter().map(|(raw, _)| raw.clone()).collect();

    if let Some(map) = doc.as_mapping_mut() {
        let custom_key = serde_yaml::Value::String("custom_providers".into());
        match map.get_mut(&custom_key) {
            Some(serde_yaml::Value::Sequence(seq)) => {
                let before = seq.len();
                seq.retain(|item| {
                    let matched = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .is_some_and(|n| {
                            let match_flag = matches_any(n);
                            if match_flag {
                                removed_names.push(n.to_string());
                            }
                            match_flag
                        });
                    !matched
                });
                if seq.len() != before {
                    changed = true;
                }
            }
            Some(serde_yaml::Value::Mapping(custom)) => {
                let rm_keys: Vec<serde_yaml::Value> = custom
                    .keys()
                    .filter(|k| k.as_str().is_some_and(matches_any))
                    .cloned()
                    .collect();
                for k in rm_keys {
                    if let Some(ks) = k.as_str() {
                        removed_names.push(ks.to_string());
                    }
                    if custom.remove(&k).is_some() {
                        changed = true;
                    }
                }
            }
            _ => {}
        }
        if let Some(model) = map
            .get_mut(&serde_yaml::Value::String("model".into()))
            .and_then(|v| v.as_mapping_mut())
        {
            if model
                .get(&serde_yaml::Value::String("provider".into()))
                .and_then(|v| v.as_str())
                .is_some_and(|p| matches_any(p) || removed_names.iter().any(|rn| rn == p))
            {
                model.remove(&serde_yaml::Value::String("provider".into()));
                model.remove(&serde_yaml::Value::String("default".into()));
                if model.is_empty() {
                    map.remove(&serde_yaml::Value::String("model".into()));
                }
                changed = true;
            }
        }
    }

    if changed {
        write_config_atomic(paths, &doc)?;
        Ok(vec![paths.config.clone()])
    } else {
        Ok(vec![])
    }
}

/// Merge top-level common/other settings into config.yaml, preserving the
/// runtime provider and unknown sections.
pub fn merge_other_settings(
    paths: &HermesRuntimePaths,
    settings: &serde_json::Value,
) -> Result<(), String> {
    if !settings.is_object() {
        return Err("Hermes common config must be a JSON object".into());
    }
    let mut current = read_config(paths)?;
    let mut overlay = serde_yaml::to_value(settings).map_err(|error| error.to_string())?;
    if let Some(omap) = overlay.as_mapping_mut() {
        for protected in [
            "model",
            "custom_providers",
            "providers",
            "mcp_servers",
            "_config_version",
        ] {
            omap.remove(&serde_yaml::Value::String(protected.into()));
        }
    }
    merge_yaml(&mut current, &overlay);
    write_config_atomic(paths, &current)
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

/// Memory files: read/write MEMORY.md and USER.md content.
pub fn read_memory(paths: &HermesRuntimePaths, which: &str) -> Result<String, String> {
    let file = match which {
        "memory" => paths.memory_dir.join("MEMORY.md"),
        "user" => paths.memory_dir.join("USER.md"),
        _ => return Err(format!("unknown memory file: {which}")),
    };
    if !file.exists() {
        return Ok(String::new());
    }
    std::fs::read_to_string(&file).map_err(|e| e.to_string())
}

pub fn write_memory(paths: &HermesRuntimePaths, which: &str, content: &str) -> Result<(), String> {
    let file = match which {
        "memory" => paths.memory_dir.join("MEMORY.md"),
        "user" => paths.memory_dir.join("USER.md"),
        _ => return Err(format!("unknown memory file: {which}")),
    };
    std::fs::create_dir_all(&paths.memory_dir).map_err(|e| e.to_string())?;
    std::fs::write(&file, content).map_err(|e| e.to_string())
}

/// The `memory.memory_enabled` switch (with fallback read for legacy `memory.enabled`).
/// Real Hermes defaults to `true` when unset.
pub fn memory_enabled(paths: &HermesRuntimePaths) -> Result<bool, String> {
    let doc = read_config(paths)?;
    Ok(doc
        .get("memory")
        .and_then(|v| v.get("memory_enabled").or_else(|| v.get("enabled")))
        .and_then(|v| v.as_bool())
        .unwrap_or(true))
}

pub fn set_memory_enabled(paths: &HermesRuntimePaths, on: bool) -> Result<(), String> {
    let mut doc = read_config(paths)?;
    if let Some(map) = doc.as_mapping_mut() {
        let mut mem = serde_yaml::Value::Mapping(Default::default());
        if let Some(existing) = map.get(serde_yaml::Value::String("memory".into())) {
            mem = existing.clone();
        }
        if let Some(m) = mem.as_mapping_mut() {
            m.remove(&serde_yaml::Value::String("enabled".into()));
            m.insert(
                serde_yaml::Value::String("memory_enabled".into()),
                serde_yaml::Value::Bool(on),
            );
        }
        map.insert(serde_yaml::Value::String("memory".into()), mem);
    }
    write_config_atomic(paths, &doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, HermesRuntimePaths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = HermesRuntimePaths {
            root: dir.path().join(".hermes"),
            config: dir.path().join(".hermes").join("config.yaml"),
            prompt: dir.path().join(".hermes").join("SOUL.md"),
            memory_dir: dir.path().join(".hermes").join("memories"),
        };
        std::fs::create_dir_all(&paths.root).unwrap();
        (dir, paths)
    }

    #[test]
    fn import_and_apply_roundtrip() {
        let (_dir, paths) = setup();
        std::fs::write(
            &paths.config,
            "agent:\n  name: hermes\nmodel:\n  provider: Alpha\n  model: m1\ncustom_providers:\n  - name: Alpha\n    base_url: https://a/v1\n    api_key: k1\nunknown:\n  keep: true\n",
        )
        .unwrap();

        let mut providers = vec![];
        assert_eq!(import_runtime(&paths, &mut providers).unwrap(), 1);
        let p = &providers[0];
        assert_eq!(p.id, "hermes:alpha");
        assert_eq!(p.name, "Alpha");
        assert!(p.is_applied);

        let mut rec = p.clone();
        rec.set_settings(&serde_json::json!({
            "name": "Alpha", "base_url": "https://a/v1", "api_key": "k1", "model": "m2"
        }));
        let files = apply_provider(&paths, &rec).unwrap();
        assert_eq!(files.len(), 1);

        let out = std::fs::read_to_string(&paths.config).unwrap();
        let parsed: serde_yaml::Value = serde_yaml::from_str(&out).unwrap();
        assert!(parsed["custom_providers"].is_sequence(), "custom_providers must be a YAML sequence: {out}");
        assert_eq!(parsed["custom_providers"][0]["name"].as_str(), Some("Alpha"));
        assert_eq!(parsed["unknown"]["keep"].as_bool(), Some(true));
        assert_eq!(parsed["model"]["provider"].as_str(), Some("Alpha"));
        assert_eq!(parsed["model"]["default"].as_str(), Some("m2"));
        assert_eq!(parsed["custom_providers"][0]["base_url"].as_str(), Some("https://a/v1"));
        assert_eq!(parsed["custom_providers"][0]["model"].as_str(), Some("m2"));
        assert!(parsed["custom_providers"][0]["models"]["m2"].is_mapping());
    }

    #[test]
    fn memory_roundtrip() {
        let (_dir, paths) = setup();
        assert_eq!(read_memory(&paths, "memory").unwrap(), "");
        write_memory(&paths, "memory", "# notes\n").unwrap();
        assert_eq!(read_memory(&paths, "memory").unwrap(), "# notes\n");

        write_memory(&paths, "user", "# user\n").unwrap();
        assert!(read_memory(&paths, "user").unwrap().contains("user"));

        assert!(memory_enabled(&paths).unwrap());
        set_memory_enabled(&paths, false).unwrap();
        assert!(!memory_enabled(&paths).unwrap());
        set_memory_enabled(&paths, true).unwrap();
        assert!(memory_enabled(&paths).unwrap());
        // existing memory content preserved after toggle
        assert!(read_memory(&paths, "memory").unwrap().contains("notes"));
    }

    #[test]
    fn missing_config_imports_zero() {
        let (_dir, paths) = setup();
        let mut providers = vec![];
        assert_eq!(import_runtime(&paths, &mut providers).unwrap(), 0);
    }

    #[test]
    fn test_remove_provider_cleans_custom_providers_and_model() {
        let (_dir, paths) = setup();
        std::fs::write(
            &paths.config,
            "custom_providers:\n  - name: Remove\n    base_url: https://r\n  - name: Keep\n    base_url: https://k\nmodel:\n  provider: Remove\n  model: m1\n",
        ).unwrap();

        let removed = remove_provider(&paths, "hermes:remove").unwrap();
        assert_eq!(removed.len(), 1);

        let content = std::fs::read_to_string(&paths.config).unwrap();
        assert!(!content.contains("Remove"));
        assert!(content.contains("Keep"));
        assert!(!content.contains("provider: Remove"));
    }

    #[test]
    fn disable_provider_with_space_in_display_name_removes_entry_from_config() {
        let (_dir, paths) = setup();
        // UI builds ID `hermes:myrelay` (spaces stripped) while config entry name is `"My Relay"`.
        let mut rec = ProviderRecord::new("My Relay", "custom");
        rec.id = "hermes:myrelay".into();
        rec.set_settings(&serde_json::json!({
            "name": "My Relay",
            "base_url": "https://relay.example/v1",
            "api_key": "sk-relay",
            "model": "gpt-5.4"
        }));
        apply_provider(&paths, &rec).unwrap();

        let applied = std::fs::read_to_string(&paths.config).unwrap();
        assert!(applied.contains("My Relay"));

        set_provider_enabled(&paths, &rec, false).unwrap();
        let after = std::fs::read_to_string(&paths.config).unwrap();
        assert!(
            !after.contains("My Relay"),
            "disabling My Relay with id hermes:myrelay must remove it from config.yaml:\n{after}"
        );
        assert!(
            !after.contains("model:"),
            "active model section referencing My Relay must be removed:\n{after}"
        );
    }
}

//! Skills: central-repo management with per-tool sync (mirrors ai-toolbox
//! `coding/skills`).
//!
//! Architecture (from upstream AGENTS.md):
//! - ONE authoritative central repo path (`skill_settings:skills.central_repo_path`,
//!   fallback `app_data_dir/skills`); preferences never act as a second source
//! - Skill records live in the DB; the central repo holds the content
//! - Each skill lists `enabled_tools`; sync writes to each tool's skills dir
//!   via its adapter (path + mode), recording `SkillTarget` sync_details
//! - `status` = content/sync health (ok|error|pending);
//!   `management_enabled` = AI Toolbox's own management flag (distinct)
//! - Supported tools & their install modes: claude_code / codex / pi / opencode
//!   / oh_my_pi (symlink on unix, junction/copy on Windows), kimi (symlink)

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::Paths;
use crate::tools::ToolId;

pub const DEFAULT_CENTRAL_DIR: &str = "skills";
pub const DISABLED_SUFFIX: &str = ".disabled";

// ---------------------------------------------------------------------------
// Types (upstream parity)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub id: String,
    pub name: String,
    /// "local" | "import" | "central" | "git"
    #[serde(default = "default_source_type")]
    pub source_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_subpath: Option<String>,
    /// Central-repo relative path for this skill.
    pub central_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<i64>,
    /// ok | error | pending
    #[serde(default = "default_status")]
    pub status: String,
    pub sort_index: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_note: Option<String>,
    /// AI Toolbox management flag (distinct from `status`).
    #[serde(default = "default_true")]
    pub management_enabled: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Tool keys this skill is enabled for.
    #[serde(default)]
    pub enabled_tools: Vec<String>,
    /// Per-tool sync state: { tool: { targetPath, mode, status, syncedAt, errorMessage } }
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_details: Option<Value>,
    /// Optional cached description parsed from SKILL.md frontmatter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional tool key where this skill originally came from ("agents", "claude_code", etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_tool: Option<String>,
}

fn default_source_type() -> String {
    "central".into()
}
fn default_status() -> String {
    "ok".into()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDocument {
    pub filename: String,
    pub content: String,
    pub truncated: bool,
}

impl Skill {
    pub fn new(name: impl Into<String>, central_path: impl Into<String>) -> Self {
        let now = now_ms();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            source_type: "central".into(),
            source_ref: None,
            source_subpath: None,
            central_path: central_path.into(),
            content_hash: None,
            created_at: now,
            updated_at: now,
            last_sync_at: None,
            status: "ok".into(),
            sort_index: 0,
            user_group: None,
            user_note: None,
            management_enabled: true,
            tags: vec![],
            enabled_tools: vec![],
            sync_details: None,
            description: None,
            origin_tool: None,
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = now_ms();
    }

    pub fn is_enabled_in(&self, tool: ToolId) -> bool {
        self.enabled_tools.iter().any(|k| k == tool.key())
    }

    pub fn get_description(&self, repo_path: &Path) -> Option<String> {
        if let Some(desc) = &self.description {
            if !desc.trim().is_empty() {
                return Some(desc.clone());
            }
        }
        read_skill_description(&repo_path.join(&self.central_path))
    }

    fn record_target(&mut self, target: &SkillTarget) {
        let mut map = self
            .sync_details
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        map.insert(
            target.tool.clone(),
            serde_json::to_value(target).unwrap_or(Value::Null),
        );
        self.sync_details = Some(Value::Object(map));
        self.touch();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillTarget {
    pub tool: String,
    pub target_path: String,
    /// symlink | junction | copy
    pub mode: String,
    /// ok | error | pending
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// Preferences (never a second source of truth for the repo path).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPreferences {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_tools: Option<Vec<String>>,
    #[serde(default = "default_view_mode")]
    pub default_view_mode: String,
    #[serde(default)]
    pub show_skills_in_tray: bool,
    #[serde(default)]
    pub auto_update_enabled: bool,
}

fn default_view_mode() -> String {
    "flat".into()
}

/// GitHub Skill 仓库配置（对齐 cc-switch）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillRepo {
    pub owner: String,
    pub name: String,
    #[serde(default = "default_main_branch")]
    pub branch: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_main_branch() -> String {
    "main".to_string()
}

pub fn default_skill_repos() -> Vec<SkillRepo> {
    vec![
        SkillRepo {
            owner: "vercel-labs".to_string(),
            name: "skills".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "vercel-labs".to_string(),
            name: "agent-browser".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "vercel-labs".to_string(),
            name: "agent-skills".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "anthropics".to_string(),
            name: "skills".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "anthropics".to_string(),
            name: "claude-plugins-official".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "tencent".to_string(),
            name: "browserskill".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "mattpocock".to_string(),
            name: "skills".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "ComposioHQ".to_string(),
            name: "awesome-claude-skills".to_string(),
            branch: "master".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "stellarlinkco".to_string(),
            name: "myclaude".to_string(),
            branch: "master".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "JimLiu".to_string(),
            name: "baoyu-skills".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "github".to_string(),
            name: "awesome-copilot".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
        SkillRepo {
            owner: "claude-office-skills".to_string(),
            name: "skills".to_string(),
            branch: "main".to_string(),
            enabled: true,
        },
    ]
}

/// The single authoritative central repo path.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub central_repo_path: Option<String>,
    #[serde(default)]
    pub preferences: SkillPreferences,
    #[serde(default = "default_skill_repos")]
    pub repos: Vec<SkillRepo>,
}

impl Default for SkillSettings {
    fn default() -> Self {
        Self {
            central_repo_path: None,
            preferences: SkillPreferences::default(),
            repos: default_skill_repos(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeletedSkillTombstone {
    pub name: String,
    pub deleted_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreSkillSyncReport {
    pub deleted_from_disk: Vec<String>,
    pub preserved_local: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SkillsStore {
    #[serde(default)]
    pub skills: Vec<Skill>,
    #[serde(default)]
    pub groups: Vec<SkillGroupRecord>,
    #[serde(default)]
    pub settings: SkillSettings,
    #[serde(default, rename = "deletedSkills", skip_serializing_if = "Vec::is_empty")]
    pub deleted_skills: Vec<DeletedSkillTombstone>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillGroupRecord {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub sort_index: i32,
    pub created_at: i64,
    pub updated_at: i64,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

// ---------------------------------------------------------------------------
pub fn parse_skill_md_frontmatter(path: &Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (None, None);
    };
    parse_frontmatter_text(&text)
}

pub fn parse_frontmatter_text(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }

    let mut name = None;
    let mut description = None;
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if let Some(value) = trimmed.strip_prefix("name:") {
            let v = normalize_scalar(value);
            if !v.is_empty() {
                name = Some(v);
            }
        } else if let Some(value) = trimmed.strip_prefix("description:") {
            let v = normalize_scalar(value);
            if is_block_scalar_indicator(&v) {
                if let Some(block) = collect_block_scalar(&mut lines) {
                    if !block.is_empty() {
                        description = Some(block);
                    }
                }
            } else if !v.is_empty() {
                description = Some(v);
            }
        }
    }
    (name, description)
}

fn normalize_scalar(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

fn is_block_scalar_indicator(value: &str) -> bool {
    let v = value.trim();
    v.starts_with('|') || v.starts_with('>')
}

fn collect_block_scalar<'a>(lines: &mut std::str::Lines<'a>) -> Option<String> {
    let mut content_lines: Vec<String> = Vec::new();
    for line in lines.by_ref() {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if !line.starts_with(|c: char| c.is_whitespace()) && !trimmed.is_empty() {
            break;
        }
        content_lines.push(trimmed.to_string());
    }
    while content_lines.last().map(|s| s.is_empty()).unwrap_or(false) {
        content_lines.pop();
    }
    if content_lines.iter().all(|s| s.is_empty()) {
        return None;
    }
    Some(content_lines.join("\n").trim().to_string())
}

pub fn read_skill_description(skill_dir: &Path) -> Option<String> {
    let candidates = ["SKILL.md", "skill.md", "README.md"];
    for name in candidates {
        let file = skill_dir.join(name);
        if file.is_file() {
            if let Some(desc) = parse_skill_md_frontmatter(&file).1 {
                return Some(desc);
            }
        }
    }
    None
}

const SKILL_DOCUMENT_READ_CAP_BYTES: usize = 128 * 1024;

pub fn read_skill_documents(skill_dir: &Path) -> Vec<SkillDocument> {
    let candidates = ["SKILL.md", "skill.md", "README.md", "readme.md"];
    let mut docs = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for name in candidates {
        let file_path = skill_dir.join(name);
        if !file_path.is_file() {
            continue;
        }
        let canonical_name = if name.eq_ignore_ascii_case("skill.md") {
            "SKILL.md".to_string()
        } else {
            "README.md".to_string()
        };
        if seen.contains(&canonical_name) {
            continue;
        }
        seen.insert(canonical_name.clone());

        if let Ok(bytes) = std::fs::read(&file_path) {
            let truncated = bytes.len() > SKILL_DOCUMENT_READ_CAP_BYTES;
            let slice = if truncated {
                &bytes[..SKILL_DOCUMENT_READ_CAP_BYTES]
            } else {
                &bytes[..]
            };
            docs.push(SkillDocument {
                filename: canonical_name,
                content: String::from_utf8_lossy(slice).into_owned(),
                truncated,
            });
        }
    }
    docs
}

pub fn set_management_enabled(store: &mut SkillsStore, id: &str, enabled: bool) -> bool {
    if let Some(skill) = store.skills.iter_mut().find(|s| s.id == id) {
        skill.management_enabled = enabled;
        skill.touch();
        return true;
    }
    false
}

pub fn update_metadata(
    store: &mut SkillsStore,
    id: &str,
    user_group: Option<String>,
    user_note: Option<String>,
    tags: Option<Vec<String>>,
) -> bool {
    if let Some(skill) = store.skills.iter_mut().find(|s| s.id == id) {
        if let Some(group) = user_group {
            skill.user_group = if group.trim().is_empty() { None } else { Some(group.trim().to_string()) };
        }
        if let Some(note) = user_note {
            skill.user_note = if note.trim().is_empty() { None } else { Some(note.trim().to_string()) };
        }
        if let Some(t) = tags {
            skill.tags = t;
        }
        skill.touch();
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// Central repo resolution (single source of truth)
// ---------------------------------------------------------------------------

pub fn central_repo_path(settings: &SkillSettings, paths: &Paths) -> PathBuf {
    settings
        .central_repo_path
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths.app_data.join(DEFAULT_CENTRAL_DIR))
}

/// Enumerate central-repo skills as records (idempotent by name).
pub fn scan_central(store: &mut SkillsStore, paths: &Paths) -> usize {
    prune_expired_tombstones(store, now_ms());
    deduplicate_skills(store);
    let repo = central_repo_path(&store.settings, paths);
    let mut added = 0;
    let mut next = store
        .skills
        .iter()
        .map(|s| s.sort_index)
        .max()
        .unwrap_or(-1);

    let entries = match std::fs::read_dir(&repo) {
        Ok(e) => e,
        Err(_) => return 0,
    };
    let mut names: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter_map(|p| {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())?
                .trim_end_matches(DISABLED_SUFFIX)
                .to_string();
            Some((name, p))
        })
        .collect();
    names.sort();

    for (name, dir) in names {
        if should_skip_tombstoned_dir(store, &name, &dir) {
            continue;
        }
        let desc = read_skill_description(&dir);
        if let Some(existing) = store
            .skills
            .iter_mut()
            .find(|s| s.name.eq_ignore_ascii_case(&name) || s.central_path.eq_ignore_ascii_case(&name))
        {
            // refresh central path + hash fields only
            existing.central_path = name.clone();
            existing.status = if has_valid_skill_md(&dir) {
                "ok".into()
            } else {
                "error".into()
            };
            if existing.description.is_none() || existing.description.as_deref() == Some("") {
                existing.description = desc;
            }
            existing.touch();
            continue;
        }
        next += 1;
        let mut skill = Skill::new(name.clone(), name.clone());
        skill.sort_index = next;
        skill.status = if has_valid_skill_md(&dir) {
            "ok".into()
        } else {
            "error".into()
        };
        skill.description = desc;
        store.skills.push(skill);
        added += 1;
    }
    sync_skill_sources_from_lockfiles(store, paths);
    added
}

// ---------------------------------------------------------------------------
// Tool adapters (which tools support skills, where, how)
// ---------------------------------------------------------------------------

/// Skills-capable tools and their install dirs.
pub fn skills_tools() -> &'static [ToolId] {
    &[
        ToolId::ClaudeCode,
        ToolId::Agents,
        ToolId::Codex,
        ToolId::Pi,
        ToolId::OpenCode,
        ToolId::Mcode,
        ToolId::Kimi,
        ToolId::Hermes,
    ]
}

pub fn tool_skills_dir(paths: &Paths, tool: ToolId) -> Option<PathBuf> {
    let root = paths.tool_root(tool);
    Some(match tool {
        ToolId::ClaudeCode => root.join("skills"),
        ToolId::Agents => root.join("skills"),
        ToolId::Codex => root.join("skills"),
        ToolId::Pi => root.join("skills"),
        ToolId::OpenCode => root.join("skill"),
        ToolId::Mcode => root.join("skills"),
        ToolId::Kimi => root.join("skills"),
        ToolId::Hermes => root.join("skills"),
        _ => return None,
    })
}

fn install_mode() -> &'static str {
    if cfg!(windows) { "junction" } else { "symlink" }
}

/// Install (link or copy) the central skill into a tool's dir.
pub fn sync_skill_to_tool(
    settings: &SkillSettings,
    paths: &Paths,
    skill: &mut Skill,
    tool: ToolId,
) -> Result<(), String> {
    let repo = central_repo_path(settings, paths);
    let source = repo.join(&skill.central_path);
    let Some(target_root) = tool_skills_dir(paths, tool) else {
        return Err(format!("{} has no skills directory", tool.name_en()));
    };
    std::fs::create_dir_all(&target_root).map_err(|e| e.to_string())?;
    let target = target_root.join(&skill.central_path);

    // remove previous install (any mode)
    remove_path(&target)?;

    let is_agents = tool == ToolId::Agents;
    let (mode, ok) = if is_agents {
        // Universal Agent (~/.agents/skills) must always be a plain directory copy, never junction/symlink!
        ("copy", copy_dir(&source, &target).is_ok())
    } else {
        let mode = install_mode();
        let ok = match mode {
            #[cfg(unix)]
            "symlink" => {
                let rel = make_relative(&target, &source);
                std::os::unix::fs::symlink(&rel, &target).is_ok()
            }
            #[cfg(windows)]
            "junction" => junction_or_copy(&source, &target),
            _ => copy_dir(&source, &target).is_ok(),
        };
        let ok = if !ok {
            copy_dir(&source, &target).is_ok()
        } else {
            true
        };
        (mode, ok)
    };
    if !ok {
        return Err(format!("Failed to sync skill to {}", target.display()));
    }

    skill.enabled_tools.retain(|k| k != tool.key());
    skill.enabled_tools.push(tool.key().to_string());
    skill.last_sync_at = Some(now_ms());

    let target_record = SkillTarget {
        tool: tool.key().to_string(),
        target_path: target.to_string_lossy().to_string(),
        mode: mode.into(),
        status: "ok".into(),
        synced_at: Some(now_ms()),
        error_message: None,
    };
    skill.record_target(&target_record);
    Ok(())
}

/// Remove the skill from a tool's dir (disable path).
pub fn remove_skill_from_tool(
    _settings: &SkillSettings,
    paths: &Paths,
    skill: &mut Skill,
    tool: ToolId,
) -> Result<(), String> {
    let Some(target_root) = tool_skills_dir(paths, tool) else {
        return Ok(());
    };
    let target = target_root.join(&skill.central_path);
    let existed = target.exists() || target.symlink_metadata().is_ok();
    remove_path(&target)?;

    skill.enabled_tools.retain(|k| k != tool.key());
    if existed {
        let is_agents = tool == ToolId::Agents;
        let mode = if is_agents { "copy" } else { install_mode() };
        let target_record = SkillTarget {
            tool: tool.key().to_string(),
            target_path: target.to_string_lossy().to_string(),
            mode: mode.into(),
            status: "pending".into(), // removed from tool; would sync if re-enabled
            synced_at: Some(now_ms()),
            error_message: None,
        };
        skill.record_target(&target_record);
    }
    Ok(())
}

/// Remove the skill link/copy from a tool's dir without clearing `enabled_tools`.
pub fn unlink_skill_from_tool(
    paths: &Paths,
    skill: &Skill,
    tool: ToolId,
) -> Result<(), String> {
    let Some(target_root) = tool_skills_dir(paths, tool) else {
        return Ok(());
    };
    let target = target_root.join(&skill.central_path);
    remove_path(&target)
}

/// Sync every skill to every enabled tool; returns per-tool (ok, failed).
pub fn sync_all(store: &mut SkillsStore, paths: &Paths) -> Vec<(ToolId, usize, usize)> {
    let ids: Vec<String> = store
        .skills
        .iter()
        .filter(|s| s.management_enabled)
        .map(|s| s.id.clone())
        .collect();
    for id in ids {
        let settings = store.settings.clone();
        let _ = &settings;
        for tool in skills_tools().iter().copied() {
            let (enabled, should_remove) = {
                let skill = store
                    .skills
                    .iter()
                    .find(|s| s.id == id)
                    .expect("skill present");
                let enabled = skill.is_enabled_in(tool);
                let tool_entry = skill
                    .sync_details
                    .as_ref()
                    .and_then(Value::as_object)
                    .and_then(|m| m.get(tool.key()));
                let previously = tool_entry
                    .and_then(|t| t.get("status"))
                    .and_then(Value::as_str)
                    .is_some_and(|s| s == "ok");
                let had_target_record = tool_entry.is_some();
                let target_exists_on_disk = if !enabled && !previously && had_target_record {
                    tool_skills_dir(paths, tool).is_some_and(|dir| {
                        let target = dir.join(&skill.central_path);
                        target.exists() || target.symlink_metadata().is_ok()
                    })
                } else {
                    false
                };
                (enabled, previously || (had_target_record && target_exists_on_disk))
            };
            if enabled {
                if let Some(skill) = store.skills.iter_mut().find(|s| s.id == id) {
                    let _ = sync_skill_to_tool(&settings, paths, skill, tool);
                }
            } else if should_remove
                && let Some(skill) = store.skills.iter_mut().find(|s| s.id == id)
            {
                let _ = remove_skill_from_tool(&settings, paths, skill, tool);
            }
        }
    }

    let mut report = vec![];
    for tool in skills_tools().iter().copied() {
        let mut ok = 0;
        let mut failed = 0;
        for skill in &store.skills {
            if !skill.is_enabled_in(tool) || !skill.management_enabled {
                continue;
            }
            match skill
                .sync_details
                .as_ref()
                .and_then(Value::as_object)
                .and_then(|m| m.get(tool.key()))
            {
                Some(t) if t.get("status") == Some(&Value::String("ok".into())) => ok += 1,
                Some(_) => failed += 1,
                None => failed += 1,
            }
        }
        if ok + failed > 0 {
            report.push((tool, ok, failed));
        }
    }
    report
}

// ---------------------------------------------------------------------------
// Store CRUD
// ---------------------------------------------------------------------------

pub fn list(store: &SkillsStore) -> Vec<Skill> {
    let mut v = store.skills.clone();
    v.sort_by_key(|s| (s.sort_index, s.created_at));
    v
}

fn skill_identity_key(skill: &Skill) -> String {
    let central = skill.central_path.trim();
    if !central.is_empty() {
        central.to_lowercase()
    } else {
        skill.name.trim().to_lowercase()
    }
}

fn merge_sync_details(target: &mut Option<Value>, incoming: Option<Value>) {
    let Some(Value::Object(inc_map)) = incoming else {
        return;
    };
    let mut out_map = match target.take() {
        Some(Value::Object(existing)) => existing,
        _ => serde_json::Map::new(),
    };
    for (tool_key, inc_val) in inc_map {
        let should_replace = match out_map.get(&tool_key) {
            None => true,
            Some(cur_val) => {
                let inc_ts = inc_val.get("syncedAt").and_then(Value::as_i64).unwrap_or(-1);
                let cur_ts = cur_val.get("syncedAt").and_then(Value::as_i64).unwrap_or(-1);
                inc_ts > cur_ts
            }
        };
        if should_replace {
            out_map.insert(tool_key, inc_val);
        }
    }
    if !out_map.is_empty() {
        *target = Some(Value::Object(out_map));
    }
}

fn merge_skill_into(target: &mut Skill, incoming: Skill, prefer_incoming_source: bool) {
    target.created_at = target.created_at.min(incoming.created_at);
    target.updated_at = target.updated_at.max(incoming.updated_at);
    target.last_sync_at = match (target.last_sync_at, incoming.last_sync_at) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    if target.name.trim().is_empty() && !incoming.name.trim().is_empty() {
        target.name = incoming.name;
    }
    if target.central_path.trim().is_empty() && !incoming.central_path.trim().is_empty() {
        target.central_path = incoming.central_path;
    }
    if (prefer_incoming_source && incoming.source_type != "central")
        || (target.source_type == "central" && incoming.source_type != "central")
    {
        target.source_type = incoming.source_type;
        if incoming.source_ref.is_some() {
            target.source_ref = incoming.source_ref;
        }
        if incoming.source_subpath.is_some() {
            target.source_subpath = incoming.source_subpath;
        }
    } else {
        if target.source_ref.is_none() {
            target.source_ref = incoming.source_ref;
        }
        if target.source_subpath.is_none() {
            target.source_subpath = incoming.source_subpath;
        }
    }
    if target.content_hash.is_none() || (prefer_incoming_source && incoming.content_hash.is_some()) {
        target.content_hash = incoming.content_hash;
    }
    if target.user_group.is_none() {
        target.user_group = incoming.user_group;
    }
    if target.user_note.as_deref().map(str::trim).unwrap_or("").is_empty() {
        target.user_note = incoming.user_note;
    }
    if target.description.as_deref().map(str::trim).unwrap_or("").is_empty()
        || (prefer_incoming_source
            && incoming
                .description
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty()))
    {
        target.description = incoming.description;
    }
    if target.origin_tool.is_none() {
        target.origin_tool = incoming.origin_tool;
    }
    if target.status != "ok" && incoming.status == "ok" {
        target.status = incoming.status;
    }
    for tag in incoming.tags {
        if !target.tags.contains(&tag) {
            target.tags.push(tag);
        }
    }
    for tool in incoming.enabled_tools {
        if !target.enabled_tools.contains(&tool) {
            target.enabled_tools.push(tool);
        }
    }
    merge_sync_details(&mut target.sync_details, incoming.sync_details);
}

/// Remove duplicate skill records sharing the same `id` or normalized `central_path`/`name`,
/// merging metadata into the earliest retained record. Returns the number of removed duplicates.
pub fn deduplicate_skills(store: &mut SkillsStore) -> usize {
    let raw = std::mem::take(&mut store.skills);
    let before = raw.len();
    let mut deduped: Vec<Skill> = Vec::with_capacity(before);
    let mut by_id: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    for skill in raw {
        let key = skill_identity_key(&skill);
        let existing_idx = by_id
            .get(&skill.id)
            .copied()
            .or_else(|| if !key.is_empty() { by_key.get(&key).copied() } else { None });
        if let Some(idx) = existing_idx {
            merge_skill_into(&mut deduped[idx], skill, false);
        } else {
            let idx = deduped.len();
            by_id.insert(skill.id.clone(), idx);
            if !key.is_empty() {
                by_key.insert(key, idx);
            }
            deduped.push(skill);
        }
    }

    store.skills = deduped;
    before.saturating_sub(store.skills.len())
}

fn normalize_tombstone_key(name: &str) -> String {
    name.trim()
        .trim_end_matches(DISABLED_SUFFIX)
        .to_ascii_lowercase()
}

fn is_safe_skill_segment(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains("..")
}

fn skill_dir_mtime_ms(dir: &Path) -> i64 {
    let probe = if dir.join("SKILL.md").is_file() {
        dir.join("SKILL.md")
    } else if dir.join("skill.md").is_file() {
        dir.join("skill.md")
    } else {
        dir.to_path_buf()
    };
    std::fs::metadata(&probe)
        .and_then(|m| m.modified())
        .or_else(|_| std::fs::metadata(dir).and_then(|m| m.modified()))
        .ok()
        .and_then(|t| t.duration_since(std::time::SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Retention window (90 days) for deleted-skill tombstones used in cross-device sync.
pub const TOMBSTONE_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// Prune tombstones older than `TOMBSTONE_TTL_MS` relative to `now`.
pub fn prune_expired_tombstones(store: &mut SkillsStore, now: i64) -> usize {
    let before = store.deleted_skills.len();
    store
        .deleted_skills
        .retain(|t| now.saturating_sub(t.deleted_at) <= TOMBSTONE_TTL_MS);
    before.saturating_sub(store.deleted_skills.len())
}

pub fn record_deleted_tombstone(store: &mut SkillsStore, name: &str, deleted_at: i64) {
    prune_expired_tombstones(store, now_ms());
    let key = normalize_tombstone_key(name);
    if key.is_empty() {
        return;
    }
    if let Some(existing) = store
        .deleted_skills
        .iter_mut()
        .find(|t| normalize_tombstone_key(&t.name) == key)
    {
        existing.deleted_at = existing.deleted_at.max(deleted_at);
        existing.name = name.trim().to_string();
    } else {
        store.deleted_skills.push(DeletedSkillTombstone {
            name: name.trim().to_string(),
            deleted_at,
        });
    }
}

pub fn clear_deleted_tombstone(store: &mut SkillsStore, name: &str) {
    let key = normalize_tombstone_key(name);
    if key.is_empty() {
        return;
    }
    store
        .deleted_skills
        .retain(|t| normalize_tombstone_key(&t.name) != key);
}

fn should_skip_tombstoned_dir(store: &mut SkillsStore, name: &str, dir: &Path) -> bool {
    let key = normalize_tombstone_key(name);
    if key.is_empty() {
        return false;
    }
    let Some(deleted_at) = store
        .deleted_skills
        .iter()
        .filter(|t| normalize_tombstone_key(&t.name) == key)
        .map(|t| t.deleted_at)
        .max()
    else {
        return false;
    };
    let mtime_ms = skill_dir_mtime_ms(dir);
    if mtime_ms <= deleted_at {
        true
    } else {
        clear_deleted_tombstone(store, name);
        false
    }
}

pub fn remove_skill_from_agents_lockfile(paths: &Paths, name: &str) {
    let target_key = normalize_tombstone_key(name);
    if target_key.is_empty() {
        return;
    }
    let lock_path = paths.home.join(".agents").join(".skill-lock.json");
    let Ok(raw) = std::fs::read_to_string(&lock_path) else {
        return;
    };
    let Ok(mut doc) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let Some(skills_obj) = doc.get_mut("skills").and_then(Value::as_object_mut) else {
        return;
    };
    let keys_to_remove: Vec<String> = skills_obj
        .keys()
        .filter(|k| normalize_tombstone_key(k) == target_key)
        .cloned()
        .collect();
    if keys_to_remove.is_empty() {
        return;
    }
    for k in keys_to_remove {
        skills_obj.remove(&k);
    }
    if let Ok(updated) = serde_json::to_string_pretty(&doc) {
        let _ = std::fs::write(&lock_path, format!("{updated}\n"));
    }
}

pub fn remove_skill_everywhere(settings: &SkillSettings, paths: &Paths, name: &str) {
    if !is_safe_skill_segment(name) {
        return;
    }
    let trimmed = name.trim();
    let central = central_repo_path(settings, paths).join(trimmed);
    if central.exists() || central.symlink_metadata().is_ok() {
        let _ = remove_path(&central);
    }
    for tool in skills_tools().iter().copied() {
        if let Some(dir) = tool_skills_dir(paths, tool) {
            let target = dir.join(trimmed);
            if target.exists() || target.symlink_metadata().is_ok() {
                let _ = remove_path(&target);
            }
            let disabled = dir.join(format!("{trimmed}{DISABLED_SUFFIX}"));
            if disabled.exists() || disabled.symlink_metadata().is_ok() {
                let _ = remove_path(&disabled);
            }
        }
    }
    remove_skill_from_agents_lockfile(paths, trimmed);
}

fn skill_matches_tombstone_key(skill: &Skill, key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    normalize_tombstone_key(&skill.name) == key
        || normalize_tombstone_key(&skill.central_path) == key
        || (!skill_identity_key(skill).is_empty()
            && normalize_tombstone_key(&skill_identity_key(skill)) == key)
}

pub fn skill_sync_key(skill: &Skill) -> String {
    let raw = if !skill.central_path.trim().is_empty() {
        skill.central_path.as_str()
    } else {
        skill.name.as_str()
    };
    normalize_tombstone_key(raw)
}

pub fn skill_matches_excluded(
    skill: &Skill,
    excluded_skills: &std::collections::HashSet<String>,
) -> bool {
    excluded_skills
        .iter()
        .any(|key| skill_matches_tombstone_key(skill, key))
}

fn skill_exists_on_disk(settings: &SkillSettings, paths: &Paths, skill: &Skill) -> bool {
    if !skill.central_path.trim().is_empty() {
        let central = central_repo_path(settings, paths).join(&skill.central_path);
        if central.exists() || central.symlink_metadata().is_ok() {
            return true;
        }
        for tool in skills_tools().iter().copied() {
            if let Some(dir) = tool_skills_dir(paths, tool) {
                let target = dir.join(&skill.central_path);
                if target.exists() || target.symlink_metadata().is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

/// Reconcile local and restored skills after overwriting `store.json` from a backup:
/// - Propagates cloud deletion tombstones cleanly to disk and tool directories
/// - Preserves extra skills installed only on this machine (unless deleted after install)
pub fn reconcile_skills_after_restore(
    paths: &Paths,
    pre_restore: Option<&SkillsStore>,
    restored: &mut SkillsStore,
) -> RestoreSkillSyncReport {
    reconcile_skills_after_restore_with_exclusions(
        paths,
        pre_restore,
        restored,
        &std::collections::HashSet::new(),
    )
}

/// Exclusion-aware variant of [`reconcile_skills_after_restore`]:
/// skills listed in `excluded_skills` (`sync.json` local-only list) are shielded
/// from incoming cloud overwrites and cloud deletion tombstones.
pub fn reconcile_skills_after_restore_with_exclusions(
    paths: &Paths,
    pre_restore: Option<&SkillsStore>,
    restored: &mut SkillsStore,
    excluded_skills: &std::collections::HashSet<String>,
) -> RestoreSkillSyncReport {
    let mut report = RestoreSkillSyncReport::default();
    let now = now_ms();
    prune_expired_tombstones(restored, now);

    let mut excluded_keys: std::collections::HashSet<String> = excluded_skills
        .iter()
        .map(|k| normalize_tombstone_key(k))
        .filter(|k| !k.is_empty())
        .collect();
    if let Some(prev) = pre_restore {
        for skill in &prev.skills {
            if skill_matches_excluded(skill, &excluded_keys) {
                for alias in [
                    normalize_tombstone_key(&skill.name),
                    normalize_tombstone_key(&skill.central_path),
                    normalize_tombstone_key(&skill_identity_key(skill)),
                ] {
                    if !alias.is_empty() {
                        excluded_keys.insert(alias);
                    }
                }
            }
        }
    }

    if !excluded_keys.is_empty() {
        restored
            .skills
            .retain(|s| !skill_matches_excluded(s, &excluded_keys));
        restored
            .deleted_skills
            .retain(|t| !excluded_keys.contains(&normalize_tombstone_key(&t.name)));
    }

    // Live skills in the restored snapshot supersede older tombstones with the same key.
    restored.deleted_skills.retain(|t| {
        let key = normalize_tombstone_key(&t.name);
        !restored
            .skills
            .iter()
            .any(|s| skill_matches_tombstone_key(s, &key))
    });

    let mut kept_tombstones = Vec::with_capacity(restored.deleted_skills.len());
    for t in restored.deleted_skills.clone() {
        let key = normalize_tombstone_key(&t.name);
        let local_skill = pre_restore
            .and_then(|prev| prev.skills.iter().find(|s| skill_matches_tombstone_key(s, &key)));
        if local_skill.is_some_and(|s| s.created_at > t.deleted_at) {
            // Local machine installed a newer copy after the cloud deletion: keep local, drop tombstone.
            continue;
        }
        remove_skill_everywhere(&restored.settings, paths, &t.name);
        if let Some(ls) = local_skill {
            if !ls.central_path.is_empty()
                && normalize_tombstone_key(&ls.central_path) != key
            {
                remove_skill_everywhere(&restored.settings, paths, &ls.central_path);
            }
        }
        report.deleted_from_disk.push(t.name.clone());
        kept_tombstones.push(t);
    }
    restored.deleted_skills = kept_tombstones;

    if let Some(prev) = pre_restore {
        for local_t in &prev.deleted_skills {
            let key = normalize_tombstone_key(&local_t.name);
            if excluded_keys.contains(&key) {
                continue;
            }
            let live_in_restored = restored
                .skills
                .iter()
                .any(|s| skill_matches_tombstone_key(s, &key));
            if !live_in_restored {
                record_deleted_tombstone(restored, &local_t.name, local_t.deleted_at);
            }
        }

        let mut next_sort = restored
            .skills
            .iter()
            .map(|s| s.sort_index)
            .max()
            .unwrap_or(-1)
            + 1;
        for local_skill in &prev.skills {
            let raw_key = if !local_skill.central_path.trim().is_empty() {
                local_skill.central_path.as_str()
            } else {
                local_skill.name.as_str()
            };
            let local_key = normalize_tombstone_key(raw_key);
            if local_key.is_empty() {
                continue;
            }
            let in_restored = restored
                .skills
                .iter()
                .any(|s| skill_matches_tombstone_key(s, &local_key)
                    || (!skill_identity_key(local_skill).is_empty()
                        && skill_identity_key(s) == skill_identity_key(local_skill)));
            if in_restored {
                continue;
            }
            let blocked_by_tombstone = restored.deleted_skills.iter().any(|t| {
                normalize_tombstone_key(&t.name) == local_key && t.deleted_at >= local_skill.created_at
            });
            if blocked_by_tombstone {
                continue;
            }
            if skill_exists_on_disk(&restored.settings, paths, local_skill) {
                let mut preserved = local_skill.clone();
                preserved.sort_index = next_sort;
                next_sort += 1;
                report.preserved_local.push(preserved.name.clone());
                restored.skills.push(preserved);
            }
        }
    }

    prune_expired_tombstones(restored, now);
    deduplicate_skills(restored);
    report
}

/// Normalize a skill's `source_ref` into a browsable HTTPS repository URL when possible.
pub fn skill_repo_url(source_type: &str, source_ref: Option<&str>) -> Option<String> {
    let raw = source_ref?.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("https://") || raw.starts_with("http://") {
        let mut clean = raw.trim_end_matches('/').to_string();
        if clean.ends_with(".git") {
            clean.truncate(clean.len() - 4);
            clean = clean.trim_end_matches('/').to_string();
        }
        return (!clean.is_empty()).then_some(clean);
    }
    if let Some(rest) = raw.strip_prefix("git@github.com:") {
        let rest = rest.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/');
        if !rest.is_empty() {
            return Some(format!("https://github.com/{rest}"));
        }
    }
    if let Some(rest) = raw.strip_prefix("git@gitlab.com:") {
        let rest = rest.trim_end_matches('/').trim_end_matches(".git").trim_end_matches('/');
        if !rest.is_empty() {
            return Some(format!("https://gitlab.com/{rest}"));
        }
    }
    if matches!(source_type, "store" | "git")
        && !raw.contains(char::is_whitespace)
        && !raw.contains('\\')
        && !raw.contains(':')
    {
        let mut parts = raw.split('/').filter(|p| !p.is_empty());
        if let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) {
            let clean_repo = repo.trim_end_matches(".git");
            if !clean_repo.is_empty() {
                return Some(format!("https://github.com/{owner}/{clean_repo}"));
            }
        }
    }
    None
}

pub fn upsert(store: &mut SkillsStore, mut skill: Skill) {
    skill.touch();
    clear_deleted_tombstone(store, &skill.name);
    clear_deleted_tombstone(store, &skill.central_path);
    if let Some(existing) = store.skills.iter_mut().find(|s| s.id == skill.id) {
        *existing = skill;
        return;
    }
    let key = skill_identity_key(&skill);
    if !key.is_empty() {
        if let Some(existing) = store
            .skills
            .iter_mut()
            .find(|s| skill_identity_key(s) == key)
        {
            merge_skill_into(existing, skill, true);
            existing.touch();
            return;
        }
    }
    skill.sort_index = store
        .skills
        .iter()
        .map(|s| s.sort_index)
        .max()
        .unwrap_or(-1)
        + 1;
    store.skills.push(skill);
}

pub fn delete(store: &mut SkillsStore, id: &str) -> bool {
    let Some(pos) = store.skills.iter().position(|s| s.id == id) else {
        return false;
    };
    let removed = store.skills.remove(pos);
    let tombstone_name = if !removed.central_path.trim().is_empty() {
        removed.central_path
    } else {
        removed.name
    };
    record_deleted_tombstone(store, &tombstone_name, now_ms());
    true
}

/// Check which candidate skill names already exist in the SkillsStore or central repository.
pub fn find_existing_skill_conflicts(
    store: &SkillsStore,
    paths: &Paths,
    candidate_names: &[String],
) -> Vec<String> {
    let mut existing_lower: std::collections::HashSet<String> = store
        .skills
        .iter()
        .flat_map(|s| {
            [
                s.name.trim().to_lowercase(),
                s.central_path
                    .trim()
                    .trim_end_matches(DISABLED_SUFFIX)
                    .to_lowercase(),
            ]
        })
        .filter(|s| !s.is_empty())
        .collect();

    let repo = central_repo_path(&store.settings, paths);
    if let Ok(entries) = std::fs::read_dir(&repo) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let raw = entry.file_name().to_string_lossy().to_string();
                let cleaned = raw.trim().trim_end_matches(DISABLED_SUFFIX).to_lowercase();
                if !cleaned.is_empty() {
                    existing_lower.insert(cleaned);
                }
            }
        }
    }

    let mut seen_conflicts = std::collections::HashSet::new();
    let mut conflicts = Vec::new();
    for cand in candidate_names {
        let key = cand.trim().trim_end_matches(DISABLED_SUFFIX).to_lowercase();
        if !key.is_empty() && existing_lower.contains(&key) && seen_conflicts.insert(key) {
            conflicts.push(cand.trim().to_string());
        }
    }
    conflicts
}

/// Inspect a local ZIP archive and return the normalized skill directory names without
/// extracting files to disk. Mirrors `install_from_zip` discovery rules.
pub fn inspect_zip_skill_names(zip_path: &Path) -> Result<Vec<String>, String> {
    if !zip_path.exists() {
        return Err(format!("指定的 ZIP 文件不存在: {}", zip_path.display()));
    }

    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开 ZIP 文件失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("解析 ZIP 压缩包失败: {e}"))?;

    let mut skill_dirs: Vec<Vec<String>> = Vec::new();
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let is_skill_md = enclosed
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"));
        if !is_skill_md {
            continue;
        }
        let parent_comps: Vec<String> = enclosed
            .parent()
            .map(|p| {
                p.components()
                    .filter_map(|c| match c {
                        std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        if parent_comps.len() <= 5 {
            skill_dirs.push(parent_comps);
        }
    }

    if skill_dirs.is_empty() {
        return Err("ZIP 压缩包中未找到包含 SKILL.md 的有效技能目录".to_string());
    }

    // Mirror `scan_skill_dirs` stopping at the shallowest directory containing `SKILL.md`.
    skill_dirs.sort_by_key(|p| p.len());
    let mut top_skill_dirs: Vec<Vec<String>> = Vec::new();
    for dir in skill_dirs {
        let has_ancestor = top_skill_dirs
            .iter()
            .any(|anc| dir.len() > anc.len() && dir.starts_with(anc.as_slice()));
        if !has_ancestor && !top_skill_dirs.contains(&dir) {
            top_skill_dirs.push(dir);
        }
    }

    let zip_stem = zip_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();

    let mut seen = std::collections::HashSet::new();
    let mut names = Vec::new();
    for dir in top_skill_dirs {
        let raw_name = dir.last().cloned().unwrap_or_else(|| zip_stem.clone());
        let install_name = raw_name
            .trim()
            .trim_end_matches(DISABLED_SUFFIX)
            .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
        if !install_name.is_empty() && seen.insert(install_name.to_lowercase()) {
            names.push(install_name);
        }
    }

    if names.is_empty() {
        return Err("ZIP 压缩包中未找到有效技能名称".to_string());
    }
    Ok(names)
}

/// Remove the specified skills from every enabled tool, delete their central repository
/// directories and `.skill-lock.json` entries, and remove their store records.
/// Returns the names (or IDs) of skills that were deleted.
pub fn delete_skills_by_ids(store: &mut SkillsStore, paths: &Paths, ids: &[String]) -> Vec<String> {
    let settings = store.settings.clone();
    let repo = central_repo_path(&settings, paths);
    let mut seen = std::collections::HashSet::new();
    let mut deleted_names = Vec::new();

    for id in ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(pos) = store.skills.iter().position(|s| s.id == *id) else {
            continue;
        };
        let mut skill = store.skills[pos].clone();
        let display_name = if skill.name.trim().is_empty() {
            id.clone()
        } else {
            skill.name.clone()
        };
        for tool in skills_tools().iter().copied() {
            let _ = remove_skill_from_tool(&settings, paths, &mut skill, tool);
        }
        if !skill.central_path.trim().is_empty() {
            let skill_dir = repo.join(&skill.central_path);
            if skill_dir.exists() {
                let _ = remove_path(&skill_dir);
            }
            remove_skill_from_agents_lockfile(paths, &skill.central_path);
        }
        if delete(store, id) {
            deleted_names.push(display_name);
        }
    }

    deleted_names
}

pub fn toggle_tool(store: &mut SkillsStore, id: &str, tool: ToolId) -> Option<bool> {
    let skill = store.skills.iter_mut().find(|s| s.id == id)?;
    let key = tool.key().to_string();
    let enabled = !skill.is_enabled_in(tool);
    if enabled {
        if !skill.enabled_tools.contains(&key) {
            skill.enabled_tools.push(key);
        }
    } else {
        skill.enabled_tools.retain(|k| k != &key);
    }
    skill.touch();
    Some(enabled)
}

/// Install an external skill dir into the central repo.
pub fn install_into_central(
    settings: &SkillSettings,
    paths: &Paths,
    source: &Path,
) -> Result<String, String> {
    let repo = central_repo_path(settings, paths);
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("source has no directory name")?
        .trim_end_matches(DISABLED_SUFFIX)
        .to_string();
    let dst = repo.join(&name);
    if dst.exists() {
        remove_path(&dst)?;
    }
    copy_dir(source, &dst)?;
    Ok(name)
}

// ---------------------------------------------------------------------------
// Candidate scanning & Auto-import
// ---------------------------------------------------------------------------

pub fn candidate_skill_dirs(paths: &Paths) -> Vec<PathBuf> {
    let mut dirs = vec![
        paths.home.join(".agents").join("skills"),
        paths.home.join(".claude").join("skills"),
        paths.home.join(".codex").join("skills"),
        paths.home.join(".pi").join("agent").join("skills"),
        paths.home.join(".minimax").join("skills"),
        paths.home.join(".config").join("opencode").join("skill"),
        paths.home.join(".kimi-code").join("skills"),
        paths.home.join(".cc-switch").join("skills"),
    ];
    for tool in skills_tools().iter().copied() {
        if let Some(tool_dir) = tool_skills_dir(paths, tool) {
            if !dirs.contains(&tool_dir) {
                dirs.push(tool_dir);
            }
        }
    }
    dirs
}

/// Automatically scan all known tool skill directories and import any unmanaged
/// skills into the central repository without requiring manual directory selection.
pub fn scan_and_import_existing(
    paths: &Paths,
    store: &mut SkillsStore,
) -> Result<Vec<String>, String> {
    prune_expired_tombstones(store, now_ms());
    let mut imported = Vec::new();
    let repo = central_repo_path(&store.settings, paths);
    std::fs::create_dir_all(&repo).map_err(|e| e.to_string())?;

    for candidate in candidate_skill_dirs(paths) {
        let Ok(entries) = std::fs::read_dir(&candidate) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            // Check if directory has SKILL.md or skill.md
            if !path.join("SKILL.md").is_file() && !path.join("skill.md").is_file() {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = file_name.trim_end_matches(DISABLED_SUFFIX).to_string();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }

            // Check if already in central repo
            let central_dest = repo.join(&name);
            let in_central = central_dest.exists()
                && (central_dest.join("SKILL.md").is_file()
                    || central_dest.join("skill.md").is_file());
            let in_store = store.skills.iter().any(|s| s.name == name);
            if !in_store && should_skip_tombstoned_dir(store, &name, &path) {
                continue;
            }

            if !in_central {
                if let Ok(installed_name) = install_into_central(&store.settings, paths, &path) {
                    imported.push(installed_name);
                }
            } else if !in_store {
                imported.push(name);
            }
        }
    }

    if !imported.is_empty() {
        scan_central(store, paths);
    }

    // Automatically recognize tool installation status:
    // If a skill currently exists on disk in a tool's skills directory,
    // ensure that tool is marked as enabled.
    // For .agents: MUST be a real directory copy (never junction/link); if link, convert to real dir!
    // If not existing on disk in .agents, ensure "agents" is removed from enabled_tools.
    // For other tools: convert plain directories to junctions/links.
    let settings = store.settings.clone();
    let central_repo = central_repo_path(&settings, paths);
    for skill in store.skills.iter_mut() {
        let source = central_repo.join(&skill.central_path);
        for tool in skills_tools().iter().copied() {
            if let Some(tool_dir) = tool_skills_dir(paths, tool) {
                let target = tool_dir.join(&skill.central_path);
                let exists = target.exists() || target.symlink_metadata().is_ok();
                let key = tool.key().to_string();

                if tool == ToolId::Agents {
                    if exists {
                        if skill.origin_tool.is_none() {
                            skill.origin_tool = Some(key.clone());
                            skill.touch();
                        }
                        if !skill.enabled_tools.contains(&key) {
                            skill.enabled_tools.push(key.clone());
                            skill.touch();
                        }

                        let is_link = target
                            .symlink_metadata()
                            .ok()
                            .map(|m| m.file_type().is_symlink())
                            .unwrap_or(false);

                        if is_link {
                            // Convert junction/symlink to real directory copy
                            let _ = remove_path(&target);
                            if source.exists() {
                                let _ = copy_dir(&source, &target);
                            }
                        }

                        let target_record = SkillTarget {
                            tool: key,
                            target_path: target.to_string_lossy().to_string(),
                            mode: "copy".into(),
                            status: "ok".into(),
                            synced_at: Some(now_ms()),
                            error_message: None,
                        };
                        skill.record_target(&target_record);
                    } else {
                        // Directory does not exist in .agents/skills: Universal Agent is off
                        if skill.enabled_tools.contains(&key) {
                            skill.enabled_tools.retain(|k| k != &key);
                            skill.touch();
                        }
                        if skill
                            .sync_details
                            .as_ref()
                            .and_then(|v| v.as_object())
                            .and_then(|m| m.get(&key))
                            .is_some()
                        {
                            let target_record = SkillTarget {
                                tool: key,
                                target_path: target.to_string_lossy().to_string(),
                                mode: "copy".into(),
                                status: "pending".into(),
                                synced_at: Some(now_ms()),
                                error_message: None,
                            };
                            skill.record_target(&target_record);
                        }
                    }
                } else {
                    if exists {
                        let is_link = target
                            .symlink_metadata()
                            .ok()
                            .map(|m| m.file_type().is_symlink())
                            .unwrap_or(false);

                        if skill.origin_tool.is_none() {
                            skill.origin_tool = Some(key.clone());
                            skill.touch();
                        }
                        if !skill.enabled_tools.contains(&key) {
                            skill.enabled_tools.push(key.clone());
                            skill.touch();
                        }

                        if !is_link {
                            let _ = sync_skill_to_tool(&settings, paths, skill, tool);
                        } else {
                            let is_ok = skill
                                .sync_details
                                .as_ref()
                                .and_then(|v| v.as_object())
                                .and_then(|m| m.get(&key))
                                .and_then(|t| t.get("status"))
                                .and_then(|s| s.as_str())
                                == Some("ok");
                            if !is_ok {
                                let target_record = SkillTarget {
                                    tool: key,
                                    target_path: target.to_string_lossy().to_string(),
                                    mode: install_mode().into(),
                                    status: "ok".into(),
                                    synced_at: Some(now_ms()),
                                    error_message: None,
                                };
                                skill.record_target(&target_record);
                            }
                        }
                    }
                }
            }
        }
    }

    imported.sort();
    imported.dedup();
    sync_skill_sources_from_lockfiles(store, paths);
    Ok(imported)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillUpdateOutcome {
    Updated,
    SkippedLocal,
}

#[derive(Debug, Clone, Default)]
pub struct SkillUpdateAllReport {
    pub updated: usize,
    pub linked: usize,
    pub skipped_local: usize,
    pub failed: Vec<(String, String)>,
}

/// Parse GitHub `owner/repo` from HTTPS/SSH GitHub URLs or bare `owner/repo` slugs.
pub fn parse_github_owner_repo(source: &str) -> Option<(String, String)> {
    let trimmed = source.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }

    let path_part = if let Some(rest) = trimmed.strip_prefix("git@github.com:") {
        rest
    } else if let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
    {
        rest
    } else if !trimmed.contains("://") && !trimmed.contains(':') && !trimmed.contains('\\') {
        trimmed
    } else {
        return None;
    };

    let clean = path_part
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/');
    let mut parts = clean.split('/').filter(|s| !s.is_empty());
    let owner = parts.next()?.trim();
    let repo_raw = parts.next()?.trim();
    let repo = repo_raw.strip_suffix(".git").unwrap_or(repo_raw);
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

fn normalize_lock_skill_subpath(raw: &str) -> Option<String> {
    let mut normalized = raw.trim().replace('\\', "/");
    while normalized.starts_with('/') {
        normalized.remove(0);
    }
    for suffix in ["/SKILL.md", "/skill.md"] {
        if normalized.ends_with(suffix) {
            normalized.truncate(normalized.len() - suffix.len());
            break;
        }
    }
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("SKILL.md")
    {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Link locally imported skills against `.skill-lock.json` manifests (e.g. `~/.agents/.skill-lock.json`
/// written by `skills.sh` / `npx skills`) so their upstream GitHub repository and subpath are known.
pub fn sync_skill_sources_from_lockfiles(store: &mut SkillsStore, paths: &Paths) -> usize {
    let mut lock_paths: Vec<PathBuf> = vec![paths.home.join(".agents").join(".skill-lock.json")];
    for tool in skills_tools() {
        let candidate = paths.tool_root(*tool).join(".skill-lock.json");
        if !lock_paths.contains(&candidate) {
            lock_paths.push(candidate);
        }
    }

    let mut entries_exact: std::collections::HashMap<String, (String, Option<String>)> =
        std::collections::HashMap::new();
    let mut entries_lower: std::collections::HashMap<String, (String, Option<String>)> =
        std::collections::HashMap::new();

    for lock_path in lock_paths {
        let Ok(raw) = std::fs::read_to_string(&lock_path) else {
            continue;
        };
        let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(skills_obj) = doc.get("skills").and_then(Value::as_object) else {
            continue;
        };
        for (skill_name, info) in skills_obj {
            let repo_raw = info
                .get("sourceUrl")
                .and_then(Value::as_str)
                .or_else(|| info.get("source").and_then(Value::as_str));
            let Some((owner, repo)) = repo_raw.and_then(parse_github_owner_repo) else {
                continue;
            };
            let canonical_url = format!("https://github.com/{owner}/{repo}");
            let subpath = info
                .get("skillPath")
                .and_then(Value::as_str)
                .and_then(normalize_lock_skill_subpath);
            entries_exact
                .entry(skill_name.clone())
                .or_insert_with(|| (canonical_url.clone(), subpath.clone()));
            entries_lower
                .entry(skill_name.to_ascii_lowercase())
                .or_insert((canonical_url, subpath));
        }
    }

    if entries_exact.is_empty() {
        return 0;
    }

    let mut linked = 0usize;
    for skill in &mut store.skills {
        let matched = entries_exact
            .get(&skill.central_path)
            .or_else(|| entries_exact.get(&skill.name))
            .or_else(|| entries_lower.get(&skill.central_path.to_ascii_lowercase()))
            .or_else(|| entries_lower.get(&skill.name.to_ascii_lowercase()));
        let Some((repo_url, subpath)) = matched else {
            continue;
        };

        let mut changed = false;
        if skill.source_ref.is_none() {
            if matches!(
                skill.source_type.as_str(),
                "central" | "local" | "import" | ""
            ) {
                skill.source_type = "store".into();
            }
            skill.source_ref = Some(repo_url.clone());
            changed = true;
        }
        if skill.source_subpath.is_none() && subpath.is_some() {
            skill.source_subpath = subpath.clone();
            changed = true;
        }
        if changed {
            skill.touch();
            linked += 1;
        }
    }

    linked
}

fn find_skill_dir_by_name(dir: &Path, target: &str, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let matches_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(target));
            if matches_name && (p.join("SKILL.md").is_file() || p.join("skill.md").is_file()) {
                return Some(p);
            }
            if let Some(found) = find_skill_dir_by_name(&p, target, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

fn find_any_skill_dir(dir: &Path, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p.join("SKILL.md").is_file() || p.join("skill.md").is_file() {
                return Some(p);
            }
            if let Some(found) = find_any_skill_dir(&p, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

fn download_and_extract_github_repo(owner: &str, repo: &str) -> Result<PathBuf, String> {
    use std::io::Read;

    let agent = skills_http_agent(30);
    let mut downloaded_zip: Option<Vec<u8>> = None;
    let mut last_err = String::new();

    for branch in ["main", "master"] {
        let zip_url =
            format!("https://github.com/{owner}/{repo}/archive/refs/heads/{branch}.zip");
        match agent.get(&zip_url).call() {
            Ok(res) => {
                let mut bytes = Vec::new();
                if res.into_reader().read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
                    downloaded_zip = Some(bytes);
                    break;
                }
            }
            Err(e) => {
                last_err = map_skills_request_error(&e, &format!("下载 {owner}/{repo}"));
            }
        }
    }

    let zip_bytes = downloaded_zip.ok_or_else(|| {
        if last_err.is_empty() {
            format!("从 GitHub 下载 {owner}/{repo} 失败")
        } else {
            last_err
        }
    })?;

    let reader = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| format!("解析 {owner}/{repo} ZIP 失败: {e}"))?;

    let temp_dir =
        std::env::temp_dir().join(format!("aitoolplus-skill-repo-{}", uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::create_dir_all(&temp_dir) {
        return Err(format!("创建临时目录失败: {e}"));
    }

    if let Err(e) = extract_zip_dereferencing_symlinks(&mut archive, &temp_dir) {
        let _ = std::fs::remove_dir_all(&temp_dir);
        return Err(format!("解压 {owner}/{repo} ZIP 失败: {e}"));
    }

    Ok(temp_dir)
}

fn is_zip_symlink_entry(file: &zip::read::ZipFile<'_>) -> bool {
    file.unix_mode()
        .is_some_and(|mode| (mode & 0o170000) == 0o120000)
}

pub(crate) fn has_valid_skill_md(dir: &Path) -> bool {
    let probe = if dir.join("SKILL.md").is_file() {
        dir.join("SKILL.md")
    } else if dir.join("skill.md").is_file() {
        dir.join("skill.md")
    } else {
        return false;
    };
    std::fs::metadata(&probe).is_ok_and(|m| m.len() > 0) && is_symlink_stub_file(&probe).is_none()
}

fn is_unsafe_symlink_target(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || Path::new(trimmed).is_absolute()
    {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Extract a ZIP archive into `dest_root`, dereferencing any Unix symlink entries
/// into self-contained files/directories within `dest_root` (cross-platform & safe).
fn extract_zip_dereferencing_symlinks<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    dest_root: &Path,
) -> Result<(), String> {
    use std::io::Read;

    let mut deferred_symlinks: Vec<(PathBuf, String)> = Vec::new();

    for i in 0..archive.len() {
        let Ok(mut file) = archive.by_index(i) else {
            continue;
        };
        let Some(enclosed_name) = file.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let outpath = dest_root.join(enclosed_name);
        if is_zip_symlink_entry(&file) {
            let mut target = String::new();
            if file.read_to_string(&mut target).is_ok() {
                let cleaned = target.trim_matches(|c| c == '\0' || c == '\r' || c == '\n').trim();
                if !cleaned.is_empty() {
                    deferred_symlinks.push((outpath, cleaned.to_string()));
                }
            }
            continue;
        }
        if file.is_dir() {
            let _ = std::fs::create_dir_all(&outpath);
        } else {
            if let Some(p) = outpath.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            if let Ok(mut outfile) = std::fs::File::create(&outpath) {
                let _ = std::io::copy(&mut file, &mut outfile);
                #[cfg(unix)]
                if let Some(mode) = file.unix_mode() {
                    if (mode & 0o111) != 0 {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(
                            &outpath,
                            std::fs::Permissions::from_mode(mode & 0o777),
                        );
                    }
                }
            }
        }
    }

    if deferred_symlinks.is_empty() {
        return Ok(());
    }

    let norm_root = normalize_path_components(dest_root);
    let mut pending = deferred_symlinks;
    for _round in 0..4 {
        if pending.is_empty() {
            break;
        }
        let mut next_pending = Vec::new();
        let mut resolved_any = false;
        for (link_path, rel_target) in pending {
            if is_unsafe_symlink_target(&rel_target) {
                continue;
            }
            let Some(link_parent) = link_path.parent() else {
                continue;
            };
            let resolved =
                normalize_path_components(&link_parent.join(rel_target.replace('\\', "/")));
            if !resolved.starts_with(&norm_root) {
                continue;
            }
            if resolved.is_dir() {
                let _ = remove_path(&link_path);
                if copy_dir(&resolved, &link_path).is_ok() {
                    resolved_any = true;
                }
            } else if resolved.is_file() {
                if let Some(p) = link_path.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                let _ = remove_path(&link_path);
                if std::fs::copy(&resolved, &link_path).is_ok() {
                    resolved_any = true;
                }
            } else {
                next_pending.push((link_path, rel_target));
            }
        }
        pending = next_pending;
        if !resolved_any {
            break;
        }
    }

    Ok(())
}

fn is_symlink_stub_file(file: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(file).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || !trimmed.contains("..")
    {
        return None;
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.ends_with("/SKILL.md")
        || normalized.ends_with("/skill.md")
        || normalized == "../SKILL.md"
        || normalized == "../skill.md"
    {
        Some(normalized)
    } else {
        None
    }
}

fn normalize_path_components(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// On Windows ZIP extraction, Unix symlinks like `skills/foo/SKILL.md -> ../../SKILL.md`
/// materialize as single-line stub files. Follow them lexically to the real skill root.
fn resolve_skill_dir_if_symlink_stub(dir: &Path, extracted_root: &Path) -> PathBuf {
    let probe = if dir.join("SKILL.md").is_file() {
        dir.join("SKILL.md")
    } else if dir.join("skill.md").is_file() {
        dir.join("skill.md")
    } else {
        return dir.to_path_buf();
    };
    let Some(rel_stub) = is_symlink_stub_file(&probe) else {
        return dir.to_path_buf();
    };
    let candidate_file = normalize_path_components(&dir.join(rel_stub));
    let Some(target_dir) = candidate_file.parent() else {
        return dir.to_path_buf();
    };
    let norm_root = normalize_path_components(extracted_root);
    if target_dir.starts_with(&norm_root)
        && target_dir.is_dir()
        && candidate_file.is_file()
        && is_symlink_stub_file(&candidate_file).is_none()
    {
        target_dir.to_path_buf()
    } else {
        dir.to_path_buf()
    }
}

fn locate_skill_dir_in_extracted(
    extracted_root: &Path,
    preferred_subpath: Option<&str>,
    target_name: &str,
) -> Option<PathBuf> {
    if let Some(sub) = preferred_subpath.map(str::trim).filter(|s| !s.is_empty()) {
        let mut rel = PathBuf::new();
        for seg in sub.replace('\\', "/").split('/').filter(|s| !s.is_empty()) {
            if seg != "." && seg != ".." {
                rel.push(seg);
            }
        }
        if !rel.as_os_str().is_empty() {
            if let Ok(entries) = std::fs::read_dir(extracted_root) {
                for entry in entries.flatten() {
                    let top = entry.path();
                    if top.is_dir() {
                        let cand = top.join(&rel);
                        if cand.is_dir()
                            && (cand.join("SKILL.md").is_file() || cand.join("skill.md").is_file())
                        {
                            return Some(resolve_skill_dir_if_symlink_stub(&cand, extracted_root));
                        }
                    }
                }
            }
            let direct = extracted_root.join(&rel);
            if direct.is_dir()
                && (direct.join("SKILL.md").is_file() || direct.join("skill.md").is_file())
            {
                return Some(resolve_skill_dir_if_symlink_stub(&direct, extracted_root));
            }
        }
    }

    if let Some(by_name) = find_skill_dir_by_name(extracted_root, target_name, 0) {
        return Some(resolve_skill_dir_if_symlink_stub(&by_name, extracted_root));
    }

    if preferred_subpath.is_none_or(|s| s.trim().is_empty()) {
        return find_any_skill_dir(extracted_root, 0)
            .map(|found| resolve_skill_dir_if_symlink_stub(&found, extracted_root));
    }

    None
}

fn derive_subpath_in_extracted(extracted_root: &Path, skill_dir: &Path) -> Option<String> {
    let rel = skill_dir.strip_prefix(extracted_root).ok()?;
    let mut comps = rel.components();
    let _archive_root = comps.next()?;
    let rest: PathBuf = comps.collect();
    let raw = rest.to_string_lossy().replace('\\', "/");
    let trimmed = raw.trim_matches('/');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn resync_copy_mode_tools(settings: &SkillSettings, paths: &Paths, skill: &mut Skill) {
    let enabled_snapshot = skill.enabled_tools.clone();
    let details_snapshot = skill.sync_details.clone();
    for tool_key in enabled_snapshot {
        let Some(tool) = skills_tools().iter().copied().find(|t| t.key() == tool_key) else {
            continue;
        };
        let is_copy_mode = tool == ToolId::Agents
            || details_snapshot
                .as_ref()
                .and_then(|v| v.as_object())
                .and_then(|m| m.get(&tool_key))
                .and_then(|entry| entry.get("mode"))
                .and_then(Value::as_str)
                == Some("copy");
        if is_copy_mode {
            let _ = sync_skill_to_tool(settings, paths, skill, tool);
        }
    }
}

fn replace_central_skill_from_dir(
    settings: &SkillSettings,
    paths: &Paths,
    skill: &mut Skill,
    src: &Path,
) -> Result<(), String> {
    let repo = central_repo_path(settings, paths);
    std::fs::create_dir_all(&repo).map_err(|e| e.to_string())?;
    let dest = repo.join(&skill.central_path);

    let staging = repo.join(format!(".tmp-skill-update-{}", uuid::Uuid::new_v4()));
    if let Err(e) = copy_dir(src, &staging) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }

    if dest.exists() {
        if let Err(e) = remove_path(&dest) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    }

    if std::fs::rename(&staging, &dest).is_err() {
        let copy_res = copy_dir(&staging, &dest);
        let _ = std::fs::remove_dir_all(&staging);
        copy_res?;
    }

    skill.description = read_skill_description(&dest);
    skill.status = if has_valid_skill_md(&dest) {
        "ok".into()
    } else {
        "error".into()
    };
    skill.touch();
    resync_copy_mode_tools(settings, paths, skill);
    Ok(())
}

fn update_github_skill_from_extracted(
    settings: &SkillSettings,
    paths: &Paths,
    skill: &mut Skill,
    extracted: &Path,
) -> Result<(), String> {
    let src = locate_skill_dir_in_extracted(
        extracted,
        skill.source_subpath.as_deref(),
        &skill.central_path,
    )
    .ok_or_else(|| format!("仓库中未找到技能目录 {}", skill.central_path))?;

    skill.source_subpath = derive_subpath_in_extracted(extracted, &src);
    replace_central_skill_from_dir(settings, paths, skill, &src)
}

/// Update a single skill by ID (Git pull for real `.git` repos, ZIP refresh for GitHub/Store
/// skills, or metadata refresh / clean skip for local skills).
pub fn update_single_skill(
    store: &mut SkillsStore,
    paths: &Paths,
    id: &str,
) -> Result<SkillUpdateOutcome, String> {
    sync_skill_sources_from_lockfiles(store, paths);

    let (central_path, source_type, source_ref) = {
        let skill = store
            .skills
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "Skill not found".to_string())?;
        (
            skill.central_path.clone(),
            skill.source_type.clone(),
            skill.source_ref.clone(),
        )
    };

    let settings = store.settings.clone();
    let central_dir = central_repo_path(&settings, paths).join(&central_path);

    if source_type == "git" && crate::skill_git::is_git_repository(&central_dir) {
        crate::skill_git::update(store, paths, id)?;
        if let Some(skill) = store.skills.iter_mut().find(|s| s.id == id) {
            skill.description = read_skill_description(&central_dir);
            resync_copy_mode_tools(&settings, paths, skill);
        }
        return Ok(SkillUpdateOutcome::Updated);
    }

    if let Some((owner, repo)) = source_ref.as_deref().and_then(parse_github_owner_repo) {
        let extracted = download_and_extract_github_repo(&owner, &repo)?;
        let res = match store.skills.iter_mut().find(|s| s.id == id) {
            Some(skill) => update_github_skill_from_extracted(&settings, paths, skill, &extracted),
            None => Err("Skill not found".to_string()),
        };
        let _ = std::fs::remove_dir_all(&extracted);
        res?;
        return Ok(SkillUpdateOutcome::Updated);
    }

    if let Some(skill) = store.skills.iter_mut().find(|s| s.id == id) {
        let desc = read_skill_description(&central_dir);
        if desc.is_some() {
            skill.description = desc;
        }
        skill.touch();
    }
    Ok(SkillUpdateOutcome::SkippedLocal)
}

/// Check and update all remote-backed skills (Git + Store/lockfile GitHub repos), skipping
/// pure local skills without treating them as failures. Reuses one downloaded ZIP per repo.
pub fn update_all_skills_detailed(store: &mut SkillsStore, paths: &Paths) -> SkillUpdateAllReport {
    let mut report = SkillUpdateAllReport {
        linked: sync_skill_sources_from_lockfiles(store, paths),
        ..Default::default()
    };

    let settings = store.settings.clone();
    let repo_dir = central_repo_path(&settings, paths);

    #[derive(Clone)]
    struct Job {
        id: String,
        name: String,
        central_path: String,
        source_type: String,
        source_ref: Option<String>,
    }

    let jobs: Vec<Job> = store
        .skills
        .iter()
        .map(|s| Job {
            id: s.id.clone(),
            name: s.name.clone(),
            central_path: s.central_path.clone(),
            source_type: s.source_type.clone(),
            source_ref: s.source_ref.clone(),
        })
        .collect();

    let mut extracted_cache: std::collections::HashMap<(String, String), Result<PathBuf, String>> =
        std::collections::HashMap::new();

    for job in jobs {
        let central_dir = repo_dir.join(&job.central_path);
        if job.source_type == "git" && crate::skill_git::is_git_repository(&central_dir) {
            match crate::skill_git::update(store, paths, &job.id) {
                Ok(()) => {
                    if let Some(skill) = store.skills.iter_mut().find(|s| s.id == job.id) {
                        skill.description = read_skill_description(&central_dir);
                        resync_copy_mode_tools(&settings, paths, skill);
                    }
                    report.updated += 1;
                }
                Err(e) => {
                    tracing::warn!(skill = %job.name, error = %e, "Git skill update failed");
                    report.failed.push((job.name, e));
                }
            }
            continue;
        }

        if let Some((owner, repo)) = job.source_ref.as_deref().and_then(parse_github_owner_repo) {
            let key = (owner.clone(), repo.clone());
            let cached = extracted_cache
                .entry(key)
                .or_insert_with(|| download_and_extract_github_repo(&owner, &repo));
            match cached {
                Ok(extracted) => {
                    let res = match store.skills.iter_mut().find(|s| s.id == job.id) {
                        Some(skill) => {
                            update_github_skill_from_extracted(&settings, paths, skill, extracted)
                        }
                        None => Err("Skill not found".to_string()),
                    };
                    match res {
                        Ok(()) => report.updated += 1,
                        Err(e) => {
                            tracing::warn!(skill = %job.name, error = %e, "Store skill update failed");
                            report.failed.push((job.name, e));
                        }
                    }
                }
                Err(e) => {
                    let err_msg = e.clone();
                    tracing::warn!(skill = %job.name, error = %err_msg, "Failed to download GitHub repo for skill update");
                    report.failed.push((job.name, err_msg));
                }
            }
            continue;
        }

        report.skipped_local += 1;
    }

    for (_, res) in extracted_cache {
        if let Ok(path) = res {
            let _ = std::fs::remove_dir_all(path);
        }
    }

    scan_central(store, paths);
    report
}

/// Check and update all Git/Store-backed skills and refresh catalog metadata.
/// Returns (updated_count, failed_count).
pub fn update_all_skills(store: &mut SkillsStore, paths: &Paths) -> (usize, usize) {
    let report = update_all_skills_detailed(store, paths);
    (report.updated, report.failed.len())
}

/// Restore all skills across all enabled tools from Junction/Symlink back to standalone plain directories,
/// freeing them from central repo dependency. Returns (restored_count, error_count).
pub fn restore_all_to_plain(store: &mut SkillsStore, paths: &Paths) -> (usize, usize) {
    let mut restored = 0;
    let mut errors = 0;
    let central_repo = central_repo_path(&store.settings, paths);

    for skill in &mut store.skills {
        let source = central_repo.join(&skill.central_path);
        if !source.exists() {
            continue;
        }

        for tool in skills_tools().iter().copied() {
            if !skill.is_enabled_in(tool) {
                continue;
            }
            let Some(target_root) = tool_skills_dir(paths, tool) else {
                continue;
            };
            let target = target_root.join(&skill.central_path);
            let is_link = target
                .symlink_metadata()
                .ok()
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);

            if is_link || target.exists() {
                // Remove junction/symlink and replace with real directory copy
                let _ = remove_path(&target);
                match copy_dir(&source, &target) {
                    Ok(_) => {
                        restored += 1;
                        let target_record = SkillTarget {
                            tool: tool.key().to_string(),
                            target_path: target.to_string_lossy().to_string(),
                            mode: "copy".into(),
                            status: "ok".into(),
                            synced_at: Some(now_ms()),
                            error_message: None,
                        };
                        skill.record_target(&target_record);
                    }
                    Err(_) => {
                        errors += 1;
                    }
                }
            }
        }
    }
    (restored, errors)
}

// ---------------------------------------------------------------------------
// Skill Store (skills.sh & Curated Catalog)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreSkillItem {
    pub id: String,
    pub name: String,
    pub skill_id: String,
    pub source: String,
    #[serde(default)]
    pub installs: u64,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub repo_owner: String,
    #[serde(default)]
    pub repo_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StoreSkillSort {
    #[default]
    Default,
    Installs,
    Stars,
    Updated,
    Name,
}

pub fn sort_store_skills(items: &mut [StoreSkillItem], sort: StoreSkillSort) {
    match sort {
        StoreSkillSort::Default => {}
        StoreSkillSort::Installs => {
            items.sort_by(|a, b| {
                b.installs
                    .cmp(&a.installs)
                    .then_with(|| b.stars.unwrap_or(0).cmp(&a.stars.unwrap_or(0)))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        StoreSkillSort::Stars => {
            items.sort_by(|a, b| {
                b.stars
                    .is_some()
                    .cmp(&a.stars.is_some())
                    .then_with(|| b.stars.unwrap_or(0).cmp(&a.stars.unwrap_or(0)))
                    .then_with(|| b.installs.cmp(&a.installs))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        StoreSkillSort::Updated => {
            items.sort_by(|a, b| {
                b.updated_at
                    .is_some()
                    .cmp(&a.updated_at.is_some())
                    .then_with(|| {
                        b.updated_at
                            .unwrap_or(i64::MIN)
                            .cmp(&a.updated_at.unwrap_or(i64::MIN))
                    })
                    .then_with(|| b.installs.cmp(&a.installs))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        StoreSkillSort::Name => {
            items.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GitHubRepoMeta {
    pub stars: u64,
    pub updated_at: i64,
}

fn rfc3339_ms(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

static GITHUB_REPO_META_CACHE: std::sync::OnceLock<
    std::sync::RwLock<std::collections::HashMap<String, GitHubRepoMeta>>,
> = std::sync::OnceLock::new();

fn repo_meta_cache() -> &'static std::sync::RwLock<std::collections::HashMap<String, GitHubRepoMeta>> {
    GITHUB_REPO_META_CACHE.get_or_init(|| {
        let mut map = std::collections::HashMap::new();
        for item in curated_skills() {
            if let (Some(stars), Some(updated_at)) = (item.stars, item.updated_at) {
                let key = format!(
                    "{}/{}",
                    item.repo_owner.to_lowercase(),
                    item.repo_name.to_lowercase()
                );
                map.entry(key)
                    .or_insert(GitHubRepoMeta { stars, updated_at });
            }
        }
        if let Some(updated_at) = rfc3339_ms("2026-12-21T21:20:22Z") {
            map.entry("anthropics/claude-plugins-official".into())
                .or_insert(GitHubRepoMeta {
                    stars: 50_521,
                    updated_at,
                });
        }
        std::sync::RwLock::new(map)
    })
}

pub fn cached_repo_meta(owner: &str, repo: &str) -> Option<GitHubRepoMeta> {
    let key = format!("{}/{}", owner.to_lowercase(), repo.to_lowercase());
    repo_meta_cache().read().ok().and_then(|m| m.get(&key).copied())
}

pub fn apply_cached_repo_meta(items: &mut [StoreSkillItem]) -> bool {
    let Ok(cache) = repo_meta_cache().read() else {
        return false;
    };
    let mut changed = false;
    for item in items.iter_mut() {
        if item.stars.is_some() && item.updated_at.is_some() {
            continue;
        }
        let key = format!(
            "{}/{}",
            item.repo_owner.to_lowercase(),
            item.repo_name.to_lowercase()
        );
        if let Some(meta) = cache.get(&key) {
            if item.stars.is_none() {
                item.stars = Some(meta.stars);
                changed = true;
            }
            if item.updated_at.is_none() {
                item.updated_at = Some(meta.updated_at);
                changed = true;
            }
        }
    }
    changed
}

pub fn fetch_github_repos_meta(
    repos: &[(String, String)],
    max_fetch: usize,
) -> std::collections::HashMap<String, GitHubRepoMeta> {
    let mut out = std::collections::HashMap::new();
    let mut to_fetch: Vec<(String, String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (owner, repo) in repos {
        let o = owner.trim();
        let r = repo.trim();
        if o.is_empty() || r.is_empty() {
            continue;
        }
        let key = format!("{}/{}", o.to_lowercase(), r.to_lowercase());
        if !seen.insert(key.clone()) {
            continue;
        }
        if let Some(cached) = cached_repo_meta(o, r) {
            out.insert(key, cached);
        } else if to_fetch.len() < max_fetch {
            to_fetch.push((key, o.to_string(), r.to_string()));
        }
    }

    if to_fetch.is_empty() {
        return out;
    }

    let agent = skills_http_agent(8);
    let token = std::env::var("GITHUB_TOKEN")
        .or_else(|_| std::env::var("GH_TOKEN"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    for (key, owner, repo) in to_fetch {
        let url = format!("https://api.github.com/repos/{owner}/{repo}");
        let mut req = agent.get(&url).set("User-Agent", "aitoolplus");
        if let Some(ref tok) = token {
            req = req.set("Authorization", &format!("Bearer {tok}"));
        }
        match req.call() {
            Ok(resp) => {
                if let Ok(val) = resp.into_json::<Value>() {
                    let stars = val
                        .get("stargazers_count")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let updated_at = val
                        .get("pushed_at")
                        .and_then(|v| v.as_str())
                        .and_then(rfc3339_ms)
                        .unwrap_or(0);
                    if updated_at > 0 || stars > 0 {
                        let meta = GitHubRepoMeta { stars, updated_at };
                        if let Ok(mut cache) = repo_meta_cache().write() {
                            cache.insert(key.clone(), meta);
                        }
                        out.insert(key, meta);
                    }
                }
            }
            Err(ureq::Error::Status(403 | 429, _)) => break,
            Err(_) => continue,
        }
    }

    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreSearchResult {
    pub count: usize,
    pub query: String,
    pub skills: Vec<StoreSkillItem>,
}

pub fn add_skill_repo(settings: &mut SkillSettings, repo: SkillRepo) {
    if !settings.repos.iter().any(|r| r.owner.eq_ignore_ascii_case(&repo.owner) && r.name.eq_ignore_ascii_case(&repo.name)) {
        settings.repos.push(repo);
    }
}

pub fn remove_skill_repo(settings: &mut SkillSettings, owner: &str, name: &str) {
    settings.repos.retain(|r| !(r.owner.eq_ignore_ascii_case(owner) && r.name.eq_ignore_ascii_case(name)));
}

pub fn discover_repo_skills(
    store: &SkillsStore,
    filter_repo: Option<&str>,
    filter_status: Option<&str>,
    query: Option<&str>,
) -> Vec<StoreSkillItem> {
    let mut all = curated_skills();
    for repo in &store.settings.repos {
        if !all.iter().any(|s| s.repo_owner.eq_ignore_ascii_case(&repo.owner) && s.repo_name.eq_ignore_ascii_case(&repo.name)) {
            all.push(StoreSkillItem {
                id: format!("{}/{}:{}", repo.owner, repo.name, repo.name),
                name: repo.name.clone(),
                skill_id: repo.name.clone(),
                source: format!("{}/{}", repo.owner, repo.name),
                installs: 0,
                description: format!("来自用户配置仓库 {}/{} (分支: {})", repo.owner, repo.name, repo.branch),
                repo_owner: repo.owner.clone(),
                repo_name: repo.name.clone(),
                repo_branch: Some(repo.branch.clone()),
                stars: None,
                updated_at: None,
            });
        }
    }
    apply_cached_repo_meta(&mut all);

    // Filter by repo
    if let Some(r) = filter_repo {
        if !r.is_empty() && r != "all" {
            all.retain(|s| s.source.eq_ignore_ascii_case(r) || format!("{}/{}", s.repo_owner, s.repo_name).eq_ignore_ascii_case(r));
        }
    }

    // Filter by installation status
    if let Some(st) = filter_status {
        if st == "installed" {
            all.retain(|item| {
                store.skills.iter().any(|s| {
                    s.name.eq_ignore_ascii_case(&item.skill_id)
                        || s.name.eq_ignore_ascii_case(&item.name)
                        || s.central_path.eq_ignore_ascii_case(&item.skill_id)
                })
            });
        } else if st == "uninstalled" {
            all.retain(|item| {
                !store.skills.iter().any(|s| {
                    s.name.eq_ignore_ascii_case(&item.skill_id)
                        || s.name.eq_ignore_ascii_case(&item.name)
                        || s.central_path.eq_ignore_ascii_case(&item.skill_id)
                })
            });
        }
    }

    // Filter by search query
    if let Some(q) = query {
        let q_clean = q.trim().to_lowercase();
        if !q_clean.is_empty() {
            all.retain(|s| {
                s.name.to_lowercase().contains(&q_clean)
                    || s.skill_id.to_lowercase().contains(&q_clean)
                    || s.source.to_lowercase().contains(&q_clean)
                    || s.description.to_lowercase().contains(&q_clean)
            });
        }
    }

    all
}

pub fn curated_skills() -> Vec<StoreSkillItem> {
    vec![
        StoreSkillItem {
            id: "vercel-labs/skills/find-skills".into(),
            name: "find-skills".into(),
            skill_id: "find-skills".into(),
            source: "vercel-labs/skills".into(),
            installs: 4_913_988,
            description: "搜索并发现适合当前任务的社区 Agent 技能".into(),
            repo_owner: "vercel-labs".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(44_881),
            updated_at: rfc3339_ms("2026-12-23T06:25:26Z"),
        },
        StoreSkillItem {
            id: "vercel-labs/agent-browser/agent-browser".into(),
            name: "agent-browser".into(),
            skill_id: "agent-browser".into(),
            source: "vercel-labs/agent-browser".into(),
            installs: 2_233_727,
            description: "无头浏览器自动化操作、表单交互与页面抓取技能".into(),
            repo_owner: "vercel-labs".into(),
            repo_name: "agent-browser".into(),
            repo_branch: Some("main".into()),
            stars: Some(56_758),
            updated_at: rfc3339_ms("2026-12-23T20:32:13Z"),
        },
        StoreSkillItem {
            id: "mattpocock/skills/grill-me".into(),
            name: "grill-me".into(),
            skill_id: "grill-me".into(),
            source: "mattpocock/skills".into(),
            installs: 1_760_673,
            description: "交互式深度需求追问与方案评审，提前暴露设计盲点".into(),
            repo_owner: "mattpocock".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(356_442),
            updated_at: rfc3339_ms("2026-12-23T14:30:54Z"),
        },
        StoreSkillItem {
            id: "mattpocock/skills/improve-codebase-architecture".into(),
            name: "improve-codebase-architecture".into(),
            skill_id: "improve-codebase-architecture".into(),
            source: "mattpocock/skills".into(),
            installs: 1_412_772,
            description: "扫描代码库架构瓶颈并给出可落地的重构方案".into(),
            repo_owner: "mattpocock".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(356_442),
            updated_at: rfc3339_ms("2026-12-23T14:30:54Z"),
        },
        StoreSkillItem {
            id: "mattpocock/skills/tdd".into(),
            name: "tdd".into(),
            skill_id: "tdd".into(),
            source: "mattpocock/skills".into(),
            installs: 1_390_746,
            description: "测试驱动开发（Red-Green-Refactor）工程工作流".into(),
            repo_owner: "mattpocock".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(356_442),
            updated_at: rfc3339_ms("2026-12-23T14:30:54Z"),
        },
        StoreSkillItem {
            id: "anthropics/skills/frontend-design".into(),
            name: "frontend-design".into(),
            skill_id: "frontend-design".into(),
            source: "anthropics/skills".into(),
            installs: 1_292_141,
            description: "前端界面与视觉美学指导：色彩层级、排版网格与动效质感".into(),
            repo_owner: "anthropics".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(211_416),
            updated_at: rfc3339_ms("2026-12-22T19:50:01Z"),
        },
        StoreSkillItem {
            id: "vercel-labs/agent-skills/web-design-guidelines".into(),
            name: "web-design-guidelines".into(),
            skill_id: "web-design-guidelines".into(),
            source: "vercel-labs/agent-skills".into(),
            installs: 1_015_815,
            description: "Web UI/UX 界面审查与设计规范检查清单".into(),
            repo_owner: "vercel-labs".into(),
            repo_name: "agent-skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(36_302),
            updated_at: rfc3339_ms("2026-12-11T12:34:38Z"),
        },
        StoreSkillItem {
            id: "vercel-labs/agent-skills/vercel-react-best-practices".into(),
            name: "vercel-react-best-practices".into(),
            skill_id: "vercel-react-best-practices".into(),
            source: "vercel-labs/agent-skills".into(),
            installs: 1_015_168,
            description: "React 与 Next.js 性能优化与工程最佳实践".into(),
            repo_owner: "vercel-labs".into(),
            repo_name: "agent-skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(36_302),
            updated_at: rfc3339_ms("2026-12-11T12:34:38Z"),
        },
        StoreSkillItem {
            id: "anthropics/skills/skill-creator".into(),
            name: "skill-creator".into(),
            skill_id: "skill-creator".into(),
            source: "anthropics/skills".into(),
            installs: 472_132,
            description: "规范化创建、调试与评估自定义 Agent Skill 的官方指南".into(),
            repo_owner: "anthropics".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(211_416),
            updated_at: rfc3339_ms("2026-12-22T19:50:01Z"),
        },
        StoreSkillItem {
            id: "anthropics/skills/pptx".into(),
            name: "pptx".into(),
            skill_id: "pptx".into(),
            source: "anthropics/skills".into(),
            installs: 284_544,
            description: "演示文稿 PPTX 创建、读取与专业排版编辑工具".into(),
            repo_owner: "anthropics".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(211_416),
            updated_at: rfc3339_ms("2026-12-22T19:50:01Z"),
        },
        StoreSkillItem {
            id: "anthropics/skills/pdf".into(),
            name: "pdf".into(),
            skill_id: "pdf".into(),
            source: "anthropics/skills".into(),
            installs: 257_036,
            description: "PDF 文档结构化提取、表格解析与生成处理工具".into(),
            repo_owner: "anthropics".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(211_416),
            updated_at: rfc3339_ms("2026-12-22T19:50:01Z"),
        },
        StoreSkillItem {
            id: "anthropics/skills/docx".into(),
            name: "docx".into(),
            skill_id: "docx".into(),
            source: "anthropics/skills".into(),
            installs: 244_585,
            description: "Word (.docx) 专业文档生成、解析与审阅修改工具".into(),
            repo_owner: "anthropics".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(211_416),
            updated_at: rfc3339_ms("2026-12-22T19:50:01Z"),
        },
        StoreSkillItem {
            id: "github/awesome-copilot/git-commit".into(),
            name: "git-commit".into(),
            skill_id: "git-commit".into(),
            source: "github/awesome-copilot".into(),
            installs: 50_706,
            description: "遵循 Conventional Commits 规范的 Git 提交信息助手".into(),
            repo_owner: "github".into(),
            repo_name: "awesome-copilot".into(),
            repo_branch: Some("main".into()),
            stars: Some(42_394),
            updated_at: rfc3339_ms("2026-12-23T05:51:00Z"),
        },
        StoreSkillItem {
            id: "JimLiu/baoyu-skills/baoyu-post-to-wechat".into(),
            name: "baoyu-post-to-wechat".into(),
            skill_id: "baoyu-post-to-wechat".into(),
            source: "JimLiu/baoyu-skills".into(),
            installs: 35_760,
            description: "微信公众号文章排版与一键发布工作流".into(),
            repo_owner: "JimLiu".into(),
            repo_name: "baoyu-skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(28_683),
            updated_at: rfc3339_ms("2026-11-20T05:47:41Z"),
        },
        StoreSkillItem {
            id: "github/awesome-copilot/excalidraw-diagram-generator".into(),
            name: "excalidraw-diagram-generator".into(),
            skill_id: "excalidraw-diagram-generator".into(),
            source: "github/awesome-copilot".into(),
            installs: 35_721,
            description: "自动生成架构图、流程图等 Excalidraw 矢量图".into(),
            repo_owner: "github".into(),
            repo_name: "awesome-copilot".into(),
            repo_branch: Some("main".into()),
            stars: Some(42_394),
            updated_at: rfc3339_ms("2026-12-23T05:51:00Z"),
        },
        StoreSkillItem {
            id: "JimLiu/baoyu-skills/baoyu-image-gen".into(),
            name: "baoyu-image-gen".into(),
            skill_id: "baoyu-image-gen".into(),
            source: "JimLiu/baoyu-skills".into(),
            installs: 35_513,
            description: "多模型 AI 图像生成与提示词创作工作流".into(),
            repo_owner: "JimLiu".into(),
            repo_name: "baoyu-skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(28_683),
            updated_at: rfc3339_ms("2026-11-20T05:47:41Z"),
        },
        StoreSkillItem {
            id: "claude-office-skills/skills/excel-automation".into(),
            name: "excel-automation".into(),
            skill_id: "excel-automation".into(),
            source: "claude-office-skills/skills".into(),
            installs: 17_078,
            description: "Excel 与电子表格公式、数据清洗透视与自动化脚本生成".into(),
            repo_owner: "claude-office-skills".into(),
            repo_name: "skills".into(),
            repo_branch: Some("main".into()),
            stars: Some(626),
            updated_at: rfc3339_ms("2026-01-31T14:03:56Z"),
        },
        StoreSkillItem {
            id: "ComposioHQ/awesome-claude-skills/content-research-writer".into(),
            name: "content-research-writer".into(),
            skill_id: "content-research-writer".into(),
            source: "ComposioHQ/awesome-claude-skills".into(),
            installs: 9_939,
            description: "多源调研、结构化大纲与高质量技术内容写作助手".into(),
            repo_owner: "ComposioHQ".into(),
            repo_name: "awesome-claude-skills".into(),
            repo_branch: Some("master".into()),
            stars: Some(82_157),
            updated_at: rfc3339_ms("2026-09-18T07:16:11Z"),
        },
        StoreSkillItem {
            id: "stellarlinkco/myclaude/test-cases".into(),
            name: "test-cases".into(),
            skill_id: "test-cases".into(),
            source: "stellarlinkco/myclaude".into(),
            installs: 1_320,
            description: "自动化测试用例设计与边界条件覆盖分析助手".into(),
            repo_owner: "stellarlinkco".into(),
            repo_name: "myclaude".into(),
            repo_branch: Some("master".into()),
            stars: Some(2_754),
            updated_at: rfc3339_ms("2026-05-04T04:25:57Z"),
        },
        StoreSkillItem {
            id: "tencent/browserskill/browser-skill".into(),
            name: "browser-skill".into(),
            skill_id: "browser-skill".into(),
            source: "tencent/browserskill".into(),
            installs: 717,
            description: "腾讯官方浏览器自动化技能：网页交互、DOM 操作与数据提取".into(),
            repo_owner: "tencent".into(),
            repo_name: "browserskill".into(),
            repo_branch: Some("main".into()),
            stars: Some(11_211),
            updated_at: rfc3339_ms("2026-12-23T09:21:56Z"),
        },
    ]
}

#[derive(Debug, Deserialize)]
struct SkillsShApiItem {
    pub id: String,
    #[serde(rename = "skillId")]
    pub skill_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub installs: u64,
    pub source: String,
}

#[derive(Debug, Deserialize)]
struct SkillsShApiResponse {
    #[serde(default)]
    pub skills: Vec<SkillsShApiItem>,
}

fn format_proxy(raw: &str) -> String {
    let raw = raw.trim();
    if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("socks5://") || raw.starts_with("socks5h://") {
        raw.to_string()
    } else if let Some(rest) = raw.strip_prefix("socks://") {
        format!("socks5://{rest}")
    } else {
        format!("http://{raw}")
    }
}

#[cfg(target_os = "windows")]
fn get_windows_system_proxy() -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegGetValueW, REG_ROUTINE_FLAGS};

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\0".encode_utf16().collect();
    let enable_name: Vec<u16> = "ProxyEnable\0".encode_utf16().collect();
    let mut proxy_enable: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;

    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(enable_name.as_ptr()),
            REG_ROUTINE_FLAGS(2), // RRF_RT_REG_DWORD
            None,
            Some(&mut proxy_enable as *mut u32 as _),
            Some(&mut size),
        )
    };
    if res != windows::Win32::Foundation::ERROR_SUCCESS || proxy_enable == 0 {
        return None;
    }

    let server_name: Vec<u16> = "ProxyServer\0".encode_utf16().collect();
    let mut buffer = [0u16; 512];
    let mut buf_size = (buffer.len() * 2) as u32;

    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(server_name.as_ptr()),
            REG_ROUTINE_FLAGS(1), // RRF_RT_REG_SZ
            None,
            Some(buffer.as_mut_ptr() as _),
            Some(&mut buf_size),
        )
    };
    if res != windows::Win32::Foundation::ERROR_SUCCESS {
        return None;
    }

    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    let server = String::from_utf16_lossy(&buffer[..len]);
    let server = server.trim();
    if server.is_empty() {
        return None;
    }

    if server.contains('=') {
        for part in server.split(';') {
            let part = part.trim();
            if let Some(rest) = part.strip_prefix("https=") {
                return Some(format_proxy(rest));
            }
        }
        for part in server.split(';') {
            let part = part.trim();
            if let Some(rest) = part.strip_prefix("http=") {
                return Some(format_proxy(rest));
            }
        }
        None
    } else {
        Some(format_proxy(&server))
    }
}

pub fn resolve_proxy() -> Option<String> {
    if std::env::var("AITOOLPLUS_PROXY_MODE").as_deref() == Ok("direct") {
        return None;
    }

    if let Ok(env_proxy) = std::env::var("ALL_PROXY")
        .or_else(|_| std::env::var("all_proxy"))
        .or_else(|_| std::env::var("HTTPS_PROXY"))
        .or_else(|_| std::env::var("https_proxy"))
        .or_else(|_| std::env::var("HTTP_PROXY"))
        .or_else(|_| std::env::var("http_proxy"))
    {
        let p = env_proxy.trim();
        if !p.is_empty() {
            return Some(format_proxy(p));
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(win_proxy) = get_windows_system_proxy() {
            return Some(win_proxy);
        }
    }

    None
}

pub fn skills_http_agent(timeout_secs: u64) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(timeout_secs))
        .timeout_write(std::time::Duration::from_secs(10));

    if let Some(proxy_str) = resolve_proxy() {
        tracing::info!("使用代理请求技能: {}", proxy_str);
        if let Ok(proxy) = ureq::Proxy::new(&proxy_str) {
            builder = builder.proxy(proxy);
        }
    }

    builder.build()
}

pub fn map_skills_request_error(e: &ureq::Error, action: &str) -> String {
    let err_str = e.to_string();
    let is_timeout = err_str.contains("10060")
        || err_str.to_lowercase().contains("timed out")
        || err_str.to_lowercase().contains("timeout");
    let is_conn_refused = err_str.contains("10061") || err_str.to_lowercase().contains("connection refused");
    let is_reset = err_str.contains("10054") || err_str.to_lowercase().contains("connection reset");

    if is_timeout {
        format!(
            "{action}超时：连接 skills.sh 技能库超时（境外网络）。\n请开启代理软件/科学上网，或在【系统设置 - 网络与代理】中配置代理。"
        )
    } else if is_conn_refused {
        format!(
            "{action}被拒绝：请检查本地代理软件是否已启动并在运行。"
        )
    } else if is_reset {
        format!(
            "{action}被重置：网络连接不稳定或被防火墙拦截，请尝试开启或更换代理节点。"
        )
    } else {
        format!("{action}失败: {err_str}")
    }
}

pub const SKILLS_SH_MAX_FETCH_LIMIT: usize = 200;

pub fn normalize_store_search_query(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_ascii_lowercase();
    let without_scheme = if lower.starts_with("https://") {
        &trimmed[8..]
    } else if lower.starts_with("http://") {
        &trimmed[7..]
    } else {
        trimmed
    };

    let without_scheme_lower = without_scheme.to_ascii_lowercase();
    let github_rest = if without_scheme_lower.starts_with("www.github.com/") {
        Some(&without_scheme[15..])
    } else if without_scheme_lower.starts_with("github.com/") {
        Some(&without_scheme[11..])
    } else {
        None
    };

    if let Some(rest) = github_rest {
        let path_only = rest.split(['?', '#']).next().unwrap_or(rest);
        let mut parts = path_only.split('/').filter(|s| !s.is_empty());
        if let (Some(owner), Some(raw_repo)) = (parts.next(), parts.next()) {
            let repo = if raw_repo.to_ascii_lowercase().ends_with(".git") && raw_repo.len() > 4 {
                &raw_repo[..raw_repo.len() - 4]
            } else {
                raw_repo
            };
            if !owner.is_empty() && !repo.is_empty() {
                return format!("{owner}/{repo}");
            }
        }
    }

    trimmed.to_string()
}

fn canonicalize_search_separators(s: &str) -> String {
    s.replace(['-', '_', '/', ':'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn rank_store_skills(query: &str, skills: Vec<StoreSkillItem>) -> Vec<StoreSkillItem> {
    let mut seen = std::collections::HashSet::new();
    let deduped: Vec<StoreSkillItem> = skills
        .into_iter()
        .filter(|s| seen.insert(s.id.to_lowercase()))
        .collect();

    let query_lower = query.trim().to_lowercase();
    if query_lower.is_empty() {
        return deduped;
    }

    let query_canon = canonicalize_search_separators(&query_lower);
    let query_tokens: Vec<&str> = query_canon.split_whitespace().collect();

    let mut scored_skills: Vec<(StoreSkillItem, i32)> = deduped
        .into_iter()
        .map(|item| {
            let id_lower = item.id.to_lowercase();
            let name_lower = item.name.to_lowercase();
            let source_lower = item.source.to_lowercase();
            let skill_id_lower = item.skill_id.to_lowercase();
            let repo_name_lower = item.repo_name.to_lowercase();

            let mut score = 0i32;

            if name_lower == query_lower
                || skill_id_lower == query_lower
                || source_lower == query_lower
                || id_lower == query_lower
            {
                score += 1500;
            }

            if repo_name_lower == query_lower {
                score += 300;
            }

            if !query_canon.is_empty()
                && (canonicalize_search_separators(&name_lower) == query_canon
                    || canonicalize_search_separators(&skill_id_lower) == query_canon
                    || canonicalize_search_separators(&repo_name_lower) == query_canon)
            {
                score += 1000;
            }

            if id_lower.contains(&query_lower)
                || name_lower.contains(&query_lower)
                || source_lower.contains(&query_lower)
            {
                score += 500;
            }

            let mut matched_count = 0usize;
            for token in &query_tokens {
                let in_id = id_lower.contains(token);
                let in_name = name_lower.contains(token);
                let in_source = source_lower.contains(token);
                let in_skill_id = skill_id_lower.contains(token);

                if in_id || in_name || in_source || in_skill_id {
                    matched_count += 1;
                    score += 100;
                    if in_name || in_skill_id {
                        score += 80;
                    }
                    if in_source {
                        score += 60;
                    }
                }
            }

            if matched_count == query_tokens.len() && !query_tokens.is_empty() {
                score += 1000;
            }

            // 安装量热度轻微加权作为平局加分
            score += ((item.installs as f64 + 1.0).log10() * 5.0) as i32;

            (item, score)
        })
        .collect();

    scored_skills.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.0.installs.cmp(&a.0.installs))
            .then_with(|| a.0.id.cmp(&b.0.id))
    });
    scored_skills.into_iter().map(|(s, _)| s).collect()
}

pub fn search_skills_store(
    query: &str,
    limit: usize,
    offset: usize,
) -> Result<StoreSearchResult, String> {
    let q = query.trim();
    if q.is_empty() {
        let curated = curated_skills();
        let total = curated.len();
        let iter = curated.into_iter().skip(offset);
        let paged: Vec<StoreSkillItem> = if limit > 0 {
            iter.take(limit).collect()
        } else {
            iter.collect()
        };
        return Ok(StoreSearchResult {
            count: total,
            query: String::new(),
            skills: paged,
        });
    }

    let normalized = normalize_store_search_query(q);
    let mut url =
        url::Url::parse("https://skills.sh/api/search").map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("q", &normalized)
        .append_pair("limit", &SKILLS_SH_MAX_FETCH_LIMIT.to_string());

    let agent = skills_http_agent(15);
    let resp: SkillsShApiResponse = agent
        .get(url.as_str())
        .call()
        .map_err(|e| map_skills_request_error(&e, "skills.sh 搜索"))?
        .into_json()
        .map_err(|e| format!("解析 skills.sh 响应失败: {e}"))?;

    let mut skills: Vec<StoreSkillItem> = resp
        .skills
        .into_iter()
        .filter_map(|s| {
            let parts: Vec<&str> = s.source.splitn(2, '/').collect();
            if parts.len() != 2 {
                return None;
            }
            let (owner, repo) = (parts[0].to_string(), parts[1].to_string());
            let skill_id = s.skill_id.unwrap_or_else(|| s.name.clone());
            Some(StoreSkillItem {
                id: s.id,
                name: s.name,
                skill_id,
                source: s.source,
                installs: s.installs,
                description: format!("来自 GitHub 仓库 {}/{}", owner, repo),
                repo_owner: owner,
                repo_name: repo,
                repo_branch: None,
                stars: None,
                updated_at: None,
            })
        })
        .collect();
    apply_cached_repo_meta(&mut skills);

    let ranked_skills = rank_store_skills(&normalized, skills);
    let total = ranked_skills.len();
    let iter = ranked_skills.into_iter().skip(offset);
    let paged: Vec<StoreSkillItem> = if limit > 0 {
        iter.take(limit).collect()
    } else {
        iter.collect()
    };

    Ok(StoreSearchResult {
        count: total,
        query: normalized,
        skills: paged,
    })
}

pub fn install_from_store(
    paths: &Paths,
    store: &mut SkillsStore,
    item: &StoreSkillItem,
) -> Result<String, String> {
    let repo_dir = central_repo_path(&store.settings, paths);
    std::fs::create_dir_all(&repo_dir).map_err(|e| e.to_string())?;

    let install_name = if item.skill_id.is_empty() {
        &item.name
    } else {
        &item.skill_id
    };

    if let Ok(temp_dir) = download_and_extract_github_repo(&item.repo_owner, &item.repo_name) {
        let target_source = locate_skill_dir_in_extracted(&temp_dir, None, install_name);
        if let Some(src) = target_source {
            let subpath = derive_subpath_in_extracted(&temp_dir, &src);
            let dest = repo_dir.join(install_name);
            if dest.exists() {
                let _ = remove_path(&dest);
            }
            let copy_res = copy_dir(&src, &dest);
            let _ = std::fs::remove_dir_all(&temp_dir);
            copy_res?;

            let mut skill = Skill::new(install_name, install_name);
            skill.source_type = "store".into();
            skill.source_ref = Some(format!(
                "https://github.com/{}/{}",
                item.repo_owner, item.repo_name
            ));
            skill.source_subpath = subpath;
            skill.user_note = Some(item.description.clone());
            skill.description = read_skill_description(&dest);
            skill.status = if has_valid_skill_md(&dest) {
                "ok".into()
            } else {
                "error".into()
            };
            upsert(store, skill);
            return Ok(install_name.to_string());
        }
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    // Fallback: use git clone if available
    let git_url = format!("https://github.com/{}/{}.git", item.repo_owner, item.repo_name);
    match crate::skill_git::install(store, paths, &git_url, Some(install_name)) {
        Ok(name) => Ok(name),
        Err(e) => Err(format!("从 GitHub 下载或克隆失败: {e}")),
    }
}

/// 从本地 ZIP 压缩包安装 Skill
/// 1. 解压 ZIP 到临时目录
/// 2. 递归扫描包含 SKILL.md 或 skill.md 的技能目录
/// 3. 复制到中央仓库并写入 SkillsStore
/// 4. 默认启用并在通用 Agent (~/.agents/skills) 中建立软链/Junction
pub fn install_from_zip(
    paths: &Paths,
    store: &mut SkillsStore,
    zip_path: &Path,
) -> Result<Vec<String>, String> {
    if !zip_path.exists() {
        return Err(format!("指定的 ZIP 文件不存在: {}", zip_path.display()));
    }

    let file = std::fs::File::open(zip_path).map_err(|e| format!("打开 ZIP 文件失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("解析 ZIP 压缩包失败: {e}"))?;

    let temp_dir = std::env::temp_dir().join(format!("aitoolplus-zip-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

    if let Err(e) = extract_zip_dereferencing_symlinks(&mut archive, &temp_dir) {
        let _ = std::fs::remove_dir_all(&temp_dir);
        return Err(e);
    }

    fn scan_skill_dirs(dir: &Path, depth: usize, acc: &mut Vec<PathBuf>) {
        if depth > 5 {
            return;
        }
        if dir.join("SKILL.md").is_file() || dir.join("skill.md").is_file() {
            acc.push(dir.to_path_buf());
            return;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    scan_skill_dirs(&p, depth + 1, acc);
                }
            }
        }
    }

    let mut found_skill_dirs = Vec::new();
    scan_skill_dirs(&temp_dir, 0, &mut found_skill_dirs);

    if found_skill_dirs.is_empty() {
        let _ = std::fs::remove_dir_all(&temp_dir);
        return Err("ZIP 压缩包中未找到包含 SKILL.md 的有效技能目录".to_string());
    }

    let zip_stem = zip_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();

    let repo_dir = central_repo_path(&store.settings, paths);
    std::fs::create_dir_all(&repo_dir).map_err(|e| e.to_string())?;

    let mut installed_names = Vec::new();

    for skill_dir in found_skill_dirs {
        let raw_name = if skill_dir == temp_dir {
            zip_stem.clone()
        } else {
            skill_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&zip_stem)
                .to_string()
        };

        let install_name = raw_name
            .trim()
            .trim_end_matches(DISABLED_SUFFIX)
            .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
        if install_name.is_empty() {
            continue;
        }

        let dst = repo_dir.join(&install_name);
        if dst.exists() {
            let _ = remove_path(&dst);
        }
        copy_dir(&skill_dir, &dst)?;

        let desc = read_skill_description(&dst);

        let mut entry = Skill::new(&install_name, &install_name);
        entry.source_type = "zip".to_string();
        entry.source_ref = Some(zip_path.to_string_lossy().to_string());
        entry.description = desc;
        entry.status = if has_valid_skill_md(&dst) {
            "ok".into()
        } else {
            "error".into()
        };
        entry.origin_tool = Some(ToolId::Agents.key().to_string());
        entry.enabled_tools = vec![ToolId::Agents.key().to_string()];
        entry.tags = vec!["ZIP导入".to_string()];

        let _ = sync_skill_to_tool(&store.settings, paths, &mut entry, ToolId::Agents);
        upsert(store, entry);
        installed_names.push(install_name);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);

    if installed_names.is_empty() {
        return Err("未成功安装任何有效技能".to_string());
    }

    Ok(installed_names)
}

// ---------------------------------------------------------------------------
// FS helpers
// ---------------------------------------------------------------------------

fn remove_dir_all_force(path: &Path) -> std::io::Result<()> {
    if let Err(_e) = std::fs::remove_dir_all(path) {
        fn make_writable(p: &Path) {
            if let Ok(entries) = std::fs::read_dir(p) {
                for entry in entries.flatten() {
                    let ep = entry.path();
                    if ep.is_dir() {
                        make_writable(&ep);
                    } else if let Ok(metadata) = ep.metadata() {
                        let mut perms = metadata.permissions();
                        if perms.readonly() {
                            perms.set_readonly(false);
                            let _ = std::fs::set_permissions(&ep, perms);
                        }
                    }
                }
            }
            if let Ok(metadata) = p.metadata() {
                let mut perms = metadata.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(p, perms);
                }
            }
        }
        make_writable(path);
        std::fs::remove_dir_all(path)?;
    }
    Ok(())
}

pub(crate) fn remove_path(path: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path);
    match meta {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {
            remove_dir_all_force(path).map_err(|e| e.to_string())
        }
        Ok(_) => {
            let _ = std::fs::remove_dir(path);
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_dir_all(path);
            Ok(())
        }
        Err(_) => Ok(()),
    }
}

pub(crate) fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    let mut visited = std::collections::HashSet::new();
    copy_dir_inner(src, dst, &mut visited, 0)
}

fn copy_dir_inner(
    src: &Path,
    dst: &Path,
    ancestors: &mut std::collections::HashSet<PathBuf>,
    depth: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Ok(());
    }
    let canon = std::fs::canonicalize(src).ok();
    if let Some(ref c) = canon {
        if !ancestors.insert(c.clone()) {
            return Ok(());
        }
    }
    let res = (|| -> Result<(), String> {
        std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let ty = entry.file_type().map_err(|e| e.to_string())?;
            let to = dst.join(entry.file_name());
            if ty.is_symlink() {
                match std::fs::metadata(&path) {
                    Ok(meta) if meta.is_dir() => {
                        copy_dir_inner(&path, &to, ancestors, depth + 1)?;
                    }
                    Ok(meta) if meta.is_file() => {
                        std::fs::copy(&path, &to).map_err(|e| e.to_string())?;
                    }
                    _ => {
                        // Skip dangling symlinks rather than aborting import/update.
                    }
                }
            } else if ty.is_dir() {
                copy_dir_inner(&path, &to, ancestors, depth + 1)?;
            } else if ty.is_file() {
                std::fs::copy(&path, &to).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    if let Some(ref c) = canon {
        ancestors.remove(c);
    }
    res
}

#[cfg(unix)]
fn make_relative(target: &Path, source: &Path) -> PathBuf {
    // link sits in <tool>/skills/<name>; repo may be anywhere.
    let _ = target;
    source.to_path_buf()
}

#[cfg(windows)]
fn junction_or_copy(source: &Path, target: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    // Remove any existing target file/directory/junction first
    let _ = remove_path(target);

    // Try creating an NTFS Directory Junction via cmd /c mklink /J (requires no admin privileges)
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(target)
        .arg(source)
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    match status {
        Ok(s) if s.success() && (target.exists() || target.symlink_metadata().is_ok()) => true,
        _ => copy_dir(source, target).is_ok(),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Paths, SkillsStore) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("data"));
        let store = SkillsStore::default();
        // central repo with two skills
        let repo = central_repo_path(&store.settings, &paths);
        for name in ["alpha-skill", "beta-skill"] {
            let dir_path = repo.join(name);
            std::fs::create_dir_all(&dir_path).unwrap();
            std::fs::write(dir_path.join("SKILL.md"), format!("# {name}\n")).unwrap();
        }
        (dir, paths, store)
    }

    #[test]
    fn scan_central_discovers_and_refreshes() {
        let (_dir, paths, mut store) = setup();
        assert_eq!(scan_central(&mut store, &paths), 2);
        assert_eq!(scan_central(&mut store, &paths), 0); // idempotent
        let alpha = store
            .skills
            .iter()
            .find(|s| s.name == "alpha-skill")
            .unwrap();
        assert_eq!(alpha.status, "ok");
        assert_eq!(alpha.central_path, "alpha-skill");
    }

    #[test]
    fn central_repo_path_setting_wins() {
        let (_dir, paths, mut store) = setup();
        store.settings.central_repo_path = Some("/custom/repo".into());
        assert_eq!(
            central_repo_path(&store.settings, &paths),
            PathBuf::from("/custom/repo")
        );
        store.settings.central_repo_path = Some("".into());
        assert_eq!(
            central_repo_path(&store.settings, &paths),
            paths.app_data.join("skills")
        );
    }

    #[test]
    fn sync_and_remove_lifecycle_with_targets() {
        let (_dir, paths, mut store) = setup();
        scan_central(&mut store, &paths);
        let id = store.skills[0].id.clone();

        // enable for claude_code + codex
        assert_eq!(toggle_tool(&mut store, &id, ToolId::ClaudeCode), Some(true));
        assert_eq!(toggle_tool(&mut store, &id, ToolId::Codex), Some(true));

        let report = sync_all(&mut store, &paths);
        let claude = report
            .iter()
            .find(|(t, _, _)| *t == ToolId::ClaudeCode)
            .unwrap();
        assert_eq!(claude.1, 1, "expected one ok sync");
        assert_eq!(claude.2, 0);

        // tool dir contains the skill
        let installed = paths
            .home
            .join(".claude")
            .join("skills")
            .join("alpha-skill");
        assert!(installed.join("SKILL.md").exists());
        let codex_installed = paths.home.join(".codex").join("skills").join("alpha-skill");
        assert!(codex_installed.join("SKILL.md").exists());

        // sync_details recorded per tool
        let skill = store.skills.iter().find(|s| s.id == id).unwrap();
        let details = skill.sync_details.as_ref().unwrap();
        assert_eq!(details["claude_code"]["status"], "ok");
        assert!(
            details["claude_code"]["targetPath"]
                .as_str()
                .is_some_and(|p| p.contains("alpha-skill"))
        );

        // disable + sync removes from the tool
        assert_eq!(
            toggle_tool(&mut store, &id, ToolId::ClaudeCode),
            Some(false)
        );
        let _ = sync_all(&mut store, &paths);
        assert!(
            !paths
                .home
                .join(".claude")
                .join("skills")
                .join("alpha-skill")
                .exists(),
            "disabled skill not removed"
        );
        // codex install untouched
        assert!(codex_installed.join("SKILL.md").exists());
    }

    #[test]
    fn kimi_opencode_omp_dirs_supported() {
        let (_dir, paths, _store) = setup();
        assert_eq!(
            tool_skills_dir(&paths, ToolId::Kimi).unwrap(),
            paths.home.join(".kimi-code").join("skills")
        );
        assert_eq!(
            tool_skills_dir(&paths, ToolId::OpenCode).unwrap(),
            paths.home.join(".config").join("opencode").join("skill")
        );
        assert_eq!(
            tool_skills_dir(&paths, ToolId::Mcode).unwrap(),
            paths.home.join(".minimax").join("skills")
        );
    }

    #[test]
    fn install_into_central_registers_on_next_scan() {
        let (dir, paths, mut store) = setup();
        scan_central(&mut store, &paths);
        let ext = dir.path().join("external").join("new-skill");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("SKILL.md"), "# new\n").unwrap();
        let name = install_into_central(&store.settings, &paths, &ext).unwrap();
        assert_eq!(name, "new-skill");
        assert_eq!(scan_central(&mut store, &paths), 1);
        assert!(store.skills.iter().any(|s| s.name == "new-skill"));
    }

    #[test]
    fn management_disabled_skips_sync() {
        let (_dir, paths, mut store) = setup();
        scan_central(&mut store, &paths);
        store.skills[0].management_enabled = false;
        store.skills[0].enabled_tools.push("claude_code".into());
        let report = sync_all(&mut store, &paths);
        assert!(report.is_empty());
        assert!(
            !paths
                .home
                .join(".claude")
                .join("skills")
                .join("alpha-skill")
                .exists()
        );
    }

    #[test]
    fn scan_and_import_existing_auto_enables_tool() {
        let (_dir, paths, mut store) = setup();
        let agents_skills = paths.home.join(".agents").join("skills").join("agents-skill");
        std::fs::create_dir_all(&agents_skills).unwrap();
        std::fs::write(agents_skills.join("SKILL.md"), "# agents-skill\n").unwrap();

        let imported = scan_and_import_existing(&paths, &mut store).unwrap();
        assert!(imported.contains(&"agents-skill".to_string()));

        let skill = store.skills.iter().find(|s| s.name == "agents-skill").unwrap();
        assert!(skill.is_enabled_in(ToolId::Agents));

        // Must remain a real directory, NOT a link!
        let is_link = agents_skills
            .symlink_metadata()
            .ok()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        assert!(!is_link, ".agents/skills must be a normal directory copy, not a link");
    }

    #[test]
    fn test_agents_tool_lifecycle() {
        let (_dir, paths, mut store) = setup();
        scan_central(&mut store, &paths);
        let id = store.skills[0].id.clone();

        // 1. Enable for Agents
        assert_eq!(toggle_tool(&mut store, &id, ToolId::Agents), Some(true));
        let skill = store.skills.iter_mut().find(|s| s.id == id).unwrap();
        sync_skill_to_tool(&store.settings, &paths, skill, ToolId::Agents).unwrap();

        let target = paths.home.join(".agents").join("skills").join("alpha-skill");
        assert!(target.join("SKILL.md").exists());
        let is_link = target
            .symlink_metadata()
            .ok()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        assert!(!is_link, "Agents skill must be a real directory copy, never a link/junction");

        let skill = store.skills.iter().find(|s| s.id == id).unwrap();
        assert!(skill.is_enabled_in(ToolId::Agents));
        let details = skill.sync_details.as_ref().unwrap();
        assert_eq!(details["agents"]["mode"], "copy");
        assert_eq!(details["agents"]["status"], "ok");

        // 2. Disable Agents: deletes target on disk and removes from enabled_tools
        assert_eq!(toggle_tool(&mut store, &id, ToolId::Agents), Some(false));
        let skill = store.skills.iter_mut().find(|s| s.id == id).unwrap();
        remove_skill_from_tool(&store.settings, &paths, skill, ToolId::Agents).unwrap();

        assert!(!target.exists(), "Target in .agents/skills must be deleted when disabled");
        assert!(!skill.is_enabled_in(ToolId::Agents));

        // 3. Scan again when target does not exist: stays disabled
        let _ = scan_and_import_existing(&paths, &mut store).unwrap();
        let skill = store.skills.iter().find(|s| s.id == id).unwrap();
        assert!(!skill.is_enabled_in(ToolId::Agents));
    }

    #[cfg(windows)]
    #[test]
    fn test_junction_creation_and_removal() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("source_skill");
        let dst = dir.path().join("target_skill");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("SKILL.md"), "# test\n").unwrap();

        assert!(junction_or_copy(&src, &dst));
        assert!(dst.join("SKILL.md").is_file());

        // Test remove_path does not delete source
        remove_path(&dst).unwrap();
        assert!(!dst.exists());
        assert!(src.join("SKILL.md").is_file());
    }

    #[test]
    fn test_restore_all_to_plain() {
        let (_dir, paths, mut store) = setup();
        let agents_skills = paths.home.join(".agents").join("skills").join("agents-skill");
        std::fs::create_dir_all(&agents_skills).unwrap();
        std::fs::write(agents_skills.join("SKILL.md"), "# agents-skill\n").unwrap();

        let _ = scan_and_import_existing(&paths, &mut store).unwrap();
        let skill = store.skills.iter().find(|s| s.name == "agents-skill").unwrap();
        assert_eq!(skill.origin_tool, Some("agents".to_string()));

        let (restored, errors) = restore_all_to_plain(&mut store, &paths);
        assert!(restored > 0);
        assert_eq!(errors, 0);

        // Verify that ~/.agents/skills/agents-skill is a regular directory and contains SKILL.md
        let target = paths.home.join(".agents").join("skills").join("agents-skill");
        assert!(target.join("SKILL.md").is_file());
        let is_link = target
            .symlink_metadata()
            .ok()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        assert!(!is_link, "Restored skill directory must not be a symlink/junction");
    }

    #[test]
    fn test_discover_repo_skills_and_repo_management() {
        let (_dir, _paths, mut store) = setup();
        assert!(!store.settings.repos.is_empty());

        let all = discover_repo_skills(&store, None, None, None);
        assert!(!all.is_empty());

        // Filter by repo
        let anthropic_skills = discover_repo_skills(&store, Some("anthropics/skills"), None, None);
        assert!(anthropic_skills.iter().all(|s| s.repo_owner == "anthropics"));

        // Add custom repo
        add_skill_repo(&mut store.settings, SkillRepo {
            owner: "my-org".into(),
            name: "my-custom-skills".into(),
            branch: "main".into(),
            enabled: true,
        });
        let with_custom = discover_repo_skills(&store, Some("my-org/my-custom-skills"), None, None);
        assert_eq!(with_custom.len(), 1);
        assert_eq!(with_custom[0].name, "my-custom-skills");

        // Remove custom repo
        remove_skill_repo(&mut store.settings, "my-org", "my-custom-skills");
        let after_remove = discover_repo_skills(&store, Some("my-org/my-custom-skills"), None, None);
        assert!(after_remove.is_empty());
    }

    #[test]
    fn curated_skills_has_no_placeholder_repos_and_has_metadata() {
        let items = curated_skills();
        assert!(items.len() >= 15);
        for banned in ["ponytail-ai/ponytail", "gpui-kit/skills", "skills/code-reviewer", "cexll/myclaude"] {
            assert!(
                !items.iter().any(|s| s.source.eq_ignore_ascii_case(banned)),
                "curated_skills must not contain removed repo {banned}"
            );
        }
        assert!(items.iter().all(|s| s.stars.is_some() && s.updated_at.is_some()));
        let repos = default_skill_repos();
        assert!(!repos.iter().any(|r| r.owner.eq_ignore_ascii_case("cexll") && r.name.eq_ignore_ascii_case("myclaude")));
        assert!(repos.iter().any(|r| r.owner == "stellarlinkco" && r.name == "myclaude"));
    }

    #[test]
    fn sort_store_skills_orders_by_installs_stars_updated_and_name() {
        let make = |name: &str, installs: u64, stars: Option<u64>, updated_at: Option<i64>| {
            StoreSkillItem {
                id: format!("o/r/{name}"),
                name: name.into(),
                skill_id: name.into(),
                source: "o/r".into(),
                installs,
                description: String::new(),
                repo_owner: "o".into(),
                repo_name: "r".into(),
                repo_branch: None,
                stars,
                updated_at,
            }
        };
        let base = vec![
            make("beta", 500, Some(10), Some(1_000)),
            make("alpha", 100, None, None),
            make("gamma", 300, Some(999), Some(3_000)),
            make("delta", 200, Some(50), Some(2_000)),
        ];

        let mut by_installs = base.clone();
        sort_store_skills(&mut by_installs, StoreSkillSort::Installs);
        assert_eq!(by_installs[0].name, "beta");
        assert_eq!(by_installs[3].name, "alpha");

        let mut by_stars = base.clone();
        sort_store_skills(&mut by_stars, StoreSkillSort::Stars);
        assert_eq!(by_stars[0].name, "gamma");
        assert_eq!(by_stars[1].name, "delta");
        assert_eq!(by_stars[2].name, "beta");
        assert_eq!(by_stars[3].name, "alpha");

        let mut by_updated = base.clone();
        sort_store_skills(&mut by_updated, StoreSkillSort::Updated);
        assert_eq!(by_updated[0].name, "gamma");
        assert_eq!(by_updated[1].name, "delta");
        assert_eq!(by_updated[2].name, "beta");
        assert_eq!(by_updated[3].name, "alpha");

        let mut by_name = base;
        sort_store_skills(&mut by_name, StoreSkillSort::Name);
        let names: Vec<&str> = by_name.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta", "delta", "gamma"]);
    }

    #[test]
    #[ignore]
    fn test_online_search_tencent_browser() {
        let res = search_skills_store("tencent browser", 20, 0).expect("search skills store");
        println!("Total count: {}", res.count);
        for (i, skill) in res.skills.iter().enumerate() {
            println!("#{}: id={}, name={}, source={}", i + 1, skill.id, skill.name, skill.source);
        }
        assert!(!res.skills.is_empty());
        assert!(res.skills[0].source.to_lowercase().contains("tencent") || res.skills[0].name.to_lowercase().contains("tencent"));
    }

    #[test]
    #[ignore]
    fn test_online_search_lark_suite_finds_oianthony() {
        let res = search_skills_store("lark-suite", SKILLS_SH_MAX_FETCH_LIMIT, 0)
            .expect("search skills store");
        let pos = res
            .skills
            .iter()
            .position(|s| s.source.eq_ignore_ascii_case("oianthony/lark-suite"));
        assert!(
            matches!(pos, Some(idx) if idx < 4),
            "expected oianthony/lark-suite in top 4 results, got pos={pos:?}"
        );
    }

    #[test]
    fn test_normalize_store_search_query() {
        assert_eq!(normalize_store_search_query("lark-suite"), "lark-suite");
        assert_eq!(
            normalize_store_search_query("  OiAnthony/lark-suite  "),
            "OiAnthony/lark-suite"
        );
        assert_eq!(
            normalize_store_search_query("https://github.com/OiAnthony/lark-suite"),
            "OiAnthony/lark-suite"
        );
        assert_eq!(
            normalize_store_search_query("https://github.com/OiAnthony/lark-suite.git"),
            "OiAnthony/lark-suite"
        );
        assert_eq!(
            normalize_store_search_query("http://www.github.com/OiAnthony/lark-suite/tree/main"),
            "OiAnthony/lark-suite"
        );
    }

    #[test]
    fn test_rank_store_skills_prioritizes_exact_lark_suite_over_high_install_partials() {
        let make_item = |id: &str, name: &str, owner: &str, repo: &str, installs: u64| StoreSkillItem {
            id: id.to_string(),
            name: name.to_string(),
            skill_id: name.to_string(),
            source: format!("{owner}/{repo}"),
            installs,
            description: String::new(),
            repo_owner: owner.to_string(),
            repo_name: repo.to_string(),
            repo_branch: None,
            stars: None,
            updated_at: None,
        };
        let items = vec![
            make_item("larksuite/cli/lark-doc", "lark-doc", "larksuite", "cli", 520_126),
            make_item("larksuite/cli/lark-base", "lark-base", "larksuite", "cli", 516_892),
            make_item("larksuite/cli/lark-suite", "lark-suite", "larksuite", "cli", 34),
            make_item("oianthony/lark-suite/lark-suite", "lark-suite", "oianthony", "lark-suite", 10),
        ];

        let ranked_hyphen = rank_store_skills("lark-suite", items.clone());
        assert_eq!(ranked_hyphen[0].source, "oianthony/lark-suite");
        let idx_oa = ranked_hyphen.iter().position(|s| s.source == "oianthony/lark-suite").unwrap();
        let idx_doc = ranked_hyphen.iter().position(|s| s.id == "larksuite/cli/lark-doc").unwrap();
        assert!(idx_oa < idx_doc);

        let ranked_space = rank_store_skills("lark suite", items);
        let idx_oa_space = ranked_space.iter().position(|s| s.source == "oianthony/lark-suite").unwrap();
        let idx_doc_space = ranked_space.iter().position(|s| s.id == "larksuite/cli/lark-doc").unwrap();
        assert!(idx_oa_space < idx_doc_space);
    }

    #[test]
    fn test_install_from_zip() {
        use std::io::Write;
        let (_dir, paths, mut store) = setup();

        let temp_dir = tempfile::tempdir().unwrap();
        let zip_path = temp_dir.path().join("my-test-skill.zip");
        let zip_file = std::fs::File::create(&zip_path).unwrap();
        let mut zip_writer = zip::ZipWriter::new(zip_file);

        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip_writer.start_file("my-test-skill/SKILL.md", options).unwrap();
        zip_writer.write_all(b"# My Test Skill\nDescription of my test skill.\n").unwrap();
        zip_writer.finish().unwrap();

        let installed = install_from_zip(&paths, &mut store, &zip_path).unwrap();
        assert_eq!(installed, vec!["my-test-skill".to_string()]);

        let skill = store.skills.iter().find(|s| s.name == "my-test-skill").unwrap();
        assert_eq!(skill.source_type, "zip");
        assert!(skill.tags.contains(&"ZIP导入".to_string()));
        assert!(paths.home.join(".agents").join("skills").join("my-test-skill").join("SKILL.md").exists());
    }

    #[test]
    fn deduplicate_skills_merges_duplicate_entries_preserving_original_metadata() {
        let mut store = SkillsStore::default();
        let mut original = Skill::new("docx", "docx");
        let original_id = original.id.clone();
        original.created_at = 1000;
        original.sort_index = 2;
        original.user_group = Some("Docs".into());
        original.user_note = Some("Primary docx skill".into());
        original.enabled_tools = vec!["agents".into()];

        let mut dup = Skill::new("docx", "docx");
        dup.created_at = 2000;
        dup.sort_index = 40;
        dup.enabled_tools = vec!["agents".into(), "claude_code".into()];
        dup.tags = vec!["imported".into()];

        store.skills = vec![original, dup];
        let removed = deduplicate_skills(&mut store);

        assert_eq!(removed, 1);
        assert_eq!(store.skills.len(), 1);
        let merged = &store.skills[0];
        assert_eq!(merged.id, original_id);
        assert_eq!(merged.sort_index, 2);
        assert_eq!(merged.created_at, 1000);
        assert_eq!(merged.user_group.as_deref(), Some("Docs"));
        assert_eq!(merged.user_note.as_deref(), Some("Primary docx skill"));
        assert_eq!(merged.enabled_tools, vec!["agents".to_string(), "claude_code".to_string()]);
        assert_eq!(merged.tags, vec!["imported".to_string()]);
    }

    #[test]
    fn upsert_updates_existing_skill_with_same_central_path_instead_of_duplicating() {
        let mut store = SkillsStore::default();
        let mut existing = Skill::new("apple-design", "apple-design");
        let existing_id = existing.id.clone();
        existing.sort_index = 5;
        existing.management_enabled = false;
        existing.user_group = Some("UI".into());
        existing.enabled_tools = vec!["agents".into()];
        store.skills.push(existing);

        let mut incoming = Skill::new("apple-design", "apple-design");
        incoming.source_type = "store".into();
        incoming.source_ref = Some("https://github.com/example/apple-design".into());

        upsert(&mut store, incoming);

        assert_eq!(store.skills.len(), 1);
        let kept = &store.skills[0];
        assert_eq!(kept.id, existing_id);
        assert_eq!(kept.sort_index, 5);
        assert!(!kept.management_enabled);
        assert_eq!(kept.source_type, "store");
        assert_eq!(kept.source_ref.as_deref(), Some("https://github.com/example/apple-design"));
        assert_eq!(kept.user_group.as_deref(), Some("UI"));
        assert_eq!(kept.enabled_tools, vec!["agents".to_string()]);
    }

    #[test]
    fn scan_central_heals_preexisting_duplicates() {
        let (_dir, paths, mut store) = setup();
        let s1 = Skill::new("alpha-skill", "alpha-skill");
        let s2 = Skill::new("alpha-skill", "alpha-skill");
        assert_ne!(s1.id, s2.id);
        store.skills = vec![s1, s2];

        let added = scan_central(&mut store, &paths);
        assert_eq!(added, 1);
        assert_eq!(store.skills.len(), 2);
        assert_eq!(
            store.skills.iter().filter(|s| s.name == "alpha-skill").count(),
            1
        );
    }

    #[test]
    fn test_parse_github_owner_repo() {
        assert_eq!(
            parse_github_owner_repo("https://github.com/larksuite/cli.git"),
            Some(("larksuite".into(), "cli".into()))
        );
        assert_eq!(
            parse_github_owner_repo("https://github.com/dickwu/apple-design-skill/"),
            Some(("dickwu".into(), "apple-design-skill".into()))
        );
        assert_eq!(
            parse_github_owner_repo("git@github.com:acme/my-skills.git"),
            Some(("acme".into(), "my-skills".into()))
        );
        assert_eq!(
            parse_github_owner_repo("larksuite/cli"),
            Some(("larksuite".into(), "cli".into()))
        );
        assert!(parse_github_owner_repo("https://example.com/foo/bar").is_none());
        assert!(parse_github_owner_repo("C:\\local\\path").is_none());
    }

    #[test]
    fn test_sync_skill_sources_from_lockfile() {
        let (_dir, paths, mut store) = setup();
        let agents_dir = paths.home.join(".agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::write(
            agents_dir.join(".skill-lock.json"),
            r#"{
              "version": 3,
              "skills": {
                "alpha-skill": {
                  "source": "larksuite/cli",
                  "sourceUrl": "https://github.com/larksuite/cli.git",
                  "skillPath": "skills/alpha-skill/SKILL.md"
                }
              }
            }"#,
        )
        .unwrap();

        store.skills.push(Skill::new("alpha-skill", "alpha-skill"));
        store.skills.push(Skill::new("local-only", "local-only"));

        let linked = sync_skill_sources_from_lockfiles(&mut store, &paths);
        assert_eq!(linked, 1);

        let alpha = store.skills.iter().find(|s| s.name == "alpha-skill").unwrap();
        assert_eq!(alpha.source_type, "store");
        assert_eq!(
            alpha.source_ref.as_deref(),
            Some("https://github.com/larksuite/cli")
        );
        assert_eq!(alpha.source_subpath.as_deref(), Some("skills/alpha-skill"));

        let local = store.skills.iter().find(|s| s.name == "local-only").unwrap();
        assert_eq!(local.source_type, "central");
        assert!(local.source_ref.is_none());
    }

    #[test]
    fn test_update_all_skips_local_skills_without_failure() {
        let (_dir, paths, mut store) = setup();
        let s = Skill::new("alpha-skill", "alpha-skill");
        store.skills.push(s);

        let report = update_all_skills_detailed(&mut store, &paths);
        assert_eq!(report.updated, 0);
        assert_eq!(report.skipped_local, 1);
        assert!(report.failed.is_empty());

        let (updated, failed) = update_all_skills(&mut store, &paths);
        assert_eq!(updated, 0);
        assert_eq!(failed, 0);
    }

    #[test]
    fn test_locate_skill_dir_prefers_subpath() {
        let temp = tempfile::tempdir().unwrap();
        let top = temp.path().join("cli-main");
        let target = top.join("skills").join("lark-doc");
        let other = top.join("examples").join("other");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(target.join("SKILL.md"), "# lark-doc").unwrap();
        std::fs::write(other.join("SKILL.md"), "# other").unwrap();

        let located =
            locate_skill_dir_in_extracted(temp.path(), Some("skills/lark-doc"), "lark-doc")
                .unwrap();
        assert_eq!(located, target);
        assert_eq!(
            derive_subpath_in_extracted(temp.path(), &located).as_deref(),
            Some("skills/lark-doc")
        );
    }

    #[test]
    fn test_skill_repo_url_parsing() {
        assert_eq!(
            skill_repo_url("store", Some("https://github.com/OiAnthony/lark-suite.git")),
            Some("https://github.com/OiAnthony/lark-suite".into())
        );
        assert_eq!(
            skill_repo_url("git", Some("git@github.com:dickwu/apple-design-skill.git")),
            Some("https://github.com/dickwu/apple-design-skill".into())
        );
        assert_eq!(
            skill_repo_url("store", Some("larksuite/cli")),
            Some("https://github.com/larksuite/cli".into())
        );
        assert_eq!(
            skill_repo_url("git", Some("https://gitlab.com/acme/skill-pack/")),
            Some("https://gitlab.com/acme/skill-pack".into())
        );
        assert!(skill_repo_url("local", Some("C:\\Users\\zhuzi\\skills\\foo")).is_none());
        assert!(skill_repo_url("central", Some("/tmp/my-skill")).is_none());
    }

    #[test]
    fn test_delete_records_tombstone_and_upsert_clears_it() {
        let mut store = SkillsStore::default();
        let s = Skill::new("lark-doc", "lark-doc");
        let sid = s.id.clone();
        upsert(&mut store, s);
        assert!(store.deleted_skills.is_empty());

        assert!(delete(&mut store, &sid));
        assert!(store.skills.is_empty());
        assert_eq!(store.deleted_skills.len(), 1);
        assert_eq!(store.deleted_skills[0].name, "lark-doc");

        upsert(&mut store, Skill::new("lark-doc", "lark-doc"));
        assert_eq!(store.skills.len(), 1);
        assert!(store.deleted_skills.is_empty());
    }

    #[test]
    fn test_reconcile_restore_deletes_tombstoned_and_preserves_extra_local() {
        let (_dir, paths, _) = setup();
        let now = now_ms();

        // Prepare local machine disk state:
        // - old-lark: was deleted in cloud (tombstone in cloud)
        // - extra-local: installed only on this machine (no tombstone)
        // - reinstalled-later: tombstoned in cloud earlier, but reinstalled locally AFTER tombstone
        for name in ["old-lark", "extra-local", "reinstalled-later"] {
            let cdir = paths.central_skills_dir().join(name);
            std::fs::create_dir_all(&cdir).unwrap();
            std::fs::write(cdir.join("SKILL.md"), format!("# {name}")).unwrap();

            let agents_dir = tool_skills_dir(&paths, ToolId::Agents).unwrap().join(name);
            std::fs::create_dir_all(&agents_dir).unwrap();
            std::fs::write(agents_dir.join("SKILL.md"), format!("# {name}")).unwrap();
        }

        let mut pre_restore = SkillsStore::default();
        let mut s_old = Skill::new("old-lark", "old-lark");
        s_old.created_at = now - 20_000;
        let mut s_extra = Skill::new("extra-local", "extra-local");
        s_extra.created_at = now - 10_000;
        let mut s_reinstalled = Skill::new("reinstalled-later", "reinstalled-later");
        s_reinstalled.created_at = now + 50_000;
        pre_restore.skills = vec![s_old, s_extra, s_reinstalled];

        let mut restored = SkillsStore::default();
        restored.skills.push(Skill::new("lark-suite", "lark-suite"));
        record_deleted_tombstone(&mut restored, "old-lark", now + 10_000);
        record_deleted_tombstone(&mut restored, "reinstalled-later", now + 10_000);

        let report = reconcile_skills_after_restore(&paths, Some(&pre_restore), &mut restored);
        assert_eq!(report.deleted_from_disk, vec!["old-lark".to_string()]);
        assert!(report.preserved_local.contains(&"extra-local".to_string()));
        assert!(report.preserved_local.contains(&"reinstalled-later".to_string()));

        // old-lark is wiped from central + agents dirs and does not resurrect on scan
        assert!(!paths.central_skills_dir().join("old-lark").exists());
        assert!(!tool_skills_dir(&paths, ToolId::Agents)
            .unwrap()
            .join("old-lark")
            .exists());
        let imported = scan_and_import_existing(&paths, &mut restored).unwrap();
        assert!(!imported.contains(&"old-lark".to_string()));
        assert!(!restored.skills.iter().any(|s| s.name == "old-lark"));

        // extra-local & reinstalled-later remain intact on disk and in store
        assert!(paths.central_skills_dir().join("extra-local").exists());
        assert!(restored.skills.iter().any(|s| s.name == "extra-local"));
        assert!(restored.skills.iter().any(|s| s.name == "reinstalled-later"));
    }

    #[test]
    fn test_prune_expired_tombstones_90_days() {
        let mut store = SkillsStore::default();
        let now = 1_800_000_000_000i64;
        let day_ms = 24 * 60 * 60 * 1000i64;
        store.deleted_skills.push(DeletedSkillTombstone {
            name: "expired-91d".into(),
            deleted_at: now - 91 * day_ms,
        });
        store.deleted_skills.push(DeletedSkillTombstone {
            name: "fresh-89d".into(),
            deleted_at: now - 89 * day_ms,
        });

        let pruned = prune_expired_tombstones(&mut store, now);
        assert_eq!(pruned, 1);
        assert_eq!(store.deleted_skills.len(), 1);
        assert_eq!(store.deleted_skills[0].name, "fresh-89d");
    }

    #[test]
    fn test_locate_skill_dir_resolves_windows_symlink_stub() {
        let temp = tempfile::tempdir().unwrap();
        let repo_root = temp.path().join("apple-design-skill-main");
        let stub_dir = repo_root.join("skills").join("apple-design");
        std::fs::create_dir_all(&stub_dir).unwrap();
        std::fs::write(
            repo_root.join("SKILL.md"),
            "---\nname: apple-design\ndescription: Real HIG\n---\n# Apple Design",
        )
        .unwrap();
        std::fs::write(stub_dir.join("SKILL.md"), "../../SKILL.md").unwrap();

        let located =
            locate_skill_dir_in_extracted(temp.path(), Some("skills/apple-design"), "apple-design")
                .unwrap();
        assert_eq!(located, repo_root);
        assert_eq!(derive_subpath_in_extracted(temp.path(), &located), None);
    }

    #[test]
    fn test_extract_zip_dereferences_file_and_dir_symlinks_and_blocks_escape() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let buf = std::io::Cursor::new(Vec::<u8>::new());
        let mut zw = zip::ZipWriter::new(buf);

        let file_opts = SimpleFileOptions::default().unix_permissions(0o644);
        zw.start_file("repo-main/SKILL.md", file_opts).unwrap();
        zw.write_all(b"---\nname: apple-design\ndescription: Real HIG\n---\n# Body")
            .unwrap();
        zw.start_file("repo-main/references/hig/buttons.md", file_opts)
            .unwrap();
        zw.write_all(b"# Buttons HIG").unwrap();

        let symlink_opts = SimpleFileOptions::default();
        zw.add_symlink(
            "repo-main/skills/apple-design/SKILL.md",
            "../../SKILL.md",
            symlink_opts,
        )
        .unwrap();
        zw.add_symlink(
            "repo-main/skills/apple-design/references",
            "../../references",
            symlink_opts,
        )
        .unwrap();
        zw.add_symlink(
            "repo-main/skills/apple-design/escape",
            "../../../../../../etc/passwd",
            symlink_opts,
        )
        .unwrap();

        let cursor = zw.finish().unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(cursor.into_inner())).unwrap();

        let dest = tempfile::tempdir().unwrap();
        extract_zip_dereferencing_symlinks(&mut archive, dest.path()).unwrap();

        let skill_dir = dest.path().join("repo-main/skills/apple-design");
        assert!(has_valid_skill_md(&skill_dir));
        let skill_md = std::fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
        assert!(skill_md.contains("# Body"));

        let ref_doc =
            std::fs::read_to_string(skill_dir.join("references/hig/buttons.md")).unwrap();
        assert_eq!(ref_doc, "# Buttons HIG");
        assert!(!skill_dir.join("escape").exists());
    }

    #[test]
    fn test_delete_skills_by_ids_removes_central_and_tool_links() {
        let (_dir, paths, mut store) = setup();
        let repo = central_repo_path(&store.settings, &paths);
        let codex_skills = paths.skills_dir(ToolId::Codex).unwrap();
        std::fs::create_dir_all(&codex_skills).unwrap();

        for name in ["alpha", "beta", "gamma"] {
            let dir = repo.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("SKILL.md"), format!("# {name}\n")).unwrap();
            let linked = codex_skills.join(name);
            std::fs::create_dir_all(&linked).unwrap();
            std::fs::write(linked.join("SKILL.md"), format!("# {name}\n")).unwrap();

            let mut skill = Skill::new(name, name);
            skill.id = format!("id-{name}");
            skill.enabled_tools = vec!["codex".into()];
            upsert(&mut store, skill);
        }

        let deleted = delete_skills_by_ids(
            &mut store,
            &paths,
            &["id-alpha".into(), "id-gamma".into(), "id-alpha".into()],
        );
        assert_eq!(deleted, vec!["alpha".to_string(), "gamma".to_string()]);
        assert_eq!(store.skills.len(), 1);
        assert_eq!(store.skills[0].id, "id-beta");

        assert!(!repo.join("alpha").exists());
        assert!(!repo.join("gamma").exists());
        assert!(repo.join("beta").exists());
        assert!(!codex_skills.join("alpha").exists());
        assert!(!codex_skills.join("gamma").exists());
        assert!(codex_skills.join("beta").exists());
    }

    #[test]
    fn test_find_existing_skill_conflicts_checks_store_and_central_dir() {
        let (_dir, paths, mut store) = setup();
        let repo = central_repo_path(&store.settings, &paths);
        std::fs::create_dir_all(repo.join("disk-only-skill")).unwrap();
        upsert(&mut store, Skill::new("store-skill", "store-skill"));

        let conflicts = find_existing_skill_conflicts(
            &store,
            &paths,
            &[
                "Store-Skill".into(),
                "disk-only-skill".into(),
                "fresh-skill".into(),
                "store-skill".into(),
            ],
        );
        assert_eq!(
            conflicts,
            vec!["Store-Skill".to_string(), "disk-only-skill".to_string()]
        );
    }

    #[test]
    fn test_inspect_zip_skill_names_detects_nested_and_root_skills() {
        use std::io::Write;
        let temp_dir = tempfile::tempdir().unwrap();

        let nested_zip = temp_dir.path().join("bundle.zip");
        {
            let file = std::fs::File::create(&nested_zip).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("repo-main/skills/alpha/SKILL.md", opts).unwrap();
            zw.write_all(b"# Alpha\n").unwrap();
            zw.start_file("repo-main/skills/alpha/references/guide.md", opts)
                .unwrap();
            zw.write_all(b"Guide").unwrap();
            zw.start_file("repo-main/skills/beta.disabled/skill.md", opts)
                .unwrap();
            zw.write_all(b"# Beta\n").unwrap();
            zw.finish().unwrap();
        }
        assert_eq!(
            inspect_zip_skill_names(&nested_zip).unwrap(),
            vec!["alpha".to_string(), "beta".to_string()]
        );

        let root_zip = temp_dir.path().join("my-root-skill.zip");
        {
            let file = std::fs::File::create(&root_zip).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("SKILL.md", opts).unwrap();
            zw.write_all(b"# Root\n").unwrap();
            zw.finish().unwrap();
        }
        assert_eq!(
            inspect_zip_skill_names(&root_zip).unwrap(),
            vec!["my-root-skill".to_string()]
        );
    }
}


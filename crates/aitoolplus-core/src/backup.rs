//! Portable local backup bundles and automatic backup rotation.
//!
//! Bundle format: ZIP with a versioned `manifest.json`, the app store and
//! settings, selected CLI config files, the central skills repository, and
//! optional custom files/directories. Restore paths are portable namespaces:
//! `appdata/...` and `home/...`; absolute paths are never trusted from ZIP
//! entry names, preventing traversal attacks.

use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::adapters::adapter_for;
use crate::paths::Paths;
use crate::settings::{AppSettings, BackupType};
use crate::tools::ToolId;

pub const BACKUP_SCHEMA: &str = "aitoolplus.backup.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub schema: String,
    pub app_version: String,
    pub created_at: String,
    pub entries: Vec<BackupManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifestEntry {
    pub archive_path: String,
    pub restore_target: String,
    pub kind: String,
}

#[derive(Debug, Clone, Default)]
pub struct BackupReport {
    pub output: PathBuf,
    pub file_count: usize,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConflictStrategy {
    #[default]
    Overwrite,
    Skip,
    SaveCopy,
}

#[derive(Debug, Clone, Default)]
pub struct RestoreOptions {
    pub allow_custom_absolute: bool,
    pub conflict_strategy: ConflictStrategy,
}

#[derive(Debug, Clone, Default)]
pub struct RestoreReport {
    pub restored: usize,
    pub overwritten: usize,
    pub skipped: Vec<String>,
    pub copies: Vec<PathBuf>,
}

/// All known configuration files that influence runtime behavior. Sessions
/// and package caches are intentionally excluded; skills content is included
/// separately from the central repo.
pub fn cli_config_files(paths: &Paths) -> Vec<PathBuf> {
    let mut files = vec![];
    for tool in ToolId::ALL {
        files.extend(paths.config_files(tool));
        if let Some(prompt) = adapter_for(tool).prompt_file(paths) {
            files.push(prompt);
        }
        if let Some(mcp) = crate::mcp::mcp_config_path(paths, tool) {
            files.push(mcp);
        }
    }
    // Runtime-owned auth/catalog/state files not all exposed by config_files.
    files.extend([
        paths.tool_root(ToolId::GeminiCli).join("oauth_creds.json"),
        paths.tool_root(ToolId::Pi).join("auth.json"),
        paths.tool_root(ToolId::Pi).join("models.json"),
        paths
            .tool_root(ToolId::ClaudeCode)
            .join("plugins")
            .join("installed_plugins.json"),
        paths
            .tool_root(ToolId::ClaudeCode)
            .join("plugins")
            .join("known_marketplaces.json"),
        paths.tool_root(ToolId::Dsh).join(".credentials.yaml"),
        crate::opencode_addons::config_path(
            paths,
            crate::opencode_addons::AddonKind::OhMyOpenAgent,
        ),
        crate::opencode_addons::config_path(
            paths,
            crate::opencode_addons::AddonKind::OhMyOpenCodeSlim,
        ),
    ]);
    files.sort();
    files.dedup();
    files
}

/// Create a local ZIP backup at `output`.
pub fn create_backup(
    paths: &Paths,
    settings: &AppSettings,
    output: &Path,
) -> Result<BackupReport, String> {
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = output.with_extension("zip.tmp");
    let file = File::create(&temp).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let mut manifest = BackupManifest {
        schema: BACKUP_SCHEMA.into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        entries: vec![],
    };
    let mut report = BackupReport {
        output: output.to_path_buf(),
        ..Default::default()
    };

    let mut excluded_keys = collect_excluded_skill_keys(paths, Some(settings));
    let mut added_filtered_store = false;
    if !excluded_keys.is_empty() && paths.store_file().is_file() {
        if let Ok(raw) = fs::read_to_string(paths.store_file()) {
            if let Ok(mut store) = serde_json::from_str::<crate::store::Store>(&raw) {
                for skill in &store.skills.skills {
                    if crate::skills::skill_matches_excluded(skill, &excluded_keys) {
                        for alias in [
                            AppSettings::normalize_skill_sync_key(&skill.central_path),
                            AppSettings::normalize_skill_sync_key(&skill.name),
                        ] {
                            if !alias.is_empty() {
                                excluded_keys.insert(alias);
                            }
                        }
                    }
                }
                store
                    .skills
                    .skills
                    .retain(|s| !crate::skills::skill_matches_excluded(s, &excluded_keys));
                store
                    .skills
                    .deleted_skills
                    .retain(|t| !excluded_keys.contains(&AppSettings::normalize_skill_sync_key(&t.name)));
                if let Ok(bytes) = serde_json::to_vec_pretty(&store) {
                    add_bytes(
                        &mut zip,
                        &bytes,
                        "appdata/store.json",
                        "appdata/store.json",
                        &mut manifest,
                        &mut report,
                    )?;
                    added_filtered_store = true;
                }
            }
        }
    }
    if !added_filtered_store {
        add_file_if_exists(
            &mut zip,
            &paths.store_file(),
            "appdata/store.json",
            "appdata/store.json",
            &mut manifest,
            &mut report,
        )?;
    }
    add_file_if_exists(
        &mut zip,
        &paths.settings_file(),
        "appdata/settings.json",
        "appdata/settings.json",
        &mut manifest,
        &mut report,
    )?;
    add_file_if_exists(
        &mut zip,
        &paths.app_data.join("antigravity_accounts.json"),
        "appdata/antigravity_accounts.json",
        "appdata/antigravity_accounts.json",
        &mut manifest,
        &mut report,
    )?;
    add_file_if_exists(
        &mut zip,
        &paths.gateway_dir().join("settings.json"),
        "appdata/gateway/settings.json",
        "appdata/gateway/settings.json",
        &mut manifest,
        &mut report,
    )?;

    if settings.backup_cli_config_files_enabled {
        for file in cli_config_files(paths) {
            if is_filtered(paths, settings, &file) {
                report.skipped.push(format!("filtered: {}", file.display()));
                continue;
            }
            let Some((archive, target)) = portable_target(paths, &file) else {
                report.skipped.push(file.display().to_string());
                continue;
            };
            add_file_if_exists(
                &mut zip,
                &file,
                &archive,
                &target,
                &mut manifest,
                &mut report,
            )?;
        }
    }

    // Central skill source contents (the DB alone is insufficient to restore).
    let skills = paths.central_skills_dir();
    if skills.is_dir() {
        add_skills_directory(
            &mut zip,
            &skills,
            "appdata/skills",
            "appdata/skills",
            &excluded_keys,
            &mut manifest,
            &mut report,
        )?;
    }

    for custom in &settings.backup_custom_entries {
        let source = PathBuf::from(&custom.source_path);
        if !source.exists()
            || source == paths.sync_file()
            || source.file_name() == Some(std::ffi::OsStr::new("sync.json"))
        {
            report.skipped.push(custom.source_path.clone());
            continue;
        }
        let archive_root = format!("custom/{}/content", sanitize_segment(&custom.id));
        let restore_target = custom
            .restore_path
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("custom/{}", sanitize_segment(&custom.id)));
        if source.is_dir() {
            add_directory(
                &mut zip,
                &source,
                &archive_root,
                &restore_target,
                &mut manifest,
                &mut report,
            )?;
        } else {
            add_file_if_exists(
                &mut zip,
                &source,
                &archive_root,
                &restore_target,
                &mut manifest,
                &mut report,
            )?;
        }
    }

    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("manifest.json", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(
        serde_json::to_string_pretty(&manifest)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    fs::rename(&temp, output).map_err(|e| e.to_string())?;
    Ok(report)
}

/// Checks if a filesystem path points to gateway audit logs or SQLite database files.
pub fn is_gateway_audit_path(file: &Path) -> bool {
    let s = file.to_string_lossy().replace('\\', "/");
    s.contains("/gateway/logs/")
        || s.ends_with("/gateway/logs")
        || s.ends_with("/gateway.db")
        || s.contains("/gateway.db-")
}

/// Checks if an archive or restore target path points to gateway audit logs or SQLite database.
pub fn is_gateway_audit_target(target: &str) -> bool {
    let s = target.replace('\\', "/");
    s.contains("gateway/logs/")
        || s.ends_with("gateway/logs")
        || s.ends_with("gateway.db")
        || s.contains("gateway.db-")
}

fn add_file_if_exists<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    source: &Path,
    archive: &str,
    target: &str,
    manifest: &mut BackupManifest,
    report: &mut BackupReport,
) -> Result<(), String> {
    if !source.is_file() {
        return Ok(());
    }
    // Never include gateway audit logs or SQLite audit databases in backups
    if is_gateway_audit_path(source) || is_gateway_audit_target(archive) || is_gateway_audit_target(target) {
        report.skipped.push(format!("excluded gateway audit: {}", source.display()));
        return Ok(());
    }
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(archive.replace('\\', "/"), options)
        .map_err(|e| e.to_string())?;
    let mut file = File::open(source).map_err(|e| e.to_string())?;
    std::io::copy(&mut file, zip).map_err(|e| e.to_string())?;
    manifest.entries.push(BackupManifestEntry {
        archive_path: archive.replace('\\', "/"),
        restore_target: target.replace('\\', "/"),
        kind: "file".into(),
    });
    report.file_count += 1;
    Ok(())
}

fn add_bytes<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    bytes: &[u8],
    archive: &str,
    target: &str,
    manifest: &mut BackupManifest,
    report: &mut BackupReport,
) -> Result<(), String> {
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(archive.replace('\\', "/"), options)
        .map_err(|e| e.to_string())?;
    zip.write_all(bytes).map_err(|e| e.to_string())?;
    manifest.entries.push(BackupManifestEntry {
        archive_path: archive.replace('\\', "/"),
        restore_target: target.replace('\\', "/"),
        kind: "file".into(),
    });
    report.file_count += 1;
    Ok(())
}

fn collect_excluded_skill_keys(
    paths: &Paths,
    settings: Option<&AppSettings>,
) -> std::collections::HashSet<String> {
    let mut keys = std::collections::HashSet::new();
    let sync_cfg = crate::settings::SyncSettings::load(&paths.sync_file());
    for raw in sync_cfg.backup_excluded_skills {
        let norm = AppSettings::normalize_skill_sync_key(&raw);
        if !norm.is_empty() {
            keys.insert(norm);
        }
    }
    if let Some(s) = settings {
        for raw in &s.backup_excluded_skills {
            let norm = AppSettings::normalize_skill_sync_key(raw);
            if !norm.is_empty() {
                keys.insert(norm);
            }
        }
    }
    keys
}

fn add_skills_directory<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    source: &Path,
    archive_root: &str,
    restore_root: &str,
    excluded_dirs: &std::collections::HashSet<String>,
    manifest: &mut BackupManifest,
    report: &mut BackupReport,
) -> Result<(), String> {
    let mut recorded_skips = std::collections::HashSet::new();
    for file in walk_files(source)? {
        if is_gateway_audit_path(&file) {
            report.skipped.push(format!("excluded gateway audit: {}", file.display()));
            continue;
        }
        let relative = file.strip_prefix(source).map_err(|e| e.to_string())?;
        let relative = slash(relative);
        let top = relative.split('/').next().unwrap_or("");
        let norm_top = AppSettings::normalize_skill_sync_key(top);
        if !norm_top.is_empty() && excluded_dirs.contains(&norm_top) {
            if recorded_skips.insert(norm_top) {
                report.skipped.push(format!("excluded local-only skill: {top}"));
            }
            continue;
        }
        let archive = format!("{archive_root}/{relative}");
        let target = format!("{restore_root}/{relative}");
        if is_gateway_audit_target(&archive) || is_gateway_audit_target(&target) {
            report.skipped.push(format!("excluded gateway audit: {}", file.display()));
            continue;
        }
        add_file_if_exists(
            zip,
            &file,
            &archive,
            &target,
            manifest,
            report,
        )?;
    }
    Ok(())
}

fn add_directory<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    source: &Path,
    archive_root: &str,
    restore_root: &str,
    manifest: &mut BackupManifest,
    report: &mut BackupReport,
) -> Result<(), String> {
    for file in walk_files(source)? {
        if is_gateway_audit_path(&file) {
            report.skipped.push(format!("excluded gateway audit: {}", file.display()));
            continue;
        }
        let relative = file.strip_prefix(source).map_err(|e| e.to_string())?;
        let relative = slash(relative);
        let archive = format!("{archive_root}/{relative}");
        let target = format!("{restore_root}/{relative}");
        if is_gateway_audit_target(&archive) || is_gateway_audit_target(&target) {
            report.skipped.push(format!("excluded gateway audit: {}", file.display()));
            continue;
        }
        add_file_if_exists(
            zip,
            &file,
            &archive,
            &target,
            manifest,
            report,
        )?;
    }
    Ok(())
}

fn walk_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = vec![];
    let mut ancestors = std::collections::HashSet::new();
    walk_files_inner(root, &mut files, &mut ancestors, 0)?;
    files.sort();
    Ok(files)
}

fn walk_files_inner(
    dir: &Path,
    files: &mut Vec<PathBuf>,
    ancestors: &mut std::collections::HashSet<PathBuf>,
    depth: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Ok(());
    }
    let canon = fs::canonicalize(dir).ok();
    if let Some(ref c) = canon {
        if !ancestors.insert(c.clone()) {
            return Ok(());
        }
    }
    let res = (|| -> Result<(), String> {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                match fs::metadata(&path) {
                    Ok(meta) if meta.is_dir() => {
                        if !is_gateway_audit_path(&path) {
                            walk_files_inner(&path, files, ancestors, depth + 1)?;
                        }
                    }
                    Ok(meta) if meta.is_file() => {
                        if !is_gateway_audit_path(&path) {
                            files.push(path);
                        }
                    }
                    _ => {}
                }
            } else if kind.is_dir() {
                if !is_gateway_audit_path(&path) {
                    walk_files_inner(&path, files, ancestors, depth + 1)?;
                }
            } else if kind.is_file() && !is_gateway_audit_path(&path) {
                files.push(path);
            }
        }
        Ok(())
    })();
    if let Some(ref c) = canon {
        ancestors.remove(c);
    }
    res
}

/// Inspect a backup archive and parse its manifest without extracting files.
pub fn inspect_backup(archive: &Path) -> Result<BackupManifest, String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut entry = zip.by_name("manifest.json").map_err(|e| e.to_string())?;
    let mut raw = String::new();
    entry.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    let manifest: BackupManifest = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if manifest.schema != BACKUP_SCHEMA {
        return Err(format!("unsupported backup schema: {}", manifest.schema));
    }
    Ok(manifest)
}

fn ensure_parent_dirs_overwrite(parent: &Path, boundary: Option<&Path>) -> Result<(), String> {
    if let Some(bound) = boundary {
        if let Ok(rel) = parent.strip_prefix(bound) {
            let mut cur = bound.to_path_buf();
            for comp in rel.components() {
                cur.push(comp);
                if let Ok(meta) = fs::symlink_metadata(&cur) {
                    if !meta.is_dir() || meta.file_type().is_symlink() {
                        crate::skills::remove_path(&cur)?;
                    }
                }
            }
        }
    }
    fs::create_dir_all(parent).map_err(|e| e.to_string())
}

/// Restore a bundle with custom options (conflict strategy and custom absolute targets).
pub fn restore_backup_with_options(
    paths: &Paths,
    archive: &Path,
    options: &RestoreOptions,
) -> Result<RestoreReport, String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let manifest: BackupManifest = {
        let mut entry = zip.by_name("manifest.json").map_err(|e| e.to_string())?;
        let mut raw = String::new();
        entry.read_to_string(&mut raw).map_err(|e| e.to_string())?;
        serde_json::from_str(&raw).map_err(|e| e.to_string())?
    };
    if manifest.schema != BACKUP_SCHEMA {
        return Err(format!("unsupported backup schema: {}", manifest.schema));
    }

    let will_overwrite_store = options.conflict_strategy == ConflictStrategy::Overwrite
        && manifest
            .entries
            .iter()
            .any(|e| e.restore_target == "appdata/store.json");
    let pre_restore_skills = if will_overwrite_store && paths.store_file().is_file() {
        std::fs::read_to_string(paths.store_file())
            .ok()
            .and_then(|raw| serde_json::from_str::<crate::store::Store>(&raw).ok())
            .map(|store| store.skills)
    } else {
        None
    };

    let mut excluded_keys = collect_excluded_skill_keys(paths, None);
    if let Some(ref prev) = pre_restore_skills {
        for skill in &prev.skills {
            if crate::skills::skill_matches_excluded(skill, &excluded_keys) {
                for alias in [
                    AppSettings::normalize_skill_sync_key(&skill.central_path),
                    AppSettings::normalize_skill_sync_key(&skill.name),
                ] {
                    if !alias.is_empty() {
                        excluded_keys.insert(alias);
                    }
                }
            }
        }
    }

    let mut report = RestoreReport::default();
    if options.conflict_strategy == ConflictStrategy::Overwrite {
        let mut restored_skill_names = std::collections::HashSet::new();
        for item in &manifest.entries {
            if let Some(rest) = item.restore_target.strip_prefix("appdata/skills/") {
                if let Some(seg) = rest.split('/').next() {
                    if !seg.is_empty() && seg != "." && seg != ".." && !seg.contains('\\') {
                        restored_skill_names.insert(seg.to_string());
                    }
                }
            }
        }
        let central_dir = paths.central_skills_dir();
        for skill_name in restored_skill_names {
            if excluded_keys.contains(&AppSettings::normalize_skill_sync_key(&skill_name)) {
                report
                    .skipped
                    .push(format!("local-only skill preserved: {skill_name}"));
                continue;
            }
            let skill_dir = central_dir.join(&skill_name);
            if skill_dir.exists() || skill_dir.symlink_metadata().is_ok() {
                let _ = crate::skills::remove_path(&skill_dir);
            }
        }
    }

    for item in manifest.entries {
        if let Some(rest) = item.restore_target.strip_prefix("appdata/skills/") {
            let top = rest.split('/').next().unwrap_or("");
            if excluded_keys.contains(&AppSettings::normalize_skill_sync_key(top)) {
                report
                    .skipped
                    .push(format!("local-only skill skipped: {}", item.restore_target));
                continue;
            }
        }
        let Some(target) =
            resolve_restore_target(paths, &item.restore_target, options.allow_custom_absolute)
        else {
            report.skipped.push(item.restore_target);
            continue;
        };
        let mut input = match zip.by_name(&item.archive_path) {
            Ok(file) => file,
            Err(error) => {
                report
                    .skipped
                    .push(format!("{}: {error}", item.archive_path));
                continue;
            }
        };

        let target_exists = target.exists() || target.symlink_metadata().is_ok();
        let final_target = if target_exists {
            match options.conflict_strategy {
                ConflictStrategy::Skip => {
                    report
                        .skipped
                        .push(format!("skipped existing: {}", target.display()));
                    continue;
                }
                ConflictStrategy::SaveCopy => {
                    let parent = target.parent().unwrap_or(Path::new(""));
                    let stem = target
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("file");
                    let ext = target.extension().and_then(|s| s.to_str());
                    let copy_name = if let Some(e) = ext {
                        format!("{stem}.restored.{e}")
                    } else {
                        format!("{stem}.restored")
                    };
                    let copy_path = parent.join(copy_name);
                    report.copies.push(copy_path.clone());
                    copy_path
                }
                ConflictStrategy::Overwrite => {
                    report.overwritten += 1;
                    target
                }
            }
        } else {
            target
        };

        if let Some(parent) = final_target.parent() {
            if options.conflict_strategy == ConflictStrategy::Overwrite {
                let boundary = if final_target.starts_with(&paths.app_data) {
                    Some(paths.app_data.as_path())
                } else if final_target.starts_with(&paths.home) {
                    Some(paths.home.as_path())
                } else {
                    None
                };
                ensure_parent_dirs_overwrite(parent, boundary)?;
            } else {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        if options.conflict_strategy == ConflictStrategy::Overwrite
            && fs::symlink_metadata(&final_target)
                .is_ok_and(|m| m.is_dir() || m.file_type().is_symlink())
        {
            crate::skills::remove_path(&final_target)?;
        }
        let temp = final_target.with_extension("restore.tmp");
        let mut output = File::create(&temp).map_err(|e| e.to_string())?;
        std::io::copy(&mut input, &mut output).map_err(|e| e.to_string())?;
        output.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&temp, &final_target).map_err(|e| e.to_string())?;
        report.restored += 1;
    }

    if will_overwrite_store && paths.store_file().is_file() {
        if let Ok(raw) = std::fs::read_to_string(paths.store_file()) {
            if let Ok(mut store) = serde_json::from_str::<crate::store::Store>(&raw) {
                let before_skills_len = store.skills.skills.len();
                let before_tombstones = store.skills.deleted_skills.clone();
                let sync_report = crate::skills::reconcile_skills_after_restore_with_exclusions(
                    paths,
                    pre_restore_skills.as_ref(),
                    &mut store.skills,
                    &excluded_keys,
                );
                let store_changed = !sync_report.deleted_from_disk.is_empty()
                    || !sync_report.preserved_local.is_empty()
                    || store.skills.skills.len() != before_skills_len
                    || store.skills.deleted_skills != before_tombstones;
                if store_changed {
                    tracing::info!(
                        deleted = ?sync_report.deleted_from_disk,
                        preserved = ?sync_report.preserved_local,
                        "Reconciled skills after backup restore"
                    );
                    if let Ok(serialized) = serde_json::to_string_pretty(&store) {
                        let temp = paths.store_file().with_extension("reconcile.tmp");
                        if std::fs::write(&temp, serialized).is_ok() {
                            let _ = std::fs::rename(&temp, paths.store_file());
                        }
                    }
                }
            }
        }
    }

    Ok(report)
}

/// Restore a bundle to current home/app-data paths. Custom absolute restore
/// paths must be enabled explicitly by the caller.
pub fn restore_backup(
    paths: &Paths,
    archive: &Path,
    allow_custom_absolute: bool,
) -> Result<RestoreReport, String> {
    restore_backup_with_options(
        paths,
        archive,
        &RestoreOptions {
            allow_custom_absolute,
            conflict_strategy: ConflictStrategy::Overwrite,
        },
    )
}

fn is_filtered(paths: &Paths, settings: &AppSettings, file: &Path) -> bool {
    let portable = portable_target(paths, file)
        .map(|(_, target)| target)
        .unwrap_or_else(|| slash(file));
    settings.backup_file_filter_rules.iter().any(|rule| {
        let rule_path = rule
            .file_path
            .replace('\\', "/")
            .trim_start_matches("~/")
            .to_string();
        portable == rule.file_path.replace('\\', "/")
            || portable.ends_with(&rule_path)
            || slash(file).ends_with(&rule_path)
    })
}

fn portable_target(paths: &Paths, file: &Path) -> Option<(String, String)> {
    if let Ok(relative) = file.strip_prefix(&paths.home) {
        let relative = slash(relative);
        return Some((format!("home/{relative}"), format!("home/{relative}")));
    }
    if let Ok(relative) = file.strip_prefix(&paths.app_data) {
        let relative = slash(relative);
        return Some((format!("appdata/{relative}"), format!("appdata/{relative}")));
    }
    None
}

fn resolve_restore_target(
    paths: &Paths,
    target: &str,
    allow_custom_absolute: bool,
) -> Option<PathBuf> {
    let normalized = Path::new(target);
    if unsafe_relative(normalized) {
        return None;
    }
    // Never restore sync.json (remote sync credentials and transport configuration)
    if target == "appdata/sync.json" || target.ends_with("/sync.json") {
        return None;
    }
    // Never restore gateway request audit logs or SQLite database
    if is_gateway_audit_target(target) {
        return None;
    }
    if let Some(rest) = target.strip_prefix("home/") {
        return Some(paths.home.join(rest));
    }
    if let Some(rest) = target.strip_prefix("appdata/") {
        return Some(paths.app_data.join(rest));
    }
    if let Some(rest) = target.strip_prefix("custom/") {
        return Some(paths.app_data.join("restored-custom").join(rest));
    }
    if allow_custom_absolute && normalized.is_absolute() {
        return Some(normalized.to_path_buf());
    }
    None
}

fn unsafe_relative(path: &Path) -> bool {
    path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) && !path.is_absolute()
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn sanitize_segment(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn auto_backup_dir_and_interval(paths: &Paths, settings: &AppSettings) -> Option<(PathBuf, u64)> {
    if !settings.auto_backup_enabled
        || (settings.backup_interval_hours == 0 && settings.auto_backup_interval_days == 0)
    {
        return None;
    }
    let interval_hours = if settings.backup_interval_hours > 0 {
        settings.backup_interval_hours
    } else {
        settings.auto_backup_interval_days.max(1) * 24
    };
    let directory = settings
        .local_backup_path
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths.local_snapshots_dir());
    Some((directory, u64::from(interval_hours) * 3600))
}

/// Fast read-only check for whether an automatic backup is currently due.
pub fn is_auto_backup_due(paths: &Paths, settings: &AppSettings) -> bool {
    let Some((directory, interval_secs)) = auto_backup_dir_and_interval(paths, settings) else {
        return false;
    };
    let latest_mtime = fs::read_dir(&directory).ok().and_then(|entries| {
        entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|ext| ext == "zip").unwrap_or(false))
            .filter_map(|e| e.metadata().ok().and_then(|m| m.modified().ok()))
            .max()
    });
    match latest_mtime {
        None => true,
        Some(mtime) => {
            mtime.elapsed().unwrap_or_default() >= std::time::Duration::from_secs(interval_secs)
        }
    }
}

/// Create an automatic backup if the configured interval is due; prune old
/// bundles to `auto_backup_max_keep` (0 = unlimited).
pub fn run_auto_backup_if_due(
    paths: &Paths,
    settings: &mut AppSettings,
) -> Result<Option<BackupReport>, String> {
    if !is_auto_backup_due(paths, settings) {
        return Ok(None);
    }
    let Some((directory, _interval_secs)) = auto_backup_dir_and_interval(paths, settings) else {
        return Ok(None);
    };
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;

    let now = chrono::Utc::now();
    let output = directory.join(format!(
        "aitoolplus-auto-{}.zip",
        now.format("%Y%m%d-%H%M%S")
    ));
    let report = create_backup(paths, settings, &output)?;
    let keep_count = if settings.backup_retain_count > 0 {
        settings.backup_retain_count
    } else {
        settings.auto_backup_max_keep as usize
    };
    if settings.backup_type == BackupType::Webdav && !settings.webdav.url.trim().is_empty() {
        // Cloud parity with CC-Switch: keep a single unified backup (aitoolplus-sync.zip) on the cloud,
        // while local retains multi-version timestamped snapshots.
        let sync_dir = paths.app_data.join("backups").join("sync");
        fs::create_dir_all(&sync_dir).map_err(|e| e.to_string())?;
        let sync_file = sync_dir.join("aitoolplus-sync.zip");
        let _ = fs::copy(&output, &sync_file);
        crate::webdav::upload(&settings.webdav, &sync_file)?;
        prune_remote_backups(&settings.webdav)?;
    } else if settings.backup_type == BackupType::S3
        && !settings.s3.endpoint.trim().is_empty()
        && !settings.s3.bucket.trim().is_empty()
    {
        // Cloud parity with CC-Switch: keep a single unified backup (aitoolplus-sync.zip) on the cloud,
        // while local retains multi-version timestamped snapshots.
        let sync_dir = paths.app_data.join("backups").join("sync");
        fs::create_dir_all(&sync_dir).map_err(|e| e.to_string())?;
        let sync_file = sync_dir.join("aitoolplus-sync.zip");
        let _ = fs::copy(&output, &sync_file);
        crate::s3::upload(&settings.s3, &sync_file)?;
        crate::s3::prune_remote_backups(&settings.s3)?;
    }
    settings.last_auto_backup_time = Some(now.to_rfc3339());
    prune_local_backups(&directory, keep_count)?;
    Ok(Some(report))
}

/// Prune legacy timestamped remote backups (aitoolplus-auto-* or aitoolplus-backup-*),
/// ensuring the cloud stores only the single unified sync file (aitoolplus-sync.zip).
pub fn prune_remote_backups(config: &crate::settings::WebDavConfig) -> Result<(), String> {
    let backups = crate::webdav::list(config)?;
    for backup in backups {
        if backup.name.starts_with("aitoolplus-auto-") || backup.name.starts_with("aitoolplus-backup-") {
            let _ = crate::webdav::delete(config, &backup.name);
        }
    }
    Ok(())
}

/// Prune older ZIP backups in `directory` keeping the `keep` newest files.
pub fn prune_local_backups(directory: &Path, keep: usize) -> Result<(), String> {
    if keep == 0 {
        return Ok(());
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return Ok(());
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("zip")
        })
        .collect();
    // Sort newest first by modified time
    files.sort_by(|a, b| {
        let meta_b = b.metadata().and_then(|m| m.modified()).ok();
        let meta_a = a.metadata().and_then(|m| m.modified()).ok();
        meta_b.cmp(&meta_a).then_with(|| b.cmp(a))
    });
    for file in files.into_iter().skip(keep) {
        let _ = fs::remove_file(file);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Paths, AppSettings) {
        let directory = tempfile::tempdir().unwrap();
        let paths = Paths::new(
            directory.path().join("home"),
            directory.path().join("appdata"),
        );
        fs::create_dir_all(&paths.app_data).unwrap();
        fs::create_dir_all(paths.tool_root(ToolId::ClaudeCode)).unwrap();
        fs::write(paths.store_file(), r#"{"schema_version":1}"#).unwrap();
        fs::write(paths.settings_file(), r#"{"language":"System"}"#).unwrap();
        fs::write(
            paths.primary_config(ToolId::ClaudeCode),
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://a.example"}}"#,
        )
        .unwrap();
        let skill = paths.central_skills_dir().join("test-skill");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "# test\n").unwrap();
        (directory, paths, AppSettings::default())
    }

    #[test]
    fn bundle_roundtrip_restores_store_cli_and_skills() {
        let (directory, paths, settings) = setup();
        let backup = directory.path().join("backup.zip");
        let report = create_backup(&paths, &settings, &backup).unwrap();
        assert!(backup.is_file());
        assert!(report.file_count >= 4);

        fs::remove_file(paths.store_file()).unwrap();
        fs::remove_file(paths.primary_config(ToolId::ClaudeCode)).unwrap();
        fs::remove_dir_all(paths.central_skills_dir()).unwrap();
        let restored = restore_backup(&paths, &backup, false).unwrap();
        assert!(restored.restored >= 4);
        assert!(paths.store_file().is_file());
        assert!(paths.primary_config(ToolId::ClaudeCode).is_file());
        assert!(
            paths
                .central_skills_dir()
                .join("test-skill")
                .join("SKILL.md")
                .is_file()
        );
    }

    #[test]
    fn manifest_rejects_parent_traversal() {
        let paths = Paths::new("/home/test", "/data/app");
        assert!(resolve_restore_target(&paths, "home/../../bad", false).is_none());
        assert!(resolve_restore_target(&paths, "appdata/good.json", false).is_some());
        assert!(resolve_restore_target(&paths, "custom/id/file", false).is_some());
    }

    #[test]
    fn automatic_backup_due_and_rotation() {
        let (directory, paths, mut settings) = setup();
        let output = directory.path().join("auto");
        settings.auto_backup_enabled = true;
        settings.local_backup_path = Some(output.to_string_lossy().to_string());
        settings.auto_backup_interval_days = 1;
        settings.auto_backup_max_keep = 2;
        assert!(
            run_auto_backup_if_due(&paths, &mut settings)
                .unwrap()
                .is_some()
        );
        assert!(settings.last_auto_backup_time.is_some());
        // same day: not due
        assert!(!is_auto_backup_due(&paths, &settings));
        assert!(
            run_auto_backup_if_due(&paths, &mut settings)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_is_auto_backup_due_matches_schedule() {
        let (directory, paths, mut settings) = setup();
        let output = directory.path().join("auto-check");
        settings.local_backup_path = Some(output.to_string_lossy().to_string());
        settings.auto_backup_enabled = false;
        settings.auto_backup_interval_days = 1;
        assert!(!is_auto_backup_due(&paths, &settings));
        assert!(!output.exists());

        settings.auto_backup_enabled = true;
        assert!(is_auto_backup_due(&paths, &settings));
        assert!(
            run_auto_backup_if_due(&paths, &mut settings)
                .unwrap()
                .is_some()
        );
        assert!(!is_auto_backup_due(&paths, &settings));
    }

    #[test]
    fn file_filter_excludes_selected_cli_file() {
        let (directory, paths, mut settings) = setup();
        settings
            .backup_file_filter_rules
            .push(crate::settings::BackupFileFilterRule {
                tool: "claude_code".into(),
                file_path: "~/.claude/settings.json".into(),
            });
        let backup = directory.path().join("filtered.zip");
        let report = create_backup(&paths, &settings, &backup).unwrap();
        assert!(
            report
                .skipped
                .iter()
                .any(|item| item.contains("settings.json"))
        );
        let file = File::open(backup).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        assert!(zip.by_name("home/.claude/settings.json").is_err());
    }

    #[test]
    fn custom_entry_restores_to_safe_appdata_sandbox_by_default() {
        let (directory, paths, mut settings) = setup();
        let custom = directory.path().join("custom.txt");
        fs::write(&custom, "custom-content").unwrap();
        settings
            .backup_custom_entries
            .push(crate::settings::BackupCustomEntry {
                id: "custom-one".into(),
                source_path: custom.to_string_lossy().to_string(),
                restore_path: None,
            });
        let backup = directory.path().join("custom.zip");
        create_backup(&paths, &settings, &backup).unwrap();
        restore_backup(&paths, &backup, false).unwrap();
        assert!(
            paths
                .app_data
                .join("restored-custom")
                .join("custom-one")
                .is_file()
        );
    }

    #[test]
    fn inspect_backup_reads_manifest() {
        let (directory, paths, settings) = setup();
        let backup = directory.path().join("inspect.zip");
        create_backup(&paths, &settings, &backup).unwrap();
        let manifest = inspect_backup(&backup).unwrap();
        assert_eq!(manifest.schema, BACKUP_SCHEMA);
        assert!(!manifest.entries.is_empty());
    }

    #[test]
    fn conflict_strategies_skip_and_save_copy() {
        let (directory, paths, settings) = setup();
        let backup = directory.path().join("conflict.zip");
        create_backup(&paths, &settings, &backup).unwrap();

        // 1. Modify existing store file
        fs::write(paths.store_file(), r#"{"modified": true}"#).unwrap();

        // 2. Restore with Skip
        let report_skip = restore_backup_with_options(
            &paths,
            &backup,
            &RestoreOptions {
                allow_custom_absolute: false,
                conflict_strategy: ConflictStrategy::Skip,
            },
        )
        .unwrap();
        assert!(report_skip.skipped.iter().any(|s| s.contains("store.json")));
        assert_eq!(
            fs::read_to_string(paths.store_file()).unwrap(),
            r#"{"modified": true}"#
        );

        // 3. Restore with SaveCopy
        let report_copy = restore_backup_with_options(
            &paths,
            &backup,
            &RestoreOptions {
                allow_custom_absolute: false,
                conflict_strategy: ConflictStrategy::SaveCopy,
            },
        )
        .unwrap();
        assert!(!report_copy.copies.is_empty());
        assert!(
            report_copy
                .copies
                .iter()
                .any(|p| p.to_string_lossy().contains("store.restored.json"))
        );
        // Original remains untouched
        assert_eq!(
            fs::read_to_string(paths.store_file()).unwrap(),
            r#"{"modified": true}"#
        );

        // 4. Restore with Overwrite
        let report_overwrite = restore_backup_with_options(
            &paths,
            &backup,
            &RestoreOptions {
                allow_custom_absolute: false,
                conflict_strategy: ConflictStrategy::Overwrite,
            },
        )
        .unwrap();
        assert!(report_overwrite.overwritten > 0);
        assert_eq!(
            fs::read_to_string(paths.store_file()).unwrap(),
            r#"{"schema_version":1}"#
        );
    }

    #[test]
    fn antigravity_accounts_backed_up_and_restored() {
        let (directory, paths, settings) = setup();
        let accounts_file = paths.app_data.join("antigravity_accounts.json");
        fs::write(&accounts_file, r#"{"accounts":[{"email":"user@gmail.com","refresh_token":"rt_123"}]}"#).unwrap();

        let backup = directory.path().join("ag_backup.zip");
        let report = create_backup(&paths, &settings, &backup).unwrap();
        assert!(report.file_count >= 3);

        // Delete local accounts file
        fs::remove_file(&accounts_file).unwrap();
        assert!(!accounts_file.exists());

        // Restore
        let restore_report = restore_backup(&paths, &backup, false).unwrap();
        assert!(restore_report.restored >= 3);
        assert!(accounts_file.exists());
        let content = fs::read_to_string(&accounts_file).unwrap();
        assert!(content.contains("user@gmail.com"));
        assert!(content.contains("rt_123"));
    }

    #[test]
    fn backup_excludes_sync_settings_and_never_overwrites_local_sync() {
        let (directory, paths_a, mut settings_a) = setup();

        // Machine A: configured with WebDAV
        settings_a.backup_type = BackupType::Webdav;
        settings_a.webdav.url = "https://dav.machine-a.com".into();
        settings_a.webdav.username = "user_a".into();
        settings_a.webdav.password = "machine_a_super_secret".into();
        settings_a.save(&paths_a.settings_file()).unwrap();

        assert!(paths_a.sync_file().is_file());
        assert!(paths_a.settings_file().is_file());

        // Create backup on Machine A
        let backup = directory.path().join("backup_a.zip");
        let report = create_backup(&paths_a, &settings_a, &backup).unwrap();
        assert!(report.file_count >= 3);

        // Verify ZIP contents
        let manifest = inspect_backup(&backup).unwrap();
        for entry in &manifest.entries {
            assert!(!entry.archive_path.contains("sync.json"), "sync.json must not be in archive");
            assert!(!entry.restore_target.contains("sync.json"), "sync.json must not be in restore target");
        }

        // Check raw zip file for settings.json content
        let file = File::open(&backup).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut settings_entry = zip.by_name("appdata/settings.json").unwrap();
        let mut settings_json = String::new();
        settings_entry.read_to_string(&mut settings_json).unwrap();
        assert!(!settings_json.contains("machine_a_super_secret"));
        assert!(!settings_json.contains("machine-a.com"));
        assert!(!settings_json.contains("webdav"));

        // Machine B: has its own WebDAV config
        let machine_b_dir = directory.path().join("machine_b");
        let paths_b = Paths::new(machine_b_dir.join("home"), machine_b_dir.join("appdata"));
        fs::create_dir_all(&paths_b.app_data).unwrap();

        let mut settings_b = AppSettings::default();
        settings_b.backup_type = BackupType::Webdav;
        settings_b.webdav.url = "https://dav.machine-b.com".into();
        settings_b.webdav.username = "user_b".into();
        settings_b.webdav.password = "machine_b_local_password".into();
        settings_b.save(&paths_b.settings_file()).unwrap();

        // Restore Machine A's backup on Machine B
        let restore_report = restore_backup(&paths_b, &backup, false).unwrap();
        assert!(restore_report.restored >= 2);

        // Machine B's sync credentials must NOT be overwritten!
        let reloaded_b = AppSettings::load(&paths_b.settings_file());
        assert_eq!(reloaded_b.backup_type, BackupType::Webdav);
        assert_eq!(reloaded_b.webdav.url, "https://dav.machine-b.com");
        assert_eq!(reloaded_b.webdav.username, "user_b");
        assert_eq!(reloaded_b.webdav.password, "machine_b_local_password");
    }

    #[test]
    fn backup_excludes_gateway_audit_data_and_logs() {
        let (directory, paths, mut settings) = setup();

        // Prepare gateway files:
        // 1. settings.json (should be backed up)
        let gw_dir = paths.gateway_dir();
        fs::create_dir_all(&gw_dir).unwrap();
        fs::write(gw_dir.join("settings.json"), r#"{"port":15721,"failover_enabled":true}"#).unwrap();

        // 2. gateway.db and journal files (MUST NOT be backed up)
        fs::write(gw_dir.join("gateway.db"), "SQLITE_AUDIT_LOG_DATABASE_DATA").unwrap();
        fs::write(gw_dir.join("gateway.db-wal"), "WAL_DATA").unwrap();

        // 3. gateway/logs/{req_id}.json payload files (MUST NOT be backed up)
        let logs_dir = paths.gateway_logs_dir();
        fs::create_dir_all(&logs_dir).unwrap();
        fs::write(logs_dir.join("req_12345.json"), r#"{"inbound":"large payload"}"#).unwrap();
        fs::write(logs_dir.join("req_67890.json"), r#"{"response":"huge stream"}"#).unwrap();

        // Even if custom backup entries include the appdata directory
        settings.backup_custom_entries.push(crate::settings::BackupCustomEntry {
            id: "appdata-custom".into(),
            source_path: paths.app_data.to_string_lossy().to_string(),
            restore_path: None,
        });

        let backup = directory.path().join("backup_with_gw.zip");
        let report = create_backup(&paths, &settings, &backup).unwrap();
        assert!(report.file_count >= 4);

        // Inspect backup manifest
        let manifest = inspect_backup(&backup).unwrap();

        // Ensure gateway settings IS in manifest
        assert!(manifest.entries.iter().any(|e| e.archive_path == "appdata/gateway/settings.json"));

        // Ensure gateway.db and gateway/logs are NOT anywhere in manifest
        for entry in &manifest.entries {
            assert!(!entry.archive_path.contains("gateway.db"), "gateway.db must not be in archive: {}", entry.archive_path);
            assert!(!entry.archive_path.contains("gateway/logs"), "gateway logs must not be in archive: {}", entry.archive_path);
            assert!(!entry.restore_target.contains("gateway.db"), "gateway.db must not be in restore target: {}", entry.restore_target);
            assert!(!entry.restore_target.contains("gateway/logs"), "gateway logs must not be in restore target: {}", entry.restore_target);
        }

        // Test restore safety
        assert!(resolve_restore_target(&paths, "appdata/gateway/gateway.db", false).is_none());
        assert!(resolve_restore_target(&paths, "appdata/gateway/logs/req_123.json", false).is_none());
    }

    #[test]
    fn cloud_parity_single_backup_and_prune_legacy() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let remote_files = Arc::new(Mutex::new(vec![
            "aitoolplus-sync.zip".to_string(),
            "aitoolplus-auto-20261018-015045.zip".to_string(),
            "aitoolplus-auto-20261019-015105.zip".to_string(),
            "aitoolplus-backup-manual.zip".to_string(),
        ]));
        let deleted_files = Arc::new(Mutex::new(Vec::<String>::new()));

        let files_for_server = remote_files.clone();
        let deleted_for_server = deleted_files.clone();

        let server = std::thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.is_empty() {
                    break;
                }
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();

                // Consume headers
                loop {
                    line.clear();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                }

                if method == "PROPFIND" {
                    let guard = files_for_server.lock().unwrap();
                    let mut body = String::from(r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">"#);
                    for f in guard.iter() {
                        body.push_str(&format!(
                            r#"<d:response><d:href>/aitoolplus/{f}</d:href></d:response>"#
                        ));
                    }
                    body.push_str("</d:multistatus>");
                    let resp = format!(
                        "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else if method == "DELETE" {
                    let fname = path.rsplit('/').next().unwrap_or("").to_string();
                    deleted_for_server.lock().unwrap().push(fname);
                    let resp = "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                } else if method == "PUT" || method == "MKCOL" {
                    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                }
            }
        });

        let config = crate::settings::WebDavConfig {
            url: format!("http://{addr}"),
            username: "u".into(),
            password: "p".into(),
            remote_directory: "aitoolplus".into(),
        };

        // Run prune_remote_backups: it should delete all auto and backup files, leaving aitoolplus-sync.zip untouched.
        assert!(prune_remote_backups(&config).is_ok());
        let deleted = deleted_files.lock().unwrap().clone();
        assert_eq!(deleted.len(), 3);
        assert!(deleted.contains(&"aitoolplus-auto-20261018-015045.zip".to_string()));
        assert!(deleted.contains(&"aitoolplus-auto-20261019-015105.zip".to_string()));
        assert!(deleted.contains(&"aitoolplus-backup-manual.zip".to_string()));
        assert!(!deleted.contains(&"aitoolplus-sync.zip".to_string()));

        let _ = server.join();
    }

    #[test]
    fn test_restore_backup_syncs_skill_tombstones_and_preserves_extra_local_skills() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings::default();

        // Machine A: has `lark-suite`, deleted `lark-doc`
        let paths_a = Paths::new(dir.path().join("a_home"), dir.path().join("a_app"));
        fs::create_dir_all(paths_a.central_skills_dir().join("lark-suite")).unwrap();
        fs::write(
            paths_a.central_skills_dir().join("lark-suite").join("SKILL.md"),
            "# lark-suite",
        )
        .unwrap();

        let mut store_a_handle = crate::store::StoreHandle::open(&paths_a).unwrap();
        let now = crate::skills::now_ms();
        store_a_handle
            .update(|db| {
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("lark-suite", "lark-suite"));
                crate::skills::record_deleted_tombstone(
                    &mut db.skills,
                    "lark-doc",
                    now + 60_000,
                );
            })
            .unwrap();

        let archive = dir.path().join("sync.zip");
        create_backup(&paths_a, &settings, &archive).unwrap();

        // Machine B: has `lark-doc` (should be deleted) and `extra-pc-skill` (should stay)
        let paths_b = Paths::new(dir.path().join("b_home"), dir.path().join("b_app"));
        for name in ["lark-doc", "extra-pc-skill"] {
            let central = paths_b.central_skills_dir().join(name);
            fs::create_dir_all(&central).unwrap();
            fs::write(central.join("SKILL.md"), format!("# {name}")).unwrap();

            let agents = crate::skills::tool_skills_dir(&paths_b, crate::tools::ToolId::Agents)
                .unwrap()
                .join(name);
            fs::create_dir_all(&agents).unwrap();
            fs::write(agents.join("SKILL.md"), format!("# {name}")).unwrap();
        }
        let mut store_b_handle = crate::store::StoreHandle::open(&paths_b).unwrap();
        store_b_handle
            .update(|db| {
                let mut s_doc = crate::skills::Skill::new("lark-doc", "lark-doc");
                s_doc.created_at = now - 10_000;
                let mut s_extra = crate::skills::Skill::new("extra-pc-skill", "extra-pc-skill");
                s_extra.created_at = now - 5_000;
                db.skills.skills.push(s_doc);
                db.skills.skills.push(s_extra);
            })
            .unwrap();

        restore_backup(&paths_b, &archive, false).unwrap();

        let restored_b = crate::store::StoreHandle::open(&paths_b).unwrap();
        let mut b_skills = restored_b.store().skills.clone();
        crate::skills::scan_and_import_existing(&paths_b, &mut b_skills).unwrap();

        assert!(!paths_b.central_skills_dir().join("lark-doc").exists());
        assert!(!crate::skills::tool_skills_dir(&paths_b, crate::tools::ToolId::Agents)
            .unwrap()
            .join("lark-doc")
            .exists());
        assert!(!b_skills.skills.iter().any(|s| s.name == "lark-doc"));

        assert!(paths_b.central_skills_dir().join("lark-suite").is_dir());
        assert!(b_skills.skills.iter().any(|s| s.name == "lark-suite"));

        assert!(paths_b.central_skills_dir().join("extra-pc-skill").is_dir());
        assert!(crate::skills::tool_skills_dir(&paths_b, crate::tools::ToolId::Agents)
            .unwrap()
            .join("extra-pc-skill")
            .is_dir());
        assert!(b_skills.skills.iter().any(|s| s.name == "extra-pc-skill"));
    }

    #[test]
    fn test_restore_syncs_universal_agent_on_and_off_toggles() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings::default();

        // Machine A: `skill-on` has Universal Agent (`agents`) enabled; `skill-off` has it explicitly disabled (`pending`).
        let paths_a = Paths::new(dir.path().join("a_home"), dir.path().join("a_app"));
        for name in ["skill-on", "skill-off"] {
            let central = paths_a.central_skills_dir().join(name);
            fs::create_dir_all(&central).unwrap();
            fs::write(central.join("SKILL.md"), format!("# {name}")).unwrap();
        }
        let mut store_a_handle = crate::store::StoreHandle::open(&paths_a).unwrap();
        store_a_handle
            .update(|db| {
                let mut skill_on = crate::skills::Skill::new("skill-on", "skill-on");
                skill_on.enabled_tools = vec!["agents".into()];

                let mut skill_off = crate::skills::Skill::new("skill-off", "skill-off");
                skill_off.enabled_tools = vec![];
                skill_off.sync_details = Some(serde_json::json!({
                    "agents": {
                        "tool": "agents",
                        "targetPath": "C:\\Users\\demo\\.agents\\skills\\skill-off",
                        "mode": "copy",
                        "status": "pending"
                    }
                }));

                db.skills.skills.push(skill_on);
                db.skills.skills.push(skill_off);
            })
            .unwrap();

        let archive = dir.path().join("sync-toggles.zip");
        create_backup(&paths_a, &settings, &archive).unwrap();

        // Machine B: has no `skill-on` in `.agents/skills`, and still has a stale copy of `skill-off` in `.agents/skills`.
        let paths_b = Paths::new(dir.path().join("b_home"), dir.path().join("b_app"));
        let b_agents_dir =
            crate::skills::tool_skills_dir(&paths_b, crate::tools::ToolId::Agents).unwrap();
        fs::create_dir_all(b_agents_dir.join("skill-off")).unwrap();
        fs::write(b_agents_dir.join("skill-off").join("SKILL.md"), "# stale").unwrap();

        restore_backup(&paths_b, &archive, false).unwrap();

        let restored_b = crate::store::StoreHandle::open(&paths_b).unwrap();
        let mut b_skills = restored_b.store().skills.clone();

        // Execute the exact `reload_after_restore` sequence: sync_all -> scan_and_import_existing -> conditional sync_all
        let _ = crate::skills::sync_all(&mut b_skills, &paths_b);
        let imported =
            crate::skills::scan_and_import_existing(&paths_b, &mut b_skills).unwrap_or_default();
        if !imported.is_empty() {
            let _ = crate::skills::sync_all(&mut b_skills, &paths_b);
        }

        // `skill-on` must exist in `.agents/skills` and keep `agents` enabled
        assert!(b_agents_dir.join("skill-on").join("SKILL.md").is_file());
        let skill_on = b_skills
            .skills
            .iter()
            .find(|s| s.name == "skill-on")
            .expect("skill-on present");
        assert!(skill_on.is_enabled_in(crate::tools::ToolId::Agents));

        // `skill-off` must be removed from `.agents/skills` and remain disabled
        assert!(!b_agents_dir.join("skill-off").exists());
        let skill_off = b_skills
            .skills
            .iter()
            .find(|s| s.name == "skill-off")
            .expect("skill-off present");
        assert!(!skill_off.is_enabled_in(crate::tools::ToolId::Agents));
    }

    #[test]
    fn test_restore_backup_replaces_broken_file_with_skill_directory_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let settings = AppSettings::default();

        let paths_a = Paths::new(dir.path().join("a_home"), dir.path().join("a_app"));
        let a_apple = paths_a.central_skills_dir().join("apple-design");
        fs::create_dir_all(a_apple.join("references/hig")).unwrap();
        fs::write(a_apple.join("SKILL.md"), "---\nname: apple-design\n---\n# Body").unwrap();
        fs::write(a_apple.join("references/hig/buttons.md"), "# Buttons").unwrap();
        let mut store_a = crate::store::StoreHandle::open(&paths_a).unwrap();
        store_a
            .update(|db| {
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("apple-design", "apple-design"));
            })
            .unwrap();

        let archive = dir.path().join("sync-apple.zip");
        create_backup(&paths_a, &settings, &archive).unwrap();

        // Machine B has a broken 16-byte `references` regular file blocking `references/hig/buttons.md`,
        // plus an unrelated `extra-skill` that must remain untouched.
        let paths_b = Paths::new(dir.path().join("b_home"), dir.path().join("b_app"));
        let b_apple = paths_b.central_skills_dir().join("apple-design");
        fs::create_dir_all(&b_apple).unwrap();
        fs::write(b_apple.join("SKILL.md"), "../../SKILL.md").unwrap();
        fs::write(b_apple.join("references"), "../../references").unwrap();
        let b_extra = paths_b.central_skills_dir().join("extra-skill");
        fs::create_dir_all(&b_extra).unwrap();
        fs::write(b_extra.join("SKILL.md"), "---\nname: extra-skill\n---\n# Extra").unwrap();

        restore_backup(&paths_b, &archive, false).unwrap();

        assert_eq!(
            fs::read_to_string(b_apple.join("references/hig/buttons.md")).unwrap(),
            "# Buttons"
        );
        assert_eq!(
            fs::read_to_string(b_apple.join("SKILL.md")).unwrap(),
            "---\nname: apple-design\n---\n# Body"
        );
        assert!(b_extra.join("SKILL.md").is_file());
    }

    #[test]
    fn test_backup_excludes_local_only_skills_from_archive_and_store() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("app"));
        for (name, body) in [
            ("public-skill", "# public skill"),
            ("sshyard", "# secret bearer token"),
        ] {
            let skill_dir = paths.central_skills_dir().join(name);
            fs::create_dir_all(&skill_dir).unwrap();
            fs::write(skill_dir.join("SKILL.md"), body).unwrap();
        }

        let mut store_handle = crate::store::StoreHandle::open(&paths).unwrap();
        store_handle
            .update(|db| {
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("public-skill", "public-skill"));
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("sshyard", "sshyard"));
            })
            .unwrap();

        let mut settings = AppSettings::default();
        settings.set_skill_excluded_from_backup("SSHYard", true);
        settings.save(&paths.settings_file()).unwrap();

        let archive = dir.path().join("backup-local-only.zip");
        create_backup(&paths, &settings, &archive).unwrap();

        let file = File::open(&archive).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut has_public = false;
        let mut has_sshyard_file = false;
        for i in 0..zip.len() {
            let entry = zip.by_index(i).unwrap();
            let name = entry.name().to_string();
            if name == "appdata/skills/public-skill/SKILL.md" {
                has_public = true;
            }
            if name.starts_with("appdata/skills/sshyard/") {
                has_sshyard_file = true;
            }
        }
        assert!(has_public);
        assert!(!has_sshyard_file);

        let mut store_entry = zip.by_name("appdata/store.json").unwrap();
        let mut store_json = String::new();
        std::io::Read::read_to_string(&mut store_entry, &mut store_json).unwrap();
        let archived_store: crate::store::Store = serde_json::from_str(&store_json).unwrap();
        assert!(archived_store
            .skills
            .skills
            .iter()
            .any(|s| s.name == "public-skill"));
        assert!(!archived_store
            .skills
            .skills
            .iter()
            .any(|s| s.name == "sshyard"));

        // On-disk store.json must stay completely untouched
        let local_raw = fs::read_to_string(paths.store_file()).unwrap();
        let local_store: crate::store::Store = serde_json::from_str(&local_raw).unwrap();
        assert!(local_store.skills.skills.iter().any(|s| s.name == "sshyard"));
        assert!(local_store.skills.deleted_skills.is_empty());
    }

    #[test]
    fn test_restore_preserves_local_only_skills_against_cloud_overwrite_and_tombstone() {
        let dir = tempfile::tempdir().unwrap();
        let cloud_settings = AppSettings::default();
        let now = crate::skills::now_ms();

        // Cloud Snapshot 1: contains both `public-skill` and an older `sshyard`
        let paths_a1 = Paths::new(dir.path().join("a1_home"), dir.path().join("a1_app"));
        for (name, body) in [
            ("public-skill", "# public skill v1"),
            ("sshyard", "# cloud sshyard"),
        ] {
            let d = paths_a1.central_skills_dir().join(name);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("SKILL.md"), body).unwrap();
        }
        let mut store_a1 = crate::store::StoreHandle::open(&paths_a1).unwrap();
        store_a1
            .update(|db| {
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("public-skill", "public-skill"));
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("sshyard", "sshyard"));
            })
            .unwrap();
        let archive_overwrite = dir.path().join("cloud-with-sshyard.zip");
        create_backup(&paths_a1, &cloud_settings, &archive_overwrite).unwrap();

        // Cloud Snapshot 2: contains `public-skill` AND a deletion tombstone for `sshyard`
        let paths_a2 = Paths::new(dir.path().join("a2_home"), dir.path().join("a2_app"));
        let d2 = paths_a2.central_skills_dir().join("public-skill");
        fs::create_dir_all(&d2).unwrap();
        fs::write(d2.join("SKILL.md"), "# public skill v2").unwrap();
        let mut store_a2 = crate::store::StoreHandle::open(&paths_a2).unwrap();
        store_a2
            .update(|db| {
                db.skills
                    .skills
                    .push(crate::skills::Skill::new("public-skill", "public-skill"));
                crate::skills::record_deleted_tombstone(
                    &mut db.skills,
                    "sshyard",
                    now + 60_000,
                );
            })
            .unwrap();
        let archive_tombstone = dir.path().join("cloud-with-tombstone.zip");
        create_backup(&paths_a2, &cloud_settings, &archive_tombstone).unwrap();

        // Machine B: has local `sshyard` marked Local Only in its `sync.json`
        let paths_b = Paths::new(dir.path().join("b_home"), dir.path().join("b_app"));
        let b_sshyard = paths_b.central_skills_dir().join("sshyard");
        fs::create_dir_all(&b_sshyard).unwrap();
        fs::write(b_sshyard.join("SKILL.md"), "# local sshyard with local token").unwrap();
        let mut store_b = crate::store::StoreHandle::open(&paths_b).unwrap();
        store_b
            .update(|db| {
                let mut s = crate::skills::Skill::new("sshyard", "sshyard");
                s.created_at = now - 10_000;
                db.skills.skills.push(s);
            })
            .unwrap();
        let mut b_settings = AppSettings::default();
        b_settings.set_skill_excluded_from_backup("sshyard", true);
        b_settings.save(&paths_b.settings_file()).unwrap();

        // Restore Archive 1 (cloud tries to overwrite sshyard)
        restore_backup(&paths_b, &archive_overwrite, false).unwrap();
        assert_eq!(
            fs::read_to_string(paths_b.central_skills_dir().join("public-skill/SKILL.md")).unwrap(),
            "# public skill v1"
        );
        assert_eq!(
            fs::read_to_string(b_sshyard.join("SKILL.md")).unwrap(),
            "# local sshyard with local token"
        );

        // Restore Archive 2 (cloud tries to delete sshyard via tombstone)
        restore_backup(&paths_b, &archive_tombstone, false).unwrap();
        assert_eq!(
            fs::read_to_string(paths_b.central_skills_dir().join("public-skill/SKILL.md")).unwrap(),
            "# public skill v2"
        );
        assert_eq!(
            fs::read_to_string(b_sshyard.join("SKILL.md")).unwrap(),
            "# local sshyard with local token"
        );
        let reloaded_b = crate::store::StoreHandle::open(&paths_b).unwrap();
        assert!(reloaded_b
            .store()
            .skills
            .skills
            .iter()
            .any(|s| s.name == "sshyard"));
        let reloaded_settings = AppSettings::load(&paths_b.settings_file());
        assert!(reloaded_settings.is_skill_excluded_from_backup("sshyard"));
    }
}

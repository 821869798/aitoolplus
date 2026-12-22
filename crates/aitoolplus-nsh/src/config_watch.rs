//! Zero-dependency runtime configuration change watcher.
//!
//! Periodically stats the 14 known CLI runtime config filenames inside each
//! existing tool root (plus `home` for `.claude.json`) every 2.5s without extra
//! OS threads or crates, suppresses self-writes within 2.5s, and refreshes
//! runtime provider discovery when external CLI edits occur.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aitoolplus_core::ToolId;
use nsh_core::prelude::*;

use crate::store::AppStore;

pub(crate) const RUNTIME_CONFIG_FILENAMES: &[&str] = &[
    "settings.json",
    "auth.json",
    "config.toml",
    ".env",
    "opencode.json",
    "opencode.jsonc",
    "openclaw.json",
    "models.yml",
    "config.yml",
    "claude_desktop_config.json",
    "config.yaml",
    "settings.yaml",
    "models.json",
    ".claude.json",
];

type FileStamp = (Option<SystemTime>, u64);
type Snapshot = BTreeMap<PathBuf, FileStamp>;

/// Start polling runtime config files on a lightweight root-owned async task.
pub fn start(app: AppStore) {
    app.spawn_app(async move {
        let paths = app.paths();
        let initial_paths = Arc::clone(&paths);
        let Ok(mut prev) = blocking(move || snapshot_runtime_configs(&initial_paths)).await else {
            return;
        };

        loop {
            timer(Duration::from_millis(2500)).await;
            let poll_paths = app.paths();
            let Ok(next) = blocking(move || snapshot_runtime_configs(&poll_paths)).await else {
                continue;
            };
            let changed = diff_snapshots(&prev, &next);
            // Always advance baseline so suppressed self-writes never fire on the next tick.
            prev = next;
            if changed.is_empty() || app.is_recent_runtime_write(2500) {
                continue;
            }
            refresh_runtime(app);
            let n = changed.len();
            app.show_toast(
                app.raw(
                    &format!("检测到 {n} 个配置文件变化，已刷新"),
                    &format!("{n} config change(s) detected; refreshed"),
                ),
                false,
            );
        }
    });
}

fn snapshot_runtime_configs(paths: &aitoolplus_core::Paths) -> Snapshot {
    let mut dirs: BTreeSet<PathBuf> = ToolId::ALL
        .into_iter()
        .map(|tool| paths.tool_root(tool))
        .filter(|root| root.is_dir())
        .collect();
    if paths.home.is_dir() {
        dirs.insert(paths.home.clone());
    }

    let mut snap = Snapshot::new();
    for dir in dirs {
        for name in RUNTIME_CONFIG_FILENAMES {
            let file = dir.join(name);
            if let Ok(meta) = std::fs::metadata(&file)
                && meta.is_file()
            {
                snap.insert(file, (meta.modified().ok(), meta.len()));
            }
        }
    }
    snap
}

pub(crate) fn diff_snapshots(prev: &Snapshot, next: &Snapshot) -> Vec<PathBuf> {
    let mut changed = BTreeSet::new();
    for (path, stamp) in prev {
        if next.get(path) != Some(stamp) {
            changed.insert(path.clone());
        }
    }
    for path in next.keys() {
        if !prev.contains_key(path) {
            changed.insert(path.clone());
        }
    }
    changed.into_iter().collect()
}

/// Session logs and other churn under a tool root must not wake the UI.
/// `refresh_runtime` only rereads these config filenames.
#[cfg(test)]
pub(crate) fn is_runtime_config(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| RUNTIME_CONFIG_FILENAMES.contains(&name))
}

fn refresh_runtime(app: AppStore) {
    let paths = app.paths();
    let claude_taken_over = aitoolplus_core::gateway::get_cli_takeover_status(
        &paths,
        aitoolplus_core::gateway::GatewayCliKey::Claude,
    )
    .enabled;
    let codex_taken_over = aitoolplus_core::gateway::get_cli_takeover_status(
        &paths,
        aitoolplus_core::gateway::GatewayCliKey::Codex,
    )
    .enabled;

    app.mutate_store(|store| {
        if store.tool(ToolId::ClaudeCode).providers.is_empty() && !claude_taken_over {
            let _ = aitoolplus_core::import_current::import_claude_current(
                &paths,
                &mut store.tool_mut(ToolId::ClaudeCode).providers,
            );
        }
        if store.tool(ToolId::Codex).providers.is_empty() && !codex_taken_over {
            let _ = aitoolplus_core::import_current::import_codex_current(
                &paths,
                &mut store.tool_mut(ToolId::Codex).providers,
            );
        }
        let _ = aitoolplus_core::pi_runtime::import_runtime(
            &paths,
            &mut store.tool_mut(ToolId::Pi).providers,
        );
    });
    app.runtime_rev.update(|r| *r = r.wrapping_add(1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn filters_only_known_runtime_config_files() {
        for name in RUNTIME_CONFIG_FILENAMES {
            assert!(
                is_runtime_config(Path::new(&format!("/tmp/tool/{name}"))),
                "expected {name} to match"
            );
        }
        for ignored in ["session.jsonl", "debug.log", "cache.db", "README.md", "tmp.txt"] {
            assert!(
                !is_runtime_config(Path::new(&format!("/tmp/tool/{ignored}"))),
                "expected {ignored} to be ignored"
            );
        }
    }

    #[test]
    fn diff_snapshots_detects_create_modify_and_remove() {
        let t0 = SystemTime::UNIX_EPOCH;
        let t1 = t0 + Duration::from_secs(5);
        let a = PathBuf::from("/tmp/a/settings.json");
        let b = PathBuf::from("/tmp/b/config.toml");
        let c = PathBuf::from("/tmp/c/models.json");

        let mut prev = Snapshot::new();
        prev.insert(a.clone(), (Some(t0), 10));
        prev.insert(b.clone(), (Some(t0), 20));

        let mut next = Snapshot::new();
        next.insert(a.clone(), (Some(t1), 12)); // modified
        next.insert(c.clone(), (Some(t1), 30)); // created
        // b removed

        assert_eq!(diff_snapshots(&prev, &next), vec![a, b, c]);
        assert!(diff_snapshots(&next, &next).is_empty());
    }
}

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

/// Handle allowing immediate catch-up scans when the main window reopens.
#[derive(Clone)]
pub struct ConfigWatchHandle {
    prev: Arc<std::sync::Mutex<Option<Snapshot>>>,
}

impl ConfigWatchHandle {
    pub fn check_now(&self, app: AppStore) {
        let prev = Arc::clone(&self.prev);
        app.spawn_app(async move {
            poll_once(app, &prev).await;
        });
    }
}

pub(crate) fn poll_interval_for(window_open: bool) -> Duration {
    if window_open {
        Duration::from_millis(2500)
    } else {
        Duration::from_secs(20)
    }
}

async fn poll_once(app: AppStore, prev: &Arc<std::sync::Mutex<Option<Snapshot>>>) {
    let poll_paths = app.paths();
    let Ok(next) = blocking(move || snapshot_runtime_configs(&poll_paths)).await else {
        return;
    };
    let changed = {
        let Ok(mut guard) = prev.lock() else {
            return;
        };
        let Some(old) = guard.as_ref() else {
            *guard = Some(next);
            return;
        };
        let diff = diff_snapshots(old, &next);
        // Always advance baseline so suppressed self-writes never fire on the next tick.
        *guard = Some(next);
        diff
    };
    if changed.is_empty() || app.is_recent_runtime_write(2500) {
        return;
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

/// Start polling runtime config files on a lightweight root-owned async task.
/// Polls every 2.5s while visible and throttles to 20s while hidden in the tray.
pub fn start(app: AppStore) -> ConfigWatchHandle {
    let prev = Arc::new(std::sync::Mutex::new(None));
    let handle = ConfigWatchHandle {
        prev: Arc::clone(&prev),
    };
    app.spawn_app(async move {
        let initial_paths = app.paths();
        if let Ok(initial) = blocking(move || snapshot_runtime_configs(&initial_paths)).await
            && let Ok(mut guard) = prev.lock()
            && guard.is_none()
        {
            *guard = Some(initial);
        }

        loop {
            timer(poll_interval_for(app.window_open().get_untracked())).await;
            poll_once(app, &prev).await;
        }
    });
    handle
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
        if store.tool(ToolId::Grok).providers.is_empty() {
            let _ = aitoolplus_core::import_current::import_grok_current(
                &paths,
                &mut store.tool_mut(ToolId::Grok).providers,
            );
        }
        if store.tool(ToolId::Kimi).providers.is_empty() {
            let _ = aitoolplus_core::import_current::import_kimi_current(
                &paths,
                &mut store.tool_mut(ToolId::Kimi).providers,
            );
        }
        let _ = aitoolplus_core::import_current::import_opencode_current(
            &paths,
            &mut store.tool_mut(ToolId::OpenCode).providers,
        );
        let _ = aitoolplus_core::adapters::openclaw::import_into(
            &paths,
            &mut store.tool_mut(ToolId::OpenClaw).providers,
        );
        let _ = aitoolplus_core::adapters::mcode::import_into(
            &paths,
            &mut store.tool_mut(ToolId::Mcode).providers,
        );
        let _ = aitoolplus_core::pi_runtime::import_runtime(
            &paths,
            &mut store.tool_mut(ToolId::Pi).providers,
        );
        let h_paths = aitoolplus_core::hermes::HermesRuntimePaths::from_paths(&paths);
        let _ = aitoolplus_core::hermes::import_runtime(
            &h_paths,
            &mut store.tool_mut(ToolId::Hermes).providers,
        );
        let d_paths = aitoolplus_core::dsh::DshRuntimePaths::from_paths(&paths);
        let _ = aitoolplus_core::dsh::import_runtime(
            &d_paths,
            &mut store.tool_mut(ToolId::Dsh).providers,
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

    #[test]
    fn background_poll_interval_throttles_when_hidden() {
        assert_eq!(poll_interval_for(true), Duration::from_millis(2500));
        assert_eq!(poll_interval_for(false), Duration::from_secs(20));
    }
}

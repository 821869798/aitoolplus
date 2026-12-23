use std::time::Instant;

use aitoolplus_core::settings::AppSettings;
use aitoolplus_core::store::{Store, load_or_default};
use aitoolplus_core::usage::{LogFilters, UsageDb};
use aitoolplus_core::{Paths, ToolId, antigravity, session};

fn timed<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let t0 = Instant::now();
    let res = f();
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("[perf] {label:<44} {ms:>8.2} ms");
    res
}

#[test]
#[ignore]
fn perf_benchmark_real_local_data() {
    let paths = Paths::system();
    let now = chrono::Local::now().timestamp();

    let _store: Result<Store, _> = timed("store::load_or_default(store.json)", || {
        load_or_default(&paths.app_data.join("store.json"))
    });
    let _settings = timed("AppSettings::load(settings.json)", || {
        AppSettings::load(&paths.app_data.join("settings.json"))
    });

    let db = timed("UsageDb::open (incl. ensure index)", || {
        UsageDb::open(&paths).expect("UsageDb::open")
    });

    let _ = timed("usage: get_all_dashboard_stats_scoped", || {
        db.get_all_dashboard_stats_scoped(None, None, None, None, None, 0, 20, false)
            .expect("all stats")
    });
    for (name, secs) in [("24h", 86_400), ("7d", 7 * 86_400), ("30d", 30 * 86_400)] {
        let _ = timed(&format!("usage: get_dashboard_stats_scoped ({name})"), || {
            db.get_dashboard_stats_scoped(
                Some(now - secs),
                Some(now),
                None,
                None,
                None,
                None,
                None,
                0,
                20,
            )
            .expect("range stats")
        });
    }

    let _ = timed("usage: get_request_logs (page 0, all)", || {
        db.get_request_logs(
            &LogFilters {
                app_type: None,
                allowed_apps: None,
                provider_name: None,
                model: None,
                status_code: None,
                start_date: None,
                end_date: None,
            },
            0,
            20,
        )
        .expect("logs p0")
    });
    let _ = timed("usage: get_request_logs (page 50, all)", || {
        db.get_request_logs(
            &LogFilters {
                app_type: None,
                allowed_apps: None,
                provider_name: None,
                model: None,
                status_code: None,
                start_date: None,
                end_date: None,
            },
            50,
            20,
        )
        .expect("logs p50")
    });
    let _ = timed("usage: get_request_logs (status=200)", || {
        db.get_request_logs(
            &LogFilters {
                app_type: None,
                allowed_apps: None,
                provider_name: None,
                model: None,
                status_code: Some(200),
                start_date: None,
                end_date: None,
            },
            0,
            20,
        )
        .expect("logs 200")
    });

    let pricing = timed("usage: get_model_pricing", || {
        db.get_model_pricing().expect("pricing")
    });
    let unpriced = timed("usage: get_unpriced_used_models (indexed)", || {
        db.get_unpriced_used_models().expect("unpriced")
    });
    println!(
        "[perf] pricing rows={}, unpriced_used={}",
        pricing.len(),
        unpriced.len()
    );

    let ag_sessions = timed("antigravity::scan_antigravity_sessions(200)", || {
        antigravity::scan_antigravity_sessions(&paths.home, 200)
    });
    println!("[perf] antigravity sessions returned={}", ag_sessions.len());

    for tool in [
        ToolId::ClaudeCode,
        ToolId::Codex,
        ToolId::OpenCode,
        ToolId::Pi,
    ] {
        let list = timed(&format!("session::scan_sessions({:?}, 300)", tool), || {
            session::scan_sessions(&paths, tool, 300)
        });
        println!("[perf]   {tool:?} sessions={}", list.len());
    }

    let tools = timed("local_env::check_all() (parallel)", || {
        aitoolplus_core::local_env::check_all()
    });
    println!("[perf]   local_env tools checked={}", tools.len());
}

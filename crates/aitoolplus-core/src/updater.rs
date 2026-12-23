//! GitHub Releases update checker and asset downloader.
//!
//! Updates are never installed silently: the UI checks, shows version/release
//! notes, and downloads the selected asset to a user-visible path. Replacing a
//! running Windows executable is deliberately left to the downloaded installer
//! or a future signed helper.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_RELEASES_API: &str =
    "https://github.com/821869798/aitoolplus/releases/latest/download/latest.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMirror {
    #[default]
    #[serde(
        alias = "mirror",
        alias = "gh_proxy",
        alias = "ghproxy",
        alias = "ghproxy_com",
        alias = "ghproxy_net",
        alias = "mirror_ghproxy",
        alias = "custom"
    )]
    GhProxy,
    #[serde(alias = "github", alias = "direct")]
    Official,
}

impl UpdateMirror {
    pub const ALL: &'static [UpdateMirror] = &[UpdateMirror::GhProxy, UpdateMirror::Official];

    pub fn id(&self) -> &'static str {
        match self {
            Self::GhProxy => "ghproxy",
            Self::Official => "official",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "official" | "github" | "direct" => Self::Official,
            _ => Self::GhProxy,
        }
    }

    pub fn display_name(&self, is_zh: bool) -> &'static str {
        match self {
            Self::GhProxy => {
                if is_zh {
                    "加速镜像优先"
                } else {
                    "Mirrors first"
                }
            }
            Self::Official => {
                if is_zh {
                    "GitHub 直连优先"
                } else {
                    "GitHub first"
                }
            }
        }
    }

    pub fn ordered_routes(&self, original_url: &str, custom_prefix: &str) -> Vec<(String, String)> {
        let trimmed = original_url.trim();
        let custom = custom_prefix.trim().trim_end_matches('/');
        let has_custom = custom.starts_with("https://");

        let mut canonical = trimmed;
        if has_custom {
            let with_slash = format!("{custom}/");
            if let Some(rest) = canonical.strip_prefix(&with_slash) {
                canonical = rest;
            }
        }
        for prefix in ["https://gh-proxy.com/", "https://gh-proxy.org/"] {
            if let Some(rest) = canonical.strip_prefix(prefix) {
                canonical = rest;
                break;
            }
        }
        if canonical.is_empty() {
            return Vec::new();
        }
        if !canonical.starts_with("https://github.com/") {
            return vec![(route_label_for_url(canonical), canonical.to_owned())];
        }

        let mut routes: Vec<(String, String)> = Vec::new();
        let mut push_unique = |label: String, url: String| {
            if !url.is_empty() && !routes.iter().any(|(_, existing)| existing == &url) {
                routes.push((label, url));
            }
        };

        let custom_route = has_custom.then(|| {
            let url = format!("{custom}/{canonical}");
            (route_label_for_url(&url), url)
        });
        let gh_com = (
            "gh-proxy.com".to_owned(),
            format!("https://gh-proxy.com/{canonical}"),
        );
        let gh_org = (
            "gh-proxy.org".to_owned(),
            format!("https://gh-proxy.org/{canonical}"),
        );
        let official = ("GitHub".to_owned(), canonical.to_owned());

        match self {
            Self::GhProxy => {
                if let Some((label, url)) = custom_route {
                    push_unique(label, url);
                }
                push_unique(gh_com.0, gh_com.1);
                push_unique(gh_org.0, gh_org.1);
                push_unique(official.0, official.1);
            }
            Self::Official => {
                push_unique(official.0, official.1);
                if let Some((label, url)) = custom_route {
                    push_unique(label, url);
                }
                push_unique(gh_com.0, gh_com.1);
                push_unique(gh_org.0, gh_org.1);
            }
        }

        routes
    }

    pub fn apply_url(&self, original_url: &str, _custom_prefix: &str) -> String {
        let trimmed = original_url.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        match self {
            Self::Official => trimmed.to_string(),
            Self::GhProxy => {
                if trimmed.starts_with("https://gh-proxy.com/") {
                    trimmed.to_string()
                } else {
                    format!("https://gh-proxy.com/{trimmed}")
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: u64,
    pub percentage: f32,
    pub speed_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub assets: Vec<UpdateAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Deserialize)]
struct TauriPlatformInfo {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    pub signature: Option<String>,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Deserialize)]
struct TauriLatestRelease {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    pub_date: Option<String>,
    #[serde(default)]
    platforms: std::collections::HashMap<String, TauriPlatformInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ReleasePayload {
    Github(GithubRelease),
    Tauri(TauriLatestRelease),
}

pub fn fallback_static_url(api: &str) -> Option<String> {
    if api.ends_with("/releases/latest/download/latest.json") {
        Some(api.to_string())
    } else if api.contains("api.github.com/repos/") && api.ends_with("/releases/latest") {
        Some(
            api.replace("https://api.github.com/repos/", "https://github.com/")
                .replace("/releases/latest", "/releases/latest/download/latest.json"),
        )
    } else if api.ends_with("/api/releases/latest") {
        Some(api.replace("/api/releases/latest", "/releases/latest/download/latest.json"))
    } else {
        None
    }
}

fn is_loopback_url(url: &str) -> bool {
    let trimmed = url.trim();
    let after_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or("");
    let authority = after_scheme.split('/').next().unwrap_or("");
    let lower = authority.to_ascii_lowercase();
    lower == "127.0.0.1"
        || lower.starts_with("127.0.0.1:")
        || lower == "localhost"
        || lower.starts_with("localhost:")
        || lower == "[::1]"
        || lower.starts_with("[::1]:")
}

fn build_updater_agent(
    url: &str,
    connect_timeout_secs: u64,
    read_timeout_secs: u64,
) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(connect_timeout_secs))
        .timeout_read(std::time::Duration::from_secs(read_timeout_secs))
        .try_proxy_from_env(!is_loopback_url(url))
        .build()
}

/// Fetch raw bytes from `url`, returning `Ok(None)` on HTTP 404.
/// Reads at most `max_bytes` bytes to guard against unexpected payloads.
pub fn fetch_url_bytes(url: &str, max_bytes: usize) -> Result<Option<Vec<u8>>, String> {
    let resp = match build_updater_agent(url, 8, 15)
        .get(url)
        .set("User-Agent", "AIToolPlus-Updater")
        .call()
    {
        Ok(resp) => resp,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(format!("request failed: {e}")),
    };
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1) as u64;
    resp.into_reader()
        .take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read failed: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!("response exceeded {max_bytes} bytes"));
    }
    Ok(Some(buf))
}

fn build_check_candidates(api: &str, mirror: UpdateMirror, custom_prefix: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut push_unique = |url: String| {
        if !url.is_empty() && !candidates.contains(&url) {
            candidates.push(url);
        }
    };

    if let Some(static_url) = fallback_static_url(api) {
        match mirror {
            UpdateMirror::GhProxy => {
                let mirrored = mirror.apply_url(&static_url, custom_prefix);
                if mirrored.starts_with("https://") || mirrored.starts_with("http://") {
                    push_unique(mirrored);
                }
                if static_url.starts_with("https://github.com/") {
                    push_unique(format!("https://gh-proxy.org/{static_url}"));
                }
                push_unique(static_url);
            }
            UpdateMirror::Official => {
                push_unique(static_url.clone());
                if static_url.starts_with("https://github.com/") {
                    push_unique(format!("https://gh-proxy.com/{static_url}"));
                    push_unique(format!("https://gh-proxy.org/{static_url}"));
                }
            }
        }
    } else {
        push_unique(api.to_string());
    }

    candidates
}

/// Whether enough time has elapsed since `last_check_rfc3339` for a periodic auto-update check.
pub fn is_auto_update_check_due_duration(
    last_check_rfc3339: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
    interval: chrono::Duration,
) -> bool {
    let Some(raw) = last_check_rfc3339.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(raw) else {
        return true;
    };
    now.signed_duration_since(parsed.with_timezone(&chrono::Utc)) >= interval
}

/// Whether enough hours have elapsed since `last_check_rfc3339` for a periodic auto-update check.
pub fn is_auto_update_check_due(
    last_check_rfc3339: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
    interval_hours: i64,
) -> bool {
    is_auto_update_check_due_duration(
        last_check_rfc3339,
        now,
        chrono::Duration::hours(interval_hours),
    )
}

/// Timing schedule for startup retry and periodic background update checks.
#[derive(Debug, Clone)]
pub struct AutoUpdateSchedule {
    pub initial_delay: std::time::Duration,
    pub retry_delays: Vec<std::time::Duration>,
    pub poll_interval: std::time::Duration,
    pub check_interval: chrono::Duration,
}

impl AutoUpdateSchedule {
    pub fn production() -> Self {
        Self {
            initial_delay: std::time::Duration::from_secs(5),
            retry_delays: vec![
                std::time::Duration::from_secs(60),
                std::time::Duration::from_secs(300),
            ],
            poll_interval: std::time::Duration::from_secs(30 * 60),
            check_interval: chrono::Duration::hours(4),
        }
    }
}

/// Outcome of a single background update-check attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoUpdateStep {
    Handled,
    RetryableFailure,
    Stop,
}

/// Runtime host callbacks for [`drive_auto_update_loop`].
pub trait AutoUpdateHost {
    fn sleep(&mut self, duration: std::time::Duration) -> impl std::future::Future<Output = ()>;
    fn run_check(&mut self) -> impl std::future::Future<Output = AutoUpdateStep>;
    /// Returns `Some(true)` if due, `Some(false)` to skip this tick, or `None` to stop the loop.
    fn should_poll(
        &mut self,
        check_interval: chrono::Duration,
    ) -> impl std::future::Future<Output = Option<bool>>;
}

/// Drive startup retry backoff and periodic update checks until the host stops.
pub async fn drive_auto_update_loop<H: AutoUpdateHost>(
    schedule: AutoUpdateSchedule,
    host: &mut H,
) {
    host.sleep(schedule.initial_delay).await;

    let mut step = host.run_check().await;
    if step == AutoUpdateStep::RetryableFailure {
        for delay in schedule.retry_delays {
            host.sleep(delay).await;
            step = host.run_check().await;
            if step != AutoUpdateStep::RetryableFailure {
                break;
            }
        }
    }
    if step == AutoUpdateStep::Stop {
        return;
    }

    loop {
        host.sleep(schedule.poll_interval).await;
        match host.should_poll(schedule.check_interval).await {
            None => break,
            Some(true) => {
                if host.run_check().await == AutoUpdateStep::Stop {
                    break;
                }
            }
            Some(false) => {}
        }
    }
}

enum SingleCheckError {
    RateLimited403,
    Other(String),
}

pub fn check_latest(current_version: &str) -> Result<UpdateInfo, String> {
    check_latest_with_mirror(current_version, UpdateMirror::Official, "")
}

pub fn route_label_for_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.starts_with("https://gh-proxy.com/") {
        return "gh-proxy.com".to_owned();
    }
    if trimmed.starts_with("https://gh-proxy.org/") {
        return "gh-proxy.org".to_owned();
    }
    if trimmed.starts_with("https://github.com/") || trimmed.starts_with("https://api.github.com/") {
        return "GitHub".to_owned();
    }
    if let Some((_, rest)) = trimmed.split_once("://") {
        let host = rest.split('/').next().unwrap_or(rest).trim();
        if !host.is_empty() {
            return host.to_owned();
        }
    }
    "Direct".to_owned()
}

pub fn check_latest_with_mirror(
    current_version: &str,
    mirror: UpdateMirror,
    custom_prefix: &str,
) -> Result<UpdateInfo, String> {
    check_latest_with_mirror_and_source(current_version, mirror, custom_prefix)
        .map(|(info, _)| info)
}

pub fn check_latest_with_mirror_and_source(
    current_version: &str,
    mirror: UpdateMirror,
    custom_prefix: &str,
) -> Result<(UpdateInfo, String), String> {
    let version = std::env::var("AITOOLPLUS_CURRENT_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| current_version.to_string());
    let api = std::env::var("AITOOLPLUS_UPDATE_API")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_RELEASES_API.into());

    let mut last_err = None;
    for candidate in build_check_candidates(&api, mirror, custom_prefix) {
        match check_latest_at_single(&candidate, &version) {
            Ok(info) => return Ok((info, route_label_for_url(&candidate))),
            Err(SingleCheckError::RateLimited403) => {
                last_err = Some(
                    "GitHub API rate limit exceeded (HTTP 403), please try again later".to_string(),
                );
            }
            Err(SingleCheckError::Other(err)) => {
                last_err = Some(err);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| "update check failed".to_string()))
}

pub fn check_latest_at(api: &str, current_version: &str) -> Result<UpdateInfo, String> {
    match check_latest_at_single(api, current_version) {
        Ok(info) => Ok(info),
        Err(SingleCheckError::RateLimited403) => {
            if let Some(static_url) = fallback_static_url(api) {
                if let Ok(info) = check_latest_at_single(&static_url, current_version) {
                    return Ok(info);
                }
                if static_url.starts_with("https://github.com/") {
                    for prefix in ["https://gh-proxy.com/", "https://gh-proxy.org/"] {
                        let mirror_url = format!("{prefix}{static_url}");
                        if let Ok(info) = check_latest_at_single(&mirror_url, current_version) {
                            return Ok(info);
                        }
                    }
                }
            }
            Err("GitHub API rate limit exceeded (HTTP 403), please try again later".to_string())
        }
        Err(SingleCheckError::Other(err)) => Err(err),
    }
}

fn check_latest_at_single(api: &str, current_version: &str) -> Result<UpdateInfo, SingleCheckError> {
    let mut req = build_updater_agent(api, 8, 10)
        .get(api)
        .set("Accept", "application/vnd.github+json, application/json")
        .set("User-Agent", "AIToolPlus-Updater");

    if let Ok(token) = std::env::var("GITHUB_TOKEN").or_else(|_| std::env::var("GH_TOKEN")) {
        if !token.trim().is_empty() && api.contains("api.github.com") {
            req = req.set("Authorization", &format!("Bearer {}", token.trim()));
        }
    }

    let res = req.call();

    let response = match res {
        Ok(resp) => resp,
        Err(ureq::Error::Status(404, _)) => {
            let current = normalize_version(current_version);
            return Ok(UpdateInfo {
                current_version: current.clone(),
                latest_version: current,
                update_available: false,
                release_url: "https://github.com/821869798/aitoolplus/releases".to_string(),
                release_notes: String::new(),
                published_at: None,
                assets: Vec::new(),
            });
        }
        Err(ureq::Error::Status(403, _)) => {
            return Err(SingleCheckError::RateLimited403);
        }
        Err(error) => return Err(SingleCheckError::Other(format!("update check failed: {error}"))),
    };

    let payload: ReleasePayload = response
        .into_json()
        .map_err(|error| SingleCheckError::Other(format!("update response parse failed: {error}")))?;

    let current = normalize_version(current_version);

    match payload {
        ReleasePayload::Github(release) => {
            if release.draft || release.prerelease {
                return Err(SingleCheckError::Other("latest release is draft/prerelease".into()));
            }
            let latest = normalize_version(&release.tag_name);
            let assets = release
                .assets
                .into_iter()
                .filter(|asset| {
                    asset.browser_download_url.starts_with("https://")
                        || asset.browser_download_url.starts_with("http://")
                })
                .map(|asset| UpdateAsset {
                    name: asset.name,
                    download_url: asset.browser_download_url,
                    size: asset.size,
                })
                .collect();
            Ok(UpdateInfo {
                current_version: current.clone(),
                latest_version: latest.clone(),
                update_available: compare_versions(&latest, &current).is_gt(),
                release_url: release.html_url,
                release_notes: release.body.chars().take(20_000).collect(),
                published_at: release.published_at,
                assets,
            })
        }
        ReleasePayload::Tauri(tauri_rel) => {
            let latest = normalize_version(&tauri_rel.version);
            let mut assets = Vec::new();
            for (platform_key, info) in tauri_rel.platforms {
                if let Some(download_url) = info.url {
                    if platform_key.contains("windows") {
                        let setup_url = download_url.clone();
                        let setup_name = download_url
                            .rsplit('/')
                            .next()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("aitoolplus-windows-x64-setup.exe")
                            .to_string();
                        let zip_url = if let Some(prefix) = setup_url.strip_suffix(&setup_name) {
                            format!("{prefix}aitoolplus-windows-x86_64.zip")
                        } else {
                            setup_url.replace("aitoolplus-setup.exe", "aitoolplus-windows-x86_64.zip")
                        };
                        let setup_sha_url = format!("{setup_url}.sha256");
                        let zip_sha_url = format!("{zip_url}.sha256");

                        assets.push(UpdateAsset {
                            name: "aitoolplus-windows-x86_64.zip".to_string(),
                            download_url: zip_url,
                            size: 0,
                        });
                        assets.push(UpdateAsset {
                            name: "aitoolplus-windows-x86_64.zip.sha256".to_string(),
                            download_url: zip_sha_url,
                            size: 0,
                        });
                        assets.push(UpdateAsset {
                            name: setup_name.clone(),
                            download_url: setup_url,
                            size: info.size,
                        });
                        assets.push(UpdateAsset {
                            name: format!("{setup_name}.sha256"),
                            download_url: setup_sha_url,
                            size: 0,
                        });
                    } else if platform_key.contains("darwin") || platform_key.contains("macos") {
                        let name = download_url
                            .rsplit('/')
                            .next()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("aitoolplus-macos-arm64.dmg")
                            .to_string();
                        let sha_url = format!("{download_url}.sha256");
                        assets.push(UpdateAsset {
                            name: name.clone(),
                            download_url,
                            size: info.size,
                        });
                        assets.push(UpdateAsset {
                            name: format!("{name}.sha256"),
                            download_url: sha_url,
                            size: 0,
                        });
                    } else {
                        let name = download_url
                            .rsplit('/')
                            .next()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("aitoolplus-linux-x86_64.tar.gz")
                            .to_string();
                        let sha_url = format!("{download_url}.sha256");
                        assets.push(UpdateAsset {
                            name: name.clone(),
                            download_url,
                            size: info.size,
                        });
                        assets.push(UpdateAsset {
                            name: format!("{name}.sha256"),
                            download_url: sha_url,
                            size: 0,
                        });
                    }
                }
            }
            Ok(UpdateInfo {
                current_version: current.clone(),
                latest_version: latest.clone(),
                update_available: compare_versions(&latest, &current).is_gt(),
                release_url: format!("https://github.com/821869798/aitoolplus/releases/tag/v{latest}"),
                release_notes: tauri_rel.notes.unwrap_or_default().chars().take(20_000).collect(),
                published_at: tauri_rel.pub_date,
                assets,
            })
        }
    }
}

#[cfg(any(target_os = "windows", test))]
fn is_installer_path(exe_path: &Path) -> bool {
    if let Some(parent) = exe_path.parent() {
        if parent.join("uninstall.exe").exists()
            || parent.join("unins000.exe").exists()
            || parent.join("unins001.exe").exists()
        {
            return true;
        }
    }
    let normalized = exe_path
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    let parent_str = normalized.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    parent_str.contains("programs/aitoolplus")
        || parent_str.contains("program files/aitoolplus")
        || parent_str.contains("programs/ai toolplus")
        || parent_str.contains("program files/ai toolplus")
}

/// Detected Linux installation / package format for in-app updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxPackageKind {
    TarGz,
    Deb,
    Rpm,
}

/// Check if the currently running executable was installed via installer (Inno Setup or legacy NSIS)
/// or is running as a standalone / portable executable.
pub fn is_installer_installed() -> bool {
    if let Ok(val) = std::env::var("AITOOLPLUS_FORCE_INSTALLER") {
        return val == "1" || val.eq_ignore_ascii_case("true");
    }
    if let Ok(val) = std::env::var("AITOOLPLUS_FORCE_PORTABLE") {
        if val == "1" || val.eq_ignore_ascii_case("true") {
            return false;
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe_path) = std::env::current_exe() {
            return is_installer_path(&exe_path);
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Whether the current platform / install mode supports in-app download and restart-to-update.
pub fn supports_in_app_update() -> bool {
    if let Ok(val) = std::env::var("AITOOLPLUS_FORCE_PORTABLE") {
        if val == "1" || val.eq_ignore_ascii_case("true") {
            return false;
        }
    }
    if let Ok(val) = std::env::var("AITOOLPLUS_FORCE_INSTALLER") {
        if val == "1" || val.eq_ignore_ascii_case("true") {
            return true;
        }
    }
    #[cfg(target_os = "windows")]
    {
        is_installer_installed()
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        true
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

/// Locate the enclosing `.app` bundle when `exe_path` runs from `<Name>.app/Contents/MacOS/...`.
/// Returns `None` if running from a read-only mounted `/Volumes/` DMG or outside an `.app` bundle.
pub fn find_macos_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let normalized = exe_path.to_string_lossy().replace('\\', "/");
    if normalized.to_ascii_lowercase().starts_with("/volumes/") {
        return None;
    }
    for ancestor in exe_path.ancestors().skip(1) {
        if ancestor.extension().and_then(|e| e.to_str()) == Some("app")
            && let Ok(rel) = exe_path.strip_prefix(ancestor)
        {
            let mut comps = rel.components();
            let first = comps.next().and_then(|c| c.as_os_str().to_str());
            let second = comps.next().and_then(|c| c.as_os_str().to_str());
            if first == Some("Contents") && second == Some("MacOS") {
                return Some(ancestor.to_path_buf());
            }
        }
    }
    None
}

/// Parse an explicit `AITOOLPLUS_LINUX_PKG` override value.
pub fn parse_linux_package_kind_override(val: &str) -> Option<LinuxPackageKind> {
    match val.trim().to_ascii_lowercase().as_str() {
        "deb" => Some(LinuxPackageKind::Deb),
        "rpm" => Some(LinuxPackageKind::Rpm),
        "tar" | "targz" | "tar.gz" | "portable" => Some(LinuxPackageKind::TarGz),
        _ => None,
    }
}

/// Detect whether the executable at `exe_path` is managed by `.deb`, `.rpm`, or a user tarball.
pub fn detect_linux_package_kind_for_path(exe_path: &Path) -> LinuxPackageKind {
    if let Ok(val) = std::env::var("AITOOLPLUS_LINUX_PKG")
        && let Some(kind) = parse_linux_package_kind_override(&val)
    {
        return kind;
    }
    #[cfg(target_os = "linux")]
    {
        let normalized = exe_path.to_string_lossy().replace('\\', "/");
        if normalized.starts_with("/usr/") || normalized.starts_with("/opt/") {
            if let Ok(out) = std::process::Command::new("dpkg-query")
                .arg("-S")
                .arg(exe_path)
                .output()
                && out.status.success()
            {
                return LinuxPackageKind::Deb;
            }
            if let Ok(out) = std::process::Command::new("rpm")
                .arg("-qf")
                .arg(exe_path)
                .output()
                && out.status.success()
            {
                return LinuxPackageKind::Rpm;
            }
        }
    }
    let _ = exe_path;
    LinuxPackageKind::TarGz
}

/// Detect the Linux package kind for the currently running executable.
pub fn detect_linux_package_kind() -> LinuxPackageKind {
    if let Ok(exe_path) = std::env::current_exe() {
        detect_linux_package_kind_for_path(&exe_path)
    } else {
        detect_linux_package_kind_for_path(Path::new(""))
    }
}

fn is_non_package_asset(name: &str) -> bool {
    name.ends_with(".sha256")
        || name.ends_with(".sig")
        || name.ends_with(".json")
        || name.ends_with(".blockmap")
}

fn is_linux_tar_name(name: &str) -> bool {
    name.ends_with(".tar.gz") && !name.ends_with(".app.tar.gz")
}

fn is_linux_pkg_name(name: &str) -> bool {
    is_linux_tar_name(name)
        || name.ends_with(".deb")
        || name.ends_with(".rpm")
        || name.ends_with(".appimage")
}

fn has_explicit_arch(name: &str) -> bool {
    name.contains("aarch64")
        || name.contains("arm64")
        || name.contains("x86_64")
        || name.contains("amd64")
        || name.contains("x64")
}

/// Select the best Linux update asset for `target_arch` and `pkg_kind`.
pub fn best_asset_for_linux<'a>(
    info: &'a UpdateInfo,
    target_arch: &str,
    pkg_kind: LinuxPackageKind,
) -> Option<&'a UpdateAsset> {
    let valid_assets: Vec<&UpdateAsset> = info
        .assets
        .iter()
        .filter(|asset| !is_non_package_asset(&asset.name.to_ascii_lowercase()))
        .collect();

    let matches_preferred = |name: &str| match pkg_kind {
        LinuxPackageKind::Deb => name.ends_with(".deb"),
        LinuxPackageKind::Rpm => name.ends_with(".rpm"),
        LinuxPackageKind::TarGz => is_linux_tar_name(name),
    };

    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        matches_preferred(&name) && matches_arch(&name, target_arch)
    }) {
        return Some(*asset);
    }
    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        matches_preferred(&name) && !has_explicit_arch(&name)
    }) {
        return Some(*asset);
    }
    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        is_linux_tar_name(&name) && matches_arch(&name, target_arch)
    }) {
        return Some(*asset);
    }
    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        is_linux_tar_name(&name) && !has_explicit_arch(&name)
    }) {
        return Some(*asset);
    }
    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        is_linux_pkg_name(&name) && matches_arch(&name, target_arch)
    }) {
        return Some(*asset);
    }
    valid_assets
        .into_iter()
        .find(|a| {
            let name = a.name.to_ascii_lowercase();
            is_linux_pkg_name(&name) && !has_explicit_arch(&name)
        })
}

pub fn best_asset(info: &UpdateInfo) -> Option<&UpdateAsset> {
    #[cfg(target_os = "linux")]
    {
        let has_linux_assets = info.assets.iter().any(|asset| {
            let name = asset.name.to_ascii_lowercase();
            !is_non_package_asset(&name) && is_linux_pkg_name(&name)
        });
        if has_linux_assets {
            return best_asset_for_linux(info, std::env::consts::ARCH, detect_linux_package_kind());
        }
    }
    best_asset_for_mode(info, is_installer_installed())
}

pub fn best_asset_for_mode(info: &UpdateInfo, is_installer: bool) -> Option<&UpdateAsset> {
    best_asset_for_target(info, is_installer, std::env::consts::OS, std::env::consts::ARCH)
}

fn matches_arch(name: &str, target_arch: &str) -> bool {
    match target_arch {
        "aarch64" => name.contains("aarch64") || name.contains("arm64"),
        "x86_64" => name.contains("x86_64") || name.contains("amd64") || name.contains("x64"),
        other => name.contains(other),
    }
}

pub fn best_asset_for_target<'a>(
    info: &'a UpdateInfo,
    is_installer: bool,
    target_os: &str,
    target_arch: &str,
) -> Option<&'a UpdateAsset> {
    let valid_assets: Vec<&UpdateAsset> = info
        .assets
        .iter()
        .filter(|asset| !is_non_package_asset(&asset.name.to_ascii_lowercase()))
        .collect();

    if target_os == "windows" {
        if is_installer {
            if let Some(asset) = valid_assets.iter().find(|a| {
                let name = a.name.to_ascii_lowercase();
                (name.contains("setup") || name.contains("installer") || name.ends_with(".msi"))
                    && name.ends_with(".exe")
                    && matches_arch(&name, target_arch)
            }) {
                return Some(*asset);
            }
            if let Some(asset) = valid_assets.iter().find(|a| {
                let name = a.name.to_ascii_lowercase();
                (name.contains("setup") || name.contains("installer") || name.ends_with(".msi"))
                    && name.ends_with(".exe")
            }) {
                return Some(*asset);
            }
        } else {
            if let Some(asset) = valid_assets.iter().find(|a| {
                let name = a.name.to_ascii_lowercase();
                name.ends_with(".zip") && (name.contains("win") || name.contains("x86_64"))
            }) {
                return Some(*asset);
            }
            if let Some(asset) = valid_assets.iter().find(|a| {
                let name = a.name.to_ascii_lowercase();
                name.ends_with(".exe") && !name.contains("setup") && !name.contains("installer")
            }) {
                return Some(*asset);
            }
        }

        return valid_assets.into_iter().find(|a| {
            let name = a.name.to_ascii_lowercase();
            name.ends_with(".exe") || name.ends_with(".zip") || name.ends_with(".msi")
        });
    }

    if target_os == "macos" {
        let is_mac_ext = |name: &str| {
            (name.ends_with(".dmg") || name.ends_with(".app.tar.gz") || name.ends_with(".zip"))
                && !name.contains("windows")
                && !name.contains("linux")
        };
        let has_mac_assets = valid_assets
            .iter()
            .any(|a| is_mac_ext(&a.name.to_ascii_lowercase()));
        if let Some(asset) = valid_assets.iter().find(|a| {
            let name = a.name.to_ascii_lowercase();
            is_mac_ext(&name) && matches_arch(&name, target_arch)
        }) {
            return Some(*asset);
        }
        if let Some(asset) = valid_assets.iter().find(|a| {
            let name = a.name.to_ascii_lowercase();
            is_mac_ext(&name) && !has_explicit_arch(&name)
        }) {
            return Some(*asset);
        }
        if has_mac_assets {
            return None;
        }
    }

    // Linux & other Unix-like targets
    let has_linux_assets = valid_assets
        .iter()
        .any(|a| is_linux_pkg_name(&a.name.to_ascii_lowercase()));
    if target_os == "linux" && has_linux_assets {
        let kind = if is_installer {
            LinuxPackageKind::Deb
        } else {
            LinuxPackageKind::TarGz
        };
        return best_asset_for_linux(info, target_arch, kind);
    }

    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        is_linux_tar_name(&name) && matches_arch(&name, target_arch)
    }) {
        return Some(*asset);
    }
    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        is_linux_pkg_name(&name) && matches_arch(&name, target_arch)
    }) {
        return Some(*asset);
    }
    if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        is_linux_pkg_name(&name) && !has_explicit_arch(&name)
    }) {
        return Some(*asset);
    }

    // Fallback when only Windows release packages exist (testing and cross-environment)
    if is_installer {
        if let Some(asset) = valid_assets.iter().find(|a| {
            let name = a.name.to_ascii_lowercase();
            (name.contains("setup") || name.contains("installer") || name.ends_with(".msi"))
                && name.ends_with(".exe")
        }) {
            return Some(*asset);
        }
    } else if let Some(asset) = valid_assets.iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        (name.ends_with(".zip") && (name.contains("win") || name.contains("x86_64")))
            || (name.ends_with(".exe") && !name.contains("setup") && !name.contains("installer"))
            || name.ends_with(".zip")
    }) {
        return Some(*asset);
    }

    valid_assets.into_iter().find(|a| {
        let name = a.name.to_ascii_lowercase();
        name.ends_with(".exe") || name.ends_with(".zip") || name.ends_with(".msi")
    })
}

/// Try to fetch the expected SHA-256 checksum from a matching `.sha256` asset in the release.
pub fn fetch_expected_sha256(
    info: &UpdateInfo,
    asset: &UpdateAsset,
    mirror: &UpdateMirror,
    custom_prefix: &str,
) -> Option<String> {
    let sha_asset_name = format!("{}.sha256", asset.name);
    let sha_asset = info.assets.iter().find(|a| a.name == sha_asset_name)?;
    let urls: Vec<String> = mirror
        .ordered_routes(&sha_asset.download_url, custom_prefix)
        .into_iter()
        .map(|(_, url)| url)
        .collect();

    for url in urls {
        let Ok(resp) = build_updater_agent(&url, 8, 10)
            .get(&url)
            .set("User-Agent", "AIToolPlus-Updater")
            .call()
        else {
            continue;
        };
        let Ok(text) = resp.into_string() else {
            continue;
        };
        if let Some(hex) = text.split_whitespace().next().map(|s| s.trim().to_lowercase())
            && !hex.is_empty()
        {
            return Some(hex);
        }
    }
    None
}

pub fn download(asset: &UpdateAsset, output: &Path) -> Result<PathBuf, String> {
    download_with_progress(&asset.download_url, asset.size, output, |_| true)
}

/// Download asset with progress callback and moving-average speed calculation.
///
/// `on_progress` is called with current `DownloadProgress`. Returning `false` from
/// `on_progress` aborts the download and removes the temporary file.
pub fn download_with_progress<F>(
    download_url: &str,
    expected_size: u64,
    output: &Path,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(DownloadProgress) -> bool,
{
    download_single_url(download_url, expected_size, output, &mut on_progress, true)
}

/// Download an update asset trying mirror/direct routes in priority order.
/// Immediately stops if `on_progress` returns `false` (user cancellation).
pub fn download_with_fallback<F>(
    canonical_url: &str,
    mirror: UpdateMirror,
    custom_prefix: &str,
    expected_size: u64,
    output: &Path,
    mut on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(DownloadProgress) -> bool,
{
    let routes = mirror.ordered_routes(canonical_url, custom_prefix);
    if routes.is_empty() {
        return Err("update asset URL must use http or https".into());
    }

    let mut last_err = None;
    for (route_label, url) in routes {
        let mut aborted = false;
        let res = download_single_url(
            &url,
            expected_size,
            output,
            &mut |p| {
                let cont = on_progress(p);
                if !cont {
                    aborted = true;
                }
                cont
            },
            false,
        );
        match res {
            Ok(path) => return Ok((path, route_label)),
            Err(e) if aborted => return Err(e),
            Err(e) => {
                let _ = std::fs::remove_file(output.with_extension("download.tmp"));
                last_err = Some(format!("{route_label}: {e}"));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| "update download failed".into()))
}

fn download_single_url<F>(
    download_url: &str,
    expected_size: u64,
    output: &Path,
    on_progress: &mut F,
    inline_gh_org_fallback: bool,
) -> Result<PathBuf, String>
where
    F: FnMut(DownloadProgress) -> bool,
{
    if !download_url.starts_with("https://") && !download_url.starts_with("http://") {
        return Err("update asset URL must use http or https".into());
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let agent = build_updater_agent(download_url, 15, 180);

    let response = match agent
        .get(download_url)
        .set("User-Agent", "AIToolPlus-Updater")
        .call()
    {
        Ok(resp) => resp,
        Err(first_err) => {
            if inline_gh_org_fallback {
                if let Some(rest) = download_url.strip_prefix("https://gh-proxy.com/") {
                    let fallback_url = format!("https://gh-proxy.org/{rest}");
                    build_updater_agent(&fallback_url, 15, 180)
                        .get(&fallback_url)
                        .set("User-Agent", "AIToolPlus-Updater")
                        .call()
                        .map_err(|_| format!("update download failed: {first_err}"))?
                } else {
                    return Err(format!("update download failed: {first_err}"));
                }
            } else {
                return Err(format!("update download failed: {first_err}"));
            }
        }
    };

    let content_len = response
        .header("content-length")
        .and_then(|h| h.parse::<u64>().ok())
        .filter(|&len| len > 0)
        .unwrap_or(expected_size);

    let temp = output.with_extension("download.tmp");
    let mut file = std::fs::File::create(&temp).map_err(|e| e.to_string())?;
    let mut input = response.into_reader();

    let mut buffer = [0u8; 32768];
    let mut downloaded = 0u64;
    let mut last_instant = std::time::Instant::now();
    let mut last_bytes = 0u64;
    let mut speed_bps = 0.0;

    // Initial progress report
    let _ = on_progress(DownloadProgress {
        downloaded: 0,
        total: content_len,
        percentage: 0.0,
        speed_bps: 0,
    });

    loop {
        let bytes_read = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let _ = std::fs::remove_file(&temp);
                return Err(format!("download read error: {e}"));
            }
        };

        if let Err(e) = file.write_all(&buffer[..bytes_read]) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("download write error: {e}"));
        }

        downloaded = downloaded.saturating_add(bytes_read as u64);

        let now = std::time::Instant::now();
        let elapsed = now.duration_since(last_instant);
        if elapsed >= std::time::Duration::from_millis(200) {
            let delta_bytes = downloaded.saturating_sub(last_bytes);
            let instant_speed = delta_bytes as f64 / elapsed.as_secs_f64();
            if speed_bps == 0.0 {
                speed_bps = instant_speed;
            } else {
                speed_bps = speed_bps * 0.7 + instant_speed * 0.3;
            }
            last_bytes = downloaded;
            last_instant = now;
        }

        let percentage = if content_len > 0 {
            ((downloaded as f64 / content_len as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        };

        let cont = on_progress(DownloadProgress {
            downloaded,
            total: content_len,
            percentage,
            speed_bps: speed_bps as u64,
        });

        if !cont {
            let _ = std::fs::remove_file(&temp);
            return Err("download cancelled by user".into());
        }
    }

    file.flush().map_err(|e| e.to_string())?;

    if content_len > 0 && downloaded != content_len {
        let _ = std::fs::remove_file(&temp);
        return Err(format!(
            "download size mismatch: expected {content_len}, got {downloaded}"
        ));
    }

    // Final progress report
    let _ = on_progress(DownloadProgress {
        downloaded,
        total: downloaded,
        percentage: 100.0,
        speed_bps: 0,
    });

    std::fs::rename(&temp, output).map_err(|e| e.to_string())?;
    Ok(output.to_path_buf())
}

/// Verify the SHA-256 checksum of a downloaded update asset.
pub fn verify_asset_sha256(file: &Path, expected_hex: &str) -> Result<bool, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut f, &mut hasher).map_err(|e| e.to_string())?;
    let actual_bytes = hasher.finalize();
    let mut actual_hex = String::with_capacity(64);
    for b in actual_bytes {
        use std::fmt::Write;
        let _ = write!(actual_hex, "{:02x}", b);
    }
    Ok(actual_hex.eq_ignore_ascii_case(expected_hex.trim()))
}

/// Generate the PowerShell update script for in-place replacement and restart.
#[cfg(target_os = "windows")]
pub fn build_update_script_content(
    downloaded_asset: &Path,
    current_exe: &Path,
    current_pid: u32,
) -> Result<String, String> {
    let filename = downloaded_asset
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if filename.ends_with(".zip") {
        let current_dir = current_exe
            .parent()
            .ok_or_else(|| "cannot determine application directory".to_string())?;

        Ok(format!(
            "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue\r\n\
             Start-Sleep -Milliseconds 600\r\n\
             $tempExtract = Join-Path $env:TEMP ('aitoolplus_extract_' + [System.Guid]::NewGuid().ToString('N'))\r\n\
             New-Item -ItemType Directory -Path $tempExtract -Force | Out-Null\r\n\
             Expand-Archive -Force -Path \"{src}\" -DestinationPath $tempExtract\r\n\
             $extractedExe = Get-ChildItem -Path $tempExtract -Filter \"aitoolplus.exe\" -Recurse | Select-Object -First 1\r\n\
             if ($extractedExe) {{\r\n\
                 $root = $extractedExe.Directory.FullName\r\n\
                 Copy-Item -Path \"$root\\*\" -Destination \"{dst_dir}\" -Recurse -Force\r\n\
             }} else {{\r\n\
                 Copy-Item -Path \"$tempExtract\\*\" -Destination \"{dst_dir}\" -Recurse -Force\r\n\
             }}\r\n\
             Remove-Item -Path $tempExtract -Recurse -Force -ErrorAction SilentlyContinue\r\n\
             Start-Process \"{dst_exe}\"\r\n\
             Remove-Item -Force \"$PSCommandPath\" -ErrorAction SilentlyContinue\r\n",
            pid = current_pid,
            src = downloaded_asset.to_string_lossy().replace('"', "`\""),
            dst_dir = current_dir.to_string_lossy().replace('"', "`\""),
            dst_exe = current_exe.to_string_lossy().replace('"', "`\"")
        ))
    } else if filename.ends_with(".exe") && !filename.contains("setup") && !filename.contains("installer") {
        Ok(format!(
            "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue\r\n\
             Start-Sleep -Milliseconds 600\r\n\
             Copy-Item -Force \"{src}\" \"{dst}\"\r\n\
             Start-Process \"{dst}\"\r\n\
             Remove-Item -Force \"$PSCommandPath\" -ErrorAction SilentlyContinue\r\n",
            pid = current_pid,
            src = downloaded_asset.to_string_lossy().replace('"', "`\""),
            dst = current_exe.to_string_lossy().replace('"', "`\"")
        ))
    } else {
        Err("unsupported update asset format for script replacement".into())
    }
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn linux_relaunch_snippet(exe_var: &str) -> String {
    format!(
        "if command -v setsid >/dev/null 2>&1; then\n\
           setsid -f \"{exe_var}\" </dev/null >/dev/null 2>&1 || nohup \"{exe_var}\" </dev/null >/dev/null 2>&1 &\n\
         else\n\
           nohup \"{exe_var}\" </dev/null >/dev/null 2>&1 &\n\
         fi\n\
         sleep 0.5\n"
    )
}

/// Generate a POSIX shell script that mounts a `.dmg`, replaces the `.app` bundle
/// cleanly (with backup/rollback and `osascript` privilege escalation if needed),
/// removes quarantine attributes, detaches the `.dmg`, and relaunches the app.
pub fn build_macos_dmg_update_script(
    downloaded_dmg: &Path,
    app_bundle: &Path,
    current_pid: u32,
) -> Result<String, String> {
    let app_dir = app_bundle
        .parent()
        .ok_or_else(|| "cannot determine parent directory of .app bundle".to_string())?;
    let dmg_q = shell_single_quote(&downloaded_dmg.to_string_lossy());
    let app_q = shell_single_quote(&app_bundle.to_string_lossy());
    let app_dir_q = shell_single_quote(&app_dir.to_string_lossy());

    Ok(format!(
        "#!/bin/sh\n\
         set -u\n\
         PID={pid}\n\
         DMG={dmg_q}\n\
         APP={app_q}\n\
         APP_DIR={app_dir_q}\n\
         LOG=\"$(dirname \"$DMG\")/run_update.log\"\n\
         : > \"$LOG\" 2>/dev/null || true\n\
         exec >>\"$LOG\" 2>&1\n\
         echo \"[updater] macOS update started pid=$PID app=$APP dmg=$DMG\"\n\
         i=0\n\
         while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 150 ]; do\n\
           sleep 0.2\n\
           i=$((i + 1))\n\
         done\n\
         sleep 0.5\n\
         MNT=$(mktemp -d /tmp/aitoolplus-mnt.XXXXXX)\n\
         cleanup() {{\n\
           hdiutil detach \"$MNT\" -force >/dev/null 2>&1 || true\n\
           rmdir \"$MNT\" >/dev/null 2>&1 || true\n\
           rm -f \"$0\" >/dev/null 2>&1 || true\n\
         }}\n\
         trap cleanup EXIT\n\
         if ! hdiutil attach \"$DMG\" -nobrowse -readonly -mountpoint \"$MNT\" -quiet; then\n\
           echo \"[updater] hdiutil attach failed\"\n\
           open \"$DMG\" >/dev/null 2>&1 || true\n\
           exit 1\n\
         fi\n\
         SRC_APP=$(find \"$MNT\" -maxdepth 2 -name '*.app' -type d | head -n 1)\n\
         if [ -z \"$SRC_APP\" ] || [ ! -d \"$SRC_APP\" ]; then\n\
           echo \"[updater] .app bundle not found in mounted DMG\"\n\
           open \"$DMG\" >/dev/null 2>&1 || true\n\
           exit 1\n\
         fi\n\
         BACKUP=\"${{APP}}.backup.$$\"\n\
         if [ -w \"$APP_DIR\" ] && {{ [ ! -e \"$APP\" ] || [ -w \"$APP\" ]; }}; then\n\
           rm -rf \"$BACKUP\" >/dev/null 2>&1 || true\n\
           if [ -e \"$APP\" ]; then\n\
             mv \"$APP\" \"$BACKUP\"\n\
           fi\n\
           if ditto \"$SRC_APP\" \"$APP\"; then\n\
             xattr -cr \"$APP\" >/dev/null 2>&1 || true\n\
             rm -rf \"$BACKUP\" >/dev/null 2>&1 || true\n\
           else\n\
             echo \"[updater] ditto replacement failed, rolling back\"\n\
             rm -rf \"$APP\" >/dev/null 2>&1 || true\n\
             if [ -e \"$BACKUP\" ]; then\n\
               mv \"$BACKUP\" \"$APP\" >/dev/null 2>&1 || true\n\
             fi\n\
             open \"$DMG\" >/dev/null 2>&1 || true\n\
             exit 1\n\
           fi\n\
         else\n\
           STAGE=$(mktemp -d /tmp/aitoolplus-stage.XXXXXX)\n\
           APP_NAME=$(basename \"$APP\")\n\
           STAGED_APP=\"$STAGE/$APP_NAME\"\n\
           if ! ditto \"$SRC_APP\" \"$STAGED_APP\"; then\n\
             echo \"[updater] staging ditto failed\"\n\
             rm -rf \"$STAGE\" >/dev/null 2>&1 || true\n\
             open \"$DMG\" >/dev/null 2>&1 || true\n\
             exit 1\n\
           fi\n\
           ADMIN_SH=\"/tmp/aitoolplus-admin-apply.$$.sh\"\n\
           cat > \"$ADMIN_SH\" <<'ADMIN_EOF'\n\
#!/bin/sh\n\
set -e\n\
APP=\"$1\"\n\
STAGED_APP=\"$2\"\n\
BACKUP=\"${{APP}}.backup.$$\"\n\
rm -rf \"$BACKUP\" >/dev/null 2>&1 || true\n\
if [ -e \"$APP\" ]; then\n\
  mv \"$APP\" \"$BACKUP\"\n\
fi\n\
if ditto \"$STAGED_APP\" \"$APP\"; then\n\
  xattr -cr \"$APP\" >/dev/null 2>&1 || true\n\
  rm -rf \"$BACKUP\" >/dev/null 2>&1 || true\n\
else\n\
  rm -rf \"$APP\" >/dev/null 2>&1 || true\n\
  if [ -e \"$BACKUP\" ]; then\n\
    mv \"$BACKUP\" \"$APP\" >/dev/null 2>&1 || true\n\
  fi\n\
  exit 1\n\
fi\n\
ADMIN_EOF\n\
           chmod 755 \"$ADMIN_SH\"\n\
           APP_ESCAPED=$(printf '%s' \"$APP\" | sed \"s/'/'\\\\\\\\''/g\")\n\
           STAGED_ESCAPED=$(printf '%s' \"$STAGED_APP\" | sed \"s/'/'\\\\\\\\''/g\")\n\
           if ! osascript -e \"do shell script \\\"/bin/sh '$ADMIN_SH' '$APP_ESCAPED' '$STAGED_ESCAPED'\\\" with administrator privileges\"; then\n\
             echo \"[updater] privileged apply failed or cancelled\"\n\
             rm -f \"$ADMIN_SH\" >/dev/null 2>&1 || true\n\
             rm -rf \"$STAGE\" >/dev/null 2>&1 || true\n\
             open \"$DMG\" >/dev/null 2>&1 || true\n\
             exit 1\n\
           fi\n\
           rm -f \"$ADMIN_SH\" >/dev/null 2>&1 || true\n\
           rm -rf \"$STAGE\" >/dev/null 2>&1 || true\n\
         fi\n\
         hdiutil detach \"$MNT\" -quiet >/dev/null 2>&1 || hdiutil detach \"$MNT\" -force >/dev/null 2>&1 || true\n\
         touch \"$APP\" >/dev/null 2>&1 || true\n\
         sleep 1\n\
         echo \"[updater] relaunching $APP\"\n\
         if ! open -a \"$APP\"; then\n\
           if ! open -n \"$APP\"; then\n\
             nohup \"$APP/Contents/MacOS/aitoolplus\" </dev/null >/dev/null 2>&1 &\n\
           fi\n\
         fi\n\
         sleep 1\n",
        pid = current_pid,
        dmg_q = dmg_q,
        app_q = app_q,
        app_dir_q = app_dir_q,
    ))
}

/// Generate the POSIX shell update script for Linux (`.tar.gz`, `.deb`, `.rpm`, `.zip`, `.appimage`)
/// and non-DMG Unix updates.
pub fn build_linux_update_script(
    downloaded_asset: &Path,
    current_exe: &Path,
    current_pid: u32,
) -> Result<String, String> {
    let filename = downloaded_asset
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let current_dir = current_exe
        .parent()
        .ok_or_else(|| "cannot determine application directory".to_string())?;

    let src_q = shell_single_quote(&downloaded_asset.to_string_lossy());
    let dst_dir_q = shell_single_quote(&current_dir.to_string_lossy());
    let dst_exe_q = shell_single_quote(&current_exe.to_string_lossy());

    if filename.ends_with(".tar.gz") || filename.ends_with(".tgz") {
        let relaunch = linux_relaunch_snippet("$DST_EXE");
        Ok(format!(
            "#!/bin/sh\n\
             set -u\n\
             PID={pid}\n\
             SRC={src_q}\n\
             DST_DIR={dst_dir_q}\n\
             DST_EXE={dst_exe_q}\n\
             LOG=\"$(dirname \"$SRC\")/run_update.log\"\n\
             : > \"$LOG\" 2>/dev/null || true\n\
             exec >>\"$LOG\" 2>&1\n\
             echo \"[updater] linux tar.gz update started pid=$PID dst=$DST_EXE src=$SRC\"\n\
             i=0\n\
             while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 150 ]; do\n\
               sleep 0.2\n\
               i=$((i + 1))\n\
             done\n\
             sleep 0.3\n\
             TMP=$(mktemp -d /tmp/aitoolplus-tar.XXXXXX)\n\
             cleanup() {{\n\
               rm -rf \"$TMP\" >/dev/null 2>&1 || true\n\
               rm -f \"$0\" >/dev/null 2>&1 || true\n\
             }}\n\
             trap cleanup EXIT\n\
             if ! tar -xzf \"$SRC\" -C \"$TMP\"; then\n\
               echo \"[updater] tar extraction failed\"\n\
               xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
               exit 1\n\
             fi\n\
             NEW_BIN=$(find \"$TMP\" -maxdepth 3 -type f -name 'aitoolplus' | head -n 1)\n\
             if [ -z \"$NEW_BIN\" ] || [ ! -f \"$NEW_BIN\" ]; then\n\
               echo \"[updater] extracted aitoolplus binary not found\"\n\
               xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
               exit 1\n\
             fi\n\
             chmod 755 \"$NEW_BIN\"\n\
             if [ -w \"$DST_DIR\" ] && {{ [ ! -e \"$DST_EXE\" ] || [ -w \"$DST_EXE\" ]; }}; then\n\
               STAGED=\"${{DST_EXE}}.new.$$\"\n\
               cp -f \"$NEW_BIN\" \"$STAGED\" && chmod 755 \"$STAGED\" && mv -f \"$STAGED\" \"$DST_EXE\"\n\
             elif command -v pkexec >/dev/null 2>&1; then\n\
               if ! pkexec install -m 755 \"$NEW_BIN\" \"$DST_EXE\"; then\n\
                 echo \"[updater] pkexec install failed\"\n\
                 xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
                 exit 1\n\
               fi\n\
             else\n\
               echo \"[updater] target not writable and pkexec unavailable\"\n\
               xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
               exit 1\n\
             fi\n\
             echo \"[updater] relaunching $DST_EXE\"\n\
             {relaunch}",
            pid = current_pid,
            src_q = src_q,
            dst_dir_q = dst_dir_q,
            dst_exe_q = dst_exe_q,
            relaunch = relaunch,
        ))
    } else if filename.ends_with(".deb") {
        let relaunch = linux_relaunch_snippet("$LAUNCH_EXE");
        Ok(format!(
            "#!/bin/sh\n\
             set -u\n\
             PID={pid}\n\
             SRC={src_q}\n\
             DST_EXE={dst_exe_q}\n\
             LOG=\"$(dirname \"$SRC\")/run_update.log\"\n\
             : > \"$LOG\" 2>/dev/null || true\n\
             exec >>\"$LOG\" 2>&1\n\
             echo \"[updater] linux deb update started pid=$PID dst=$DST_EXE src=$SRC\"\n\
             i=0\n\
             while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 150 ]; do\n\
               sleep 0.2\n\
               i=$((i + 1))\n\
             done\n\
             sleep 0.3\n\
             TMP_PKG=\"/tmp/aitoolplus-update-$$.deb\"\n\
             cleanup() {{\n\
               rm -f \"$TMP_PKG\" >/dev/null 2>&1 || true\n\
               rm -f \"$0\" >/dev/null 2>&1 || true\n\
             }}\n\
             trap cleanup EXIT\n\
             cp -f \"$SRC\" \"$TMP_PKG\"\n\
             chmod 644 \"$TMP_PKG\"\n\
             if ! command -v pkexec >/dev/null 2>&1; then\n\
               echo \"[updater] pkexec unavailable\"\n\
               xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
               exit 1\n\
             fi\n\
             if command -v apt-get >/dev/null 2>&1; then\n\
               if ! pkexec env DEBIAN_FRONTEND=noninteractive apt-get install -y --reinstall \"$TMP_PKG\"; then\n\
                 if ! pkexec dpkg -i \"$TMP_PKG\"; then\n\
                   echo \"[updater] deb installation failed\"\n\
                   xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
                   exit 1\n\
                 fi\n\
               fi\n\
             elif ! pkexec dpkg -i \"$TMP_PKG\"; then\n\
               echo \"[updater] dpkg installation failed\"\n\
               xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
               exit 1\n\
             fi\n\
             LAUNCH_EXE=\"$DST_EXE\"\n\
             if [ -x /usr/bin/aitoolplus ]; then\n\
               LAUNCH_EXE=\"/usr/bin/aitoolplus\"\n\
             fi\n\
             echo \"[updater] relaunching $LAUNCH_EXE\"\n\
             {relaunch}",
            pid = current_pid,
            src_q = src_q,
            dst_exe_q = dst_exe_q,
            relaunch = relaunch,
        ))
    } else if filename.ends_with(".rpm") {
        let relaunch = linux_relaunch_snippet("$LAUNCH_EXE");
        Ok(format!(
            "#!/bin/sh\n\
             set -u\n\
             PID={pid}\n\
             SRC={src_q}\n\
             DST_EXE={dst_exe_q}\n\
             LOG=\"$(dirname \"$SRC\")/run_update.log\"\n\
             : > \"$LOG\" 2>/dev/null || true\n\
             exec >>\"$LOG\" 2>&1\n\
             echo \"[updater] linux rpm update started pid=$PID dst=$DST_EXE src=$SRC\"\n\
             i=0\n\
             while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 150 ]; do\n\
               sleep 0.2\n\
               i=$((i + 1))\n\
             done\n\
             sleep 0.3\n\
             TMP_PKG=\"/tmp/aitoolplus-update-$$.rpm\"\n\
             cleanup() {{\n\
               rm -f \"$TMP_PKG\" >/dev/null 2>&1 || true\n\
               rm -f \"$0\" >/dev/null 2>&1 || true\n\
             }}\n\
             trap cleanup EXIT\n\
             cp -f \"$SRC\" \"$TMP_PKG\"\n\
             chmod 644 \"$TMP_PKG\"\n\
             if ! command -v pkexec >/dev/null 2>&1; then\n\
               echo \"[updater] pkexec unavailable\"\n\
               xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
               exit 1\n\
             fi\n\
             INSTALLED=0\n\
             if command -v dnf >/dev/null 2>&1; then\n\
               pkexec dnf install -y --setopt=localpkg_gpgcheck=0 \"$TMP_PKG\" && INSTALLED=1\n\
             elif command -v zypper >/dev/null 2>&1; then\n\
               pkexec zypper --non-interactive --no-gpg-checks install --allow-unsigned-rpm \"$TMP_PKG\" && INSTALLED=1\n\
             elif command -v yum >/dev/null 2>&1; then\n\
               pkexec yum install -y --setopt=localpkg_gpgcheck=0 \"$TMP_PKG\" && INSTALLED=1\n\
             fi\n\
             if [ \"$INSTALLED\" -ne 1 ]; then\n\
               if ! pkexec rpm -Uvh --replacepkgs \"$TMP_PKG\"; then\n\
                 echo \"[updater] rpm installation failed\"\n\
                 xdg-open \"$(dirname \"$SRC\")\" >/dev/null 2>&1 || true\n\
                 exit 1\n\
               fi\n\
             fi\n\
             LAUNCH_EXE=\"$DST_EXE\"\n\
             if [ -x /usr/bin/aitoolplus ]; then\n\
               LAUNCH_EXE=\"/usr/bin/aitoolplus\"\n\
             fi\n\
             echo \"[updater] relaunching $LAUNCH_EXE\"\n\
             {relaunch}",
            pid = current_pid,
            src_q = src_q,
            dst_exe_q = dst_exe_q,
            relaunch = relaunch,
        ))
    } else if filename.ends_with(".zip") {
        let relaunch = linux_relaunch_snippet("$DST_EXE");
        Ok(format!(
            "#!/bin/sh\n\
             set -u\n\
             PID={pid}\n\
             SRC={src_q}\n\
             DST_DIR={dst_dir_q}\n\
             DST_EXE={dst_exe_q}\n\
             LOG=\"$(dirname \"$SRC\")/run_update.log\"\n\
             : > \"$LOG\" 2>/dev/null || true\n\
             exec >>\"$LOG\" 2>&1\n\
             echo \"[updater] linux zip update started pid=$PID dst=$DST_EXE src=$SRC\"\n\
             i=0\n\
             while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 150 ]; do\n\
               sleep 0.2\n\
               i=$((i + 1))\n\
             done\n\
             sleep 0.3\n\
             unzip -o \"$SRC\" -d \"$DST_DIR\"\n\
             chmod +x \"$DST_EXE\"\n\
             {relaunch}\
             rm -f \"$0\" >/dev/null 2>&1 || true\n",
            pid = current_pid,
            src_q = src_q,
            dst_dir_q = dst_dir_q,
            dst_exe_q = dst_exe_q,
            relaunch = relaunch,
        ))
    } else if filename.ends_with(".appimage") || !filename.contains('.') {
        let relaunch = linux_relaunch_snippet("$DST_EXE");
        Ok(format!(
            "#!/bin/sh\n\
             set -u\n\
             PID={pid}\n\
             SRC={src_q}\n\
             DST_EXE={dst_exe_q}\n\
             LOG=\"$(dirname \"$SRC\")/run_update.log\"\n\
             : > \"$LOG\" 2>/dev/null || true\n\
             exec >>\"$LOG\" 2>&1\n\
             echo \"[updater] linux binary update started pid=$PID dst=$DST_EXE src=$SRC\"\n\
             i=0\n\
             while kill -0 \"$PID\" 2>/dev/null && [ \"$i\" -lt 150 ]; do\n\
               sleep 0.2\n\
               i=$((i + 1))\n\
             done\n\
             sleep 0.3\n\
             STAGED=\"${{DST_EXE}}.new.$$\"\n\
             cp -f \"$SRC\" \"$STAGED\" && chmod +x \"$STAGED\" && mv -f \"$STAGED\" \"$DST_EXE\"\n\
             {relaunch}\
             rm -f \"$0\" >/dev/null 2>&1 || true\n",
            pid = current_pid,
            src_q = src_q,
            dst_exe_q = dst_exe_q,
            relaunch = relaunch,
        ))
    } else {
        Err("unsupported update asset format for script replacement".into())
    }
}

/// Generate the POSIX shell update script for in-place replacement and restart on macOS/Linux.
#[cfg(not(target_os = "windows"))]
pub fn build_update_script_content(
    downloaded_asset: &Path,
    current_exe: &Path,
    current_pid: u32,
) -> Result<String, String> {
    let filename = downloaded_asset
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if filename.ends_with(".dmg") {
        let app_bundle = find_macos_app_bundle(current_exe).ok_or_else(|| {
            "cannot determine writable .app bundle for DMG replacement".to_string()
        })?;
        build_macos_dmg_update_script(downloaded_asset, &app_bundle, current_pid)
    } else {
        build_linux_update_script(downloaded_asset, current_exe, current_pid)
    }
}

/// Launch the downloaded installer or perform in-place replacement and restart.
/// Exits the current process upon successful launch.
pub fn install_update_and_restart(downloaded_asset: &Path) -> Result<(), String> {
    if !downloaded_asset.is_file() {
        return Err(format!(
            "update asset not found: {}",
            downloaded_asset.display()
        ));
    }
    #[cfg(target_os = "windows")]
    {
        let filename = downloaded_asset
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if filename.contains("setup")
            || filename.contains("installer")
            || filename.ends_with(".msi")
        {
            std::process::Command::new(downloaded_asset)
                .spawn()
                .map_err(|e| format!("failed to launch installer: {e}"))?;
            std::process::exit(0);
        }

        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let current_pid = std::process::id();
        let script_content = build_update_script_content(downloaded_asset, &current_exe, current_pid)?;

        let temp_script = downloaded_asset
            .parent()
            .unwrap_or(Path::new("."))
            .join("run_update.ps1");
        std::fs::write(&temp_script, script_content).map_err(|e| e.to_string())?;

        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &temp_script.to_string_lossy(),
            ])
            .spawn()
            .map_err(|e| format!("failed to spawn updater script: {e}"))?;

        std::process::exit(0);
    }
    #[cfg(target_os = "macos")]
    {
        let filename = downloaded_asset
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let current_pid = std::process::id();

        let script_content = if filename.ends_with(".dmg") {
            match find_macos_app_bundle(&current_exe) {
                Some(app_bundle) => {
                    build_macos_dmg_update_script(downloaded_asset, &app_bundle, current_pid)?
                }
                None => {
                    let _ = opener::open(downloaded_asset);
                    std::process::exit(0);
                }
            }
        } else {
            build_linux_update_script(downloaded_asset, &current_exe, current_pid)?
        };

        let temp_script = downloaded_asset
            .parent()
            .unwrap_or(Path::new("."))
            .join("run_update.sh");
        std::fs::write(&temp_script, &script_content).map_err(|e| e.to_string())?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp_script, std::fs::Permissions::from_mode(0o755));
        }

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            use std::process::Stdio;
            std::process::Command::new("/bin/sh")
                .arg(&temp_script)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .map_err(|e| format!("failed to spawn updater script: {e}"))?;
        }

        std::process::exit(0);
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let current_pid = std::process::id();
        let script_content = build_linux_update_script(downloaded_asset, &current_exe, current_pid)?;

        let temp_script = downloaded_asset
            .parent()
            .unwrap_or(Path::new("."))
            .join("run_update.sh");
        std::fs::write(&temp_script, &script_content).map_err(|e| e.to_string())?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp_script, std::fs::Permissions::from_mode(0o755));
        }

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            use std::process::Stdio;
            std::process::Command::new("/bin/sh")
                .arg(&temp_script)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .map_err(|e| format!("failed to spawn updater script: {e}"))?;
        }

        std::process::exit(0);
    }
}

/// Whether the currently running executable is managed by Scoop.
pub fn is_scoop_install() -> bool {
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe_path) = std::env::current_exe() {
            let roots: Vec<String> = ["SCOOP", "SCOOP_GLOBAL"]
                .into_iter()
                .filter_map(|name| std::env::var_os(name))
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            return is_scoop_install_path(&exe_path.to_string_lossy(), &roots);
        }
    }
    false
}

/// Pure path check for Scoop-managed executables (case-insensitive).
pub fn is_scoop_install_path(exe_path: &str, roots: &[String]) -> bool {
    let normalize = |path: &str| {
        let normalized = path.replace('/', "\\").to_lowercase();
        let normalized = if let Some(suffix) = normalized.strip_prefix(r"\\?\unc\") {
            format!(r"\\{suffix}")
        } else {
            normalized
                .strip_prefix(r"\\?\")
                .unwrap_or(&normalized)
                .to_string()
        };
        normalized.trim_end_matches('\\').to_string()
    };
    let normalized_exe = normalize(exe_path);
    normalized_exe.contains("\\scoop\\apps\\")
        || roots
            .iter()
            .filter(|root| !root.trim().is_empty())
            .any(|root| normalized_exe.starts_with(&format!("{}\\apps\\", normalize(root))))
}

fn normalize_version(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('v')
        .split_once('-')
        .map(|(stable, _)| stable)
        .unwrap_or(value.trim().trim_start_matches('v'))
        .to_string()
}

fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let parse = |value: &str| -> Vec<u64> {
        value
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let left = parse(left);
    let right = parse(right);
    for index in 0..left.len().max(right.len()) {
        let order = left
            .get(index)
            .copied()
            .unwrap_or(0)
            .cmp(&right.get(index).copied().unwrap_or(0));
        if !order.is_eq() {
            return order;
        }
    }
    std::cmp::Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn version_compare_and_asset_selection() {
        assert!(compare_versions("1.2.0", "1.1.9").is_gt());
        assert!(compare_versions("1.0", "1.0.0").is_eq());
        assert_eq!(normalize_version("v2.3.4-beta"), "2.3.4");
        let info = UpdateInfo {
            current_version: "1.0.0".into(),
            latest_version: "2.0.0".into(),
            update_available: true,
            release_url: String::new(),
            release_notes: String::new(),
            published_at: None,
            assets: vec![
                UpdateAsset {
                    name: "aitoolplus-linux.AppImage".into(),
                    download_url: "https://example.com/linux".into(),
                    size: 1,
                },
                UpdateAsset {
                    name: "aitoolplus-macos.dmg".into(),
                    download_url: "https://example.com/macos".into(),
                    size: 1,
                },
                UpdateAsset {
                    name: "aitoolplus-windows.exe".into(),
                    download_url: "https://example.com/windows".into(),
                    size: 1,
                },
            ],
        };
        let best = best_asset(&info).unwrap();
        if cfg!(windows) {
            assert!(best.name.contains("windows"));
        } else if cfg!(target_os = "macos") {
            assert!(best.name.contains("macos"));
        } else if cfg!(target_os = "linux") {
            assert!(best.name.contains("linux"));
        }
    }

    #[test]
    fn update_check_against_mock_release_api() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let body = serde_json::json!({
                "tag_name": "v1.2.3",
                "html_url": "https://example.com/release",
                "body": "notes",
                "published_at": "2026-01-01T00:00:00Z",
                "prerelease": false,
                "draft": false,
                "assets": [{
                    "name": "aitoolplus-windows.exe",
                    "browser_download_url": "https://example.com/aitoolplus.exe",
                    "size": 42
                }]
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        let info = check_latest_at(&format!("http://{address}/latest"), "1.0.0").unwrap();
        server.join().unwrap();
        assert!(info.update_available);
        assert_eq!(info.latest_version, "1.2.3");
        assert_eq!(info.assets.len(), 1);
    }

    #[test]
    fn verify_asset_sha256_test() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file = temp_dir.path().join("test-asset.bin");
        std::fs::write(&file, b"hello world\n").unwrap();
        let expected = "a948904f2f0f479b8f8197694b30184b0d2ed1c1cd2a1ec0fb85d299a192a447";
        assert!(verify_asset_sha256(&file, expected).unwrap());
        assert!(
            !verify_asset_sha256(
                &file,
                "0000000000000000000000000000000000000000000000000000000000000000"
            )
            .unwrap()
        );
    }

    #[test]
    fn update_mirror_url_transformations() {
        let orig = "https://github.com/aitoolplus/aitoolplus/releases/download/v0.1.0/aitoolplus-setup.exe";
        assert_eq!(UpdateMirror::Official.apply_url(orig, ""), orig);
        assert_eq!(
            UpdateMirror::GhProxy.apply_url(orig, ""),
            format!("https://gh-proxy.com/{orig}")
        );
        // Idempotent when already prefixed
        assert_eq!(
            UpdateMirror::GhProxy.apply_url(&format!("https://gh-proxy.com/{orig}"), ""),
            format!("https://gh-proxy.com/{orig}")
        );
    }

    #[test]
    fn update_check_against_tauri_latest_json() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let body = serde_json::json!({
                "version": "1.3.0",
                "notes": "New UI improvements and bugfixes",
                "pub_date": "2026-09-22T12:00:00Z",
                "platforms": {
                    "windows-x86_64": {
                        "signature": "sig123",
                        "url": "https://example.com/aitoolplus-setup.exe"
                    }
                }
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        let info = check_latest_at(&format!("http://{address}/latest.json"), "1.0.0").unwrap();
        server.join().unwrap();
        assert!(info.update_available);
        assert_eq!(info.latest_version, "1.3.0");
        assert!(info.assets.iter().any(|a| a.name == "aitoolplus-setup.exe"));
    }

    #[test]
    fn download_with_progress_local_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let data = vec![42u8; 1024];
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(&data).unwrap();
        });

        let temp_dir = tempfile::tempdir().unwrap();
        let out_file = temp_dir.path().join("downloaded.bin");

        let mut progress_count = 0;
        let downloaded_path = download_with_progress(
            &format!("http://{address}/download"),
            1024,
            &out_file,
            |p| {
                progress_count += 1;
                assert!(p.percentage <= 100.0);
                true
            },
        )
        .unwrap();

        server.join().unwrap();
        assert_eq!(downloaded_path, out_file);
        assert!(out_file.is_file());
        assert_eq!(std::fs::metadata(&out_file).unwrap().len(), 1024);
        assert!(progress_count >= 1);
    }

    #[test]
    fn update_check_404_handles_gracefully_as_up_to_date() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"message\":\"Not Found\"}";
            stream.write_all(response.as_bytes()).unwrap();
        });

        let info = check_latest_at(&format!("http://{address}/latest"), "0.1.0").unwrap();
        server.join().unwrap();
        assert!(!info.update_available);
        assert_eq!(info.current_version, "0.1.0");
        assert_eq!(info.latest_version, "0.1.0");
        assert!(info.assets.is_empty());
    }

    #[test]
    fn update_check_403_rate_limit_returns_friendly_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let response = "HTTP/1.1 403 Forbidden\r\nContent-Length: 31\r\nConnection: close\r\n\r\n{\"message\":\"API rate limit\"}";
            stream.write_all(response.as_bytes()).unwrap();
        });

        let err = check_latest_at(&format!("http://{address}/latest"), "0.1.0").unwrap_err();
        server.join().unwrap();
        assert!(err.contains("rate limit"));
    }

    #[test]
    fn test_update_check_auto_fallback_on_403() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            // First request: hits /api/releases/latest -> returns 403 Forbidden
            let (mut stream1, _) = listener.accept().unwrap();
            let mut reader1 = BufReader::new(stream1.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader1.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let response403 = "HTTP/1.1 403 Forbidden\r\nContent-Length: 31\r\nConnection: close\r\n\r\n{\"message\":\"API rate limit\"}";
            stream1.write_all(response403.as_bytes()).unwrap();

            // Second request: automatic fallback to /releases/latest/download/latest.json -> returns 200 OK
            let (mut stream2, _) = listener.accept().unwrap();
            let mut reader2 = BufReader::new(stream2.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader2.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let body = serde_json::json!({
                "version": "0.1.12",
                "notes": "Fallback release notes",
                "pub_date": "2026-10-23T11:00:00Z",
                "platforms": {
                    "windows-x86_64": {
                        "url": "https://example.com/aitoolplus-setup.exe"
                    }
                }
            }).to_string();
            let response200 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream2.write_all(response200.as_bytes()).unwrap();
        });

        // Call API that returns 403; it must seamlessly fallback and succeed
        let api_url = format!("http://{address}/api/releases/latest");
        let info = check_latest_at(&api_url, "0.1.10").expect("should seamlessly fallback and succeed");
        server.join().unwrap();

        assert!(info.update_available);
        assert_eq!(info.latest_version, "0.1.12");
        assert!(info.assets.iter().any(|a| a.name == "aitoolplus-setup.exe"));
    }

    #[test]
    fn full_in_app_update_lifecycle_e2e() {
        use sha2::{Digest, Sha256};

        let payload_bytes = vec![0x90; 8192];
        let mut hasher = Sha256::new();
        hasher.update(&payload_bytes);
        let expected_sha256 = format!("{:x}", hasher.finalize());

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let payload_clone = payload_bytes.clone();
        let server = std::thread::spawn(move || {
            // First connection: /api/latest
            let (mut stream1, _) = listener.accept().unwrap();
            let mut reader1 = BufReader::new(stream1.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader1.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let release_json = serde_json::json!({
                "tag_name": "v0.2.0",
                "html_url": "https://github.com/821869798/aitoolplus/releases/tag/v0.2.0",
                "body": "### What's New in v0.2.0\n- In-app update support\n- UI bug fixes",
                "published_at": "2026-09-22T19:00:00Z",
                "assets": [
                    {
                        "name": "aitoolplus-setup.exe",
                        "browser_download_url": format!("http://{address}/download/aitoolplus-setup.exe"),
                        "size": payload_clone.len() as u64
                    }
                ]
            }).to_string();
            let resp1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{release_json}",
                release_json.len()
            );
            stream1.write_all(resp1.as_bytes()).unwrap();

            // Second connection: /download/aitoolplus-setup.exe
            let (mut stream2, _) = listener.accept().unwrap();
            let mut reader2 = BufReader::new(stream2.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader2.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let resp2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload_clone.len()
            );
            stream2.write_all(resp2.as_bytes()).unwrap();
            stream2.write_all(&payload_clone).unwrap();
        });

        // 1. Check for updates from current v0.1.0
        let update_info = check_latest_at(&format!("http://{address}/api/latest"), "0.1.0").unwrap();
        assert!(update_info.update_available);
        assert_eq!(update_info.latest_version, "0.2.0");
        assert_eq!(update_info.current_version, "0.1.0");
        assert!(update_info.release_notes.contains("In-app update support"));

        // 2. Select best asset
        let asset = best_asset(&update_info).expect("asset found");
        assert_eq!(asset.name, "aitoolplus-setup.exe");
        assert_eq!(asset.size, 8192);

        // 3. Download asset with progress tracking
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join(&asset.name);

        let mut progress_events = Vec::new();
        let downloaded = download_with_progress(
            &asset.download_url,
            asset.size,
            &target_file,
            |p| {
                progress_events.push(p);
                true
            },
        ).expect("download succeeds");

        server.join().unwrap();

        // 4. Verify downloaded file integrity
        assert_eq!(downloaded, target_file);
        assert!(target_file.is_file());
        let disk_bytes = std::fs::read(&target_file).unwrap();
        assert_eq!(disk_bytes, payload_bytes);

        // 5. Verify SHA-256 calculation
        assert!(verify_asset_sha256(&target_file, &expected_sha256).unwrap());
        assert!(!verify_asset_sha256(&target_file, "wrong_hash").unwrap());

        // 6. Verify progress sequence reached 100%
        assert!(!progress_events.is_empty());
        let last_event = progress_events.last().unwrap();
        assert_eq!(last_event.downloaded, 8192);
        assert_eq!(last_event.total, 8192);
        assert_eq!(last_event.percentage, 100.0);
    }

    #[test]
    fn detects_scoop_install_paths() {
        assert!(is_scoop_install_path(
            r"C:\Users\User\scoop\apps\aitoolplus\0.1.0\aitoolplus.exe",
            &[],
        ));
        assert!(is_scoop_install_path(
            r"D:\Scoop\Apps\aitoolplus\current\aitoolplus.exe",
            &[],
        ));
        assert!(!is_scoop_install_path(
            r"C:\Program Files\AIToolPlus\aitoolplus.exe",
            &[],
        ));
        assert!(!is_scoop_install_path(
            r"C:\Users\User\AppData\Local\Programs\AIToolPlus\aitoolplus.exe",
            &[],
        ));
    }

    #[test]
    fn test_portable_vs_installer_asset_selection() {
        let assets = vec![
            UpdateAsset {
                name: "aitoolplus-setup.exe.sha256".to_string(),
                download_url: "https://example.com/aitoolplus-setup.exe.sha256".to_string(),
                size: 66,
            },
            UpdateAsset {
                name: "aitoolplus-setup.exe".to_string(),
                download_url: "https://example.com/aitoolplus-setup.exe".to_string(),
                size: 5127083,
            },
            UpdateAsset {
                name: "aitoolplus-windows-x86_64.zip".to_string(),
                download_url: "https://example.com/aitoolplus-windows-x86_64.zip".to_string(),
                size: 6564794,
            },
            UpdateAsset {
                name: "aitoolplus-windows-x86_64.zip.sha256".to_string(),
                download_url: "https://example.com/aitoolplus-windows-x86_64.zip.sha256".to_string(),
                size: 66,
            },
            UpdateAsset {
                name: "latest.json".to_string(),
                download_url: "https://example.com/latest.json".to_string(),
                size: 351,
            },
        ];

        let info = UpdateInfo {
            current_version: "0.0.1".to_string(),
            latest_version: "0.1.0".to_string(),
            update_available: true,
            release_url: "https://example.com".to_string(),
            release_notes: "test notes".to_string(),
            published_at: None,
            assets,
        };

        // When running in installer mode, setup.exe should be selected
        let installer_asset = best_asset_for_mode(&info, true).expect("installer asset");
        assert_eq!(installer_asset.name, "aitoolplus-setup.exe");

        // When running in portable mode, zip should be selected
        let portable_asset = best_asset_for_mode(&info, false).expect("portable asset");
        assert_eq!(portable_asset.name, "aitoolplus-windows-x86_64.zip");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_build_update_script_zip() {
        let zip_asset = Path::new(r"C:\Users\User\AppData\Roaming\aitoolplus\updates\aitoolplus-windows-x86_64.zip");
        let current_exe = Path::new(r"D:\Tools\aitoolplus\aitoolplus.exe");
        let script = build_update_script_content(zip_asset, current_exe, 12345).unwrap();

        assert!(script.contains("Wait-Process -Id 12345"));
        assert!(script.contains("Expand-Archive -Force"));
        assert!(script.contains(r"aitoolplus-windows-x86_64.zip"));
        assert!(script.contains(r"D:\Tools\aitoolplus"));
        assert!(script.contains(r"Start-Process"));
        assert!(script.contains("Remove-Item -Force \"$PSCommandPath\""));
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn test_build_update_script_standalone_exe() {
        let exe_asset = Path::new(r"C:\Users\User\AppData\Roaming\aitoolplus\updates\aitoolplus.exe");
        let current_exe = Path::new(r"D:\Tools\aitoolplus\aitoolplus.exe");
        let script = build_update_script_content(exe_asset, current_exe, 12345).unwrap();

        assert!(script.contains("Wait-Process -Id 12345"));
        assert!(script.contains("Copy-Item -Force"));
        assert!(script.contains(r"Start-Process"));
    }

    #[test]
    fn test_live_github_release_detection_and_portable_asset() {
        let info = match check_latest("0.0.1") {
            Ok(info) => info,
            Err(e) => {
                eprintln!("Skipping live test due to network/rate limit: {e}");
                return;
            }
        };

        assert!(info.update_available, "Update should be available from 0.0.1");
        assert!(compare_versions(&info.latest_version, "0.0.1").is_gt(), "latest version should be > 0.0.1");

        // Portable mode check (explicit Windows target so test passes across all OS runners)
        let portable_asset =
            best_asset_for_target(&info, false, "windows", "x86_64").expect("portable asset found");
        assert_eq!(portable_asset.name, "aitoolplus-windows-x86_64.zip");
        assert!(portable_asset.download_url.contains("aitoolplus-windows-x86_64.zip"));

        // Installer mode check
        let installer_asset =
            best_asset_for_target(&info, true, "windows", "x86_64").expect("installer asset found");
        assert!(
            installer_asset.name == "aitoolplus-windows-x64-setup.exe"
                || installer_asset.name == "aitoolplus-setup.exe",
            "unexpected installer asset name: {}",
            installer_asset.name
        );
        assert!(installer_asset.download_url.contains(&installer_asset.name));
    }

    #[test]
    fn test_live_download_and_verify_portable_zip() {
        let info = match check_latest("0.0.1") {
            Ok(info) => info,
            Err(e) => {
                eprintln!("Skipping live test: {e}");
                return;
            }
        };

        let asset =
            best_asset_for_target(&info, false, "windows", "x86_64").expect("portable asset found");
        let mirror = UpdateMirror::GhProxy;
        let download_url = mirror.apply_url(&asset.download_url, "");
        println!("Testing live download from: {download_url}");

        let expected_sha = fetch_expected_sha256(&info, asset, &mirror, "").expect("expected sha fetched");
        println!("Expected SHA-256: {expected_sha}");
        assert_eq!(expected_sha.len(), 64);

        let temp_dir = tempfile::tempdir().unwrap();
        let target_zip = temp_dir.path().join(&asset.name);

        let downloaded_path = download_with_progress(&download_url, asset.size, &target_zip, |p| {
            if (p.percentage as u32) % 25 == 0 {
                println!("Download progress: {:.1}% ({}/{} bytes)", p.percentage, p.downloaded, p.total);
            }
            true
        }).expect("download succeeded");

        assert_eq!(downloaded_path, target_zip);
        assert!(target_zip.is_file());

        let sha_valid = verify_asset_sha256(&target_zip, &expected_sha).expect("sha verification succeeded");
        assert!(sha_valid, "Downloaded zip hash must match expected SHA-256!");
        println!("SHA-256 verification passed!");

        // Now test extraction logic
        let extract_dir = temp_dir.path().join("extracted");
        std::fs::create_dir_all(&extract_dir).unwrap();
        let file = std::fs::File::open(&target_zip).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        archive.extract(&extract_dir).unwrap();
        assert!(extract_dir.join("aitoolplus.exe").exists(), "Extracted zip contains aitoolplus.exe!");
        println!("Extraction verified: aitoolplus.exe present!");
    }

    #[test]
    fn test_env_var_version_override_and_best_asset() {
        unsafe {
            std::env::set_var("AITOOLPLUS_CURRENT_VERSION", "0.0.1");
            std::env::set_var("AITOOLPLUS_FORCE_PORTABLE", "1");
            std::env::remove_var("AITOOLPLUS_FORCE_INSTALLER");
        }

        let info = match check_latest("0.1.0") {
            Ok(info) => info,
            Err(e) => {
                eprintln!("Skipping live test: {e}");
                return;
            }
        };

        assert!(info.update_available);
        assert_eq!(info.current_version, "0.0.1");
        assert!(compare_versions(&info.latest_version, "0.0.1").is_gt());

        if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            let mac_asset = best_asset_for_target(&info, false, "macos", "aarch64")
                .expect("macos arm64 asset found");
            assert!(
                mac_asset.name.contains("arm64") || mac_asset.name.contains("aarch64"),
                "unexpected macOS arm64 asset name: {}",
                mac_asset.name
            );
        } else {
            let asset = best_asset(&info).expect("asset found");
            if cfg!(windows) {
                assert_eq!(asset.name, "aitoolplus-windows-x86_64.zip");
            }

            // Now test forcing installer mode
            unsafe {
                std::env::remove_var("AITOOLPLUS_FORCE_PORTABLE");
                std::env::set_var("AITOOLPLUS_FORCE_INSTALLER", "1");
            }
            let installer_asset = best_asset(&info).expect("installer asset found");
            if cfg!(windows) {
                assert!(
                    installer_asset.name == "aitoolplus-windows-x64-setup.exe"
                        || installer_asset.name == "aitoolplus-setup.exe",
                    "unexpected installer asset name: {}",
                    installer_asset.name
                );
            }
        }

        // Clean up environment variables
        unsafe {
            std::env::remove_var("AITOOLPLUS_CURRENT_VERSION");
            std::env::remove_var("AITOOLPLUS_FORCE_PORTABLE");
            std::env::remove_var("AITOOLPLUS_FORCE_INSTALLER");
        }
    }

    #[test]
    fn test_cross_platform_arch_asset_selection() {
        let info = UpdateInfo {
            current_version: "0.1.0".to_string(),
            latest_version: "0.2.0".to_string(),
            update_available: true,
            release_url: "https://example.com".to_string(),
            release_notes: String::new(),
            published_at: None,
            assets: vec![
                UpdateAsset {
                    name: "aitoolplus-setup.exe".to_string(),
                    download_url: "https://example.com/aitoolplus-setup.exe".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-windows-x86_64.zip".to_string(),
                    download_url: "https://example.com/aitoolplus-windows-x86_64.zip".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-macos-arm64.dmg".to_string(),
                    download_url: "https://example.com/aitoolplus-macos-arm64.dmg".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-amd64.deb".to_string(),
                    download_url: "https://example.com/aitoolplus-linux-amd64.deb".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-x86_64.tar.gz".to_string(),
                    download_url: "https://example.com/aitoolplus-linux-x86_64.tar.gz".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-arm64.deb".to_string(),
                    download_url: "https://example.com/aitoolplus-linux-arm64.deb".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-aarch64.tar.gz".to_string(),
                    download_url: "https://example.com/aitoolplus-linux-aarch64.tar.gz".to_string(),
                    size: 100,
                },
            ],
        };

        assert_eq!(
            best_asset_for_target(&info, false, "macos", "aarch64").unwrap().name,
            "aitoolplus-macos-arm64.dmg"
        );
        assert_eq!(
            best_asset_for_target(&info, false, "linux", "x86_64").unwrap().name,
            "aitoolplus-linux-x86_64.tar.gz"
        );
        assert_eq!(
            best_asset_for_target(&info, false, "linux", "aarch64").unwrap().name,
            "aitoolplus-linux-aarch64.tar.gz"
        );
        assert_eq!(
            best_asset_for_target(&info, true, "windows", "x86_64").unwrap().name,
            "aitoolplus-setup.exe"
        );
        assert_eq!(
            best_asset_for_target(&info, false, "windows", "x86_64").unwrap().name,
            "aitoolplus-windows-x86_64.zip"
        );

        let x64_setup_info = UpdateInfo {
            assets: vec![
                UpdateAsset {
                    name: "aitoolplus-windows-x64-setup.exe".to_string(),
                    download_url: "https://example.com/aitoolplus-windows-x64-setup.exe".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-windows-x86_64.zip".to_string(),
                    download_url: "https://example.com/aitoolplus-windows-x86_64.zip".to_string(),
                    size: 100,
                },
            ],
            ..info
        };
        assert_eq!(
            best_asset_for_target(&x64_setup_info, true, "windows", "x86_64").unwrap().name,
            "aitoolplus-windows-x64-setup.exe"
        );
    }

    #[test]
    fn test_is_installer_path_detects_inno_and_nsis() {
        let dir = tempfile::tempdir().unwrap();
        let inno_dir = dir.path().join("inno");
        let nsis_dir = dir.path().join("nsis");
        let portable_dir = dir.path().join("portable");
        std::fs::create_dir_all(&inno_dir).unwrap();
        std::fs::create_dir_all(&nsis_dir).unwrap();
        std::fs::create_dir_all(&portable_dir).unwrap();

        std::fs::write(inno_dir.join("unins000.exe"), b"").unwrap();
        std::fs::write(nsis_dir.join("uninstall.exe"), b"").unwrap();

        assert!(is_installer_path(&inno_dir.join("aitoolplus.exe")));
        assert!(is_installer_path(&nsis_dir.join("aitoolplus.exe")));
        assert!(!is_installer_path(&portable_dir.join("aitoolplus.exe")));

        assert!(is_installer_path(Path::new(
            r"C:\Users\u\AppData\Local\Programs\AI ToolPlus\aitoolplus.exe"
        )));
        assert!(is_installer_path(Path::new(
            r"C:\Program Files\AI ToolPlus\aitoolplus.exe"
        )));
        assert!(is_installer_path(Path::new(
            r"C:\Users\u\AppData\Local\Programs\AIToolPlus\aitoolplus.exe"
        )));
        assert!(!is_installer_path(Path::new(
            r"D:\portable\aitoolplus\aitoolplus.exe"
        )));
    }

    #[test]
    fn test_macos_app_bundle_detection() {
        assert_eq!(
            find_macos_app_bundle(Path::new("/Applications/AIToolPlus.app/Contents/MacOS/aitoolplus")),
            Some(PathBuf::from("/Applications/AIToolPlus.app"))
        );
        assert_eq!(
            find_macos_app_bundle(Path::new(
                "/Users/u/Applications/AI ToolPlus.app/Contents/MacOS/aitoolplus"
            )),
            Some(PathBuf::from("/Users/u/Applications/AI ToolPlus.app"))
        );
        assert_eq!(
            find_macos_app_bundle(Path::new(
                "/Volumes/AI ToolPlus/AIToolPlus.app/Contents/MacOS/aitoolplus"
            )),
            None
        );
        assert_eq!(find_macos_app_bundle(Path::new("/tmp/aitoolplus")), None);
    }

    #[test]
    fn test_linux_package_kind_asset_selection_deb_rpm_tar() {
        let info = UpdateInfo {
            current_version: "0.2.6".to_string(),
            latest_version: "0.2.7".to_string(),
            update_available: true,
            release_url: "https://example.com".to_string(),
            release_notes: String::new(),
            published_at: None,
            assets: vec![
                UpdateAsset {
                    name: "aitoolplus-windows-x64-setup.exe".to_string(),
                    download_url: "https://example.com/setup.exe".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-macos-arm64.dmg".to_string(),
                    download_url: "https://example.com/macos-arm64.dmg".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-amd64.deb".to_string(),
                    download_url: "https://example.com/linux-amd64.deb".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-arm64.deb".to_string(),
                    download_url: "https://example.com/linux-arm64.deb".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-x86_64.rpm".to_string(),
                    download_url: "https://example.com/linux-x86_64.rpm".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-aarch64.rpm".to_string(),
                    download_url: "https://example.com/linux-aarch64.rpm".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-x86_64.tar.gz".to_string(),
                    download_url: "https://example.com/linux-x86_64.tar.gz".to_string(),
                    size: 100,
                },
                UpdateAsset {
                    name: "aitoolplus-linux-aarch64.tar.gz".to_string(),
                    download_url: "https://example.com/linux-aarch64.tar.gz".to_string(),
                    size: 100,
                },
            ],
        };

        assert_eq!(
            best_asset_for_linux(&info, "x86_64", LinuxPackageKind::Deb).unwrap().name,
            "aitoolplus-linux-amd64.deb"
        );
        assert_eq!(
            best_asset_for_linux(&info, "aarch64", LinuxPackageKind::Deb).unwrap().name,
            "aitoolplus-linux-arm64.deb"
        );
        assert_eq!(
            best_asset_for_linux(&info, "x86_64", LinuxPackageKind::Rpm).unwrap().name,
            "aitoolplus-linux-x86_64.rpm"
        );
        assert_eq!(
            best_asset_for_linux(&info, "aarch64", LinuxPackageKind::Rpm).unwrap().name,
            "aitoolplus-linux-aarch64.rpm"
        );
        assert_eq!(
            best_asset_for_linux(&info, "x86_64", LinuxPackageKind::TarGz).unwrap().name,
            "aitoolplus-linux-x86_64.tar.gz"
        );
        assert_eq!(
            best_asset_for_linux(&info, "aarch64", LinuxPackageKind::TarGz).unwrap().name,
            "aitoolplus-linux-aarch64.tar.gz"
        );

        assert_eq!(parse_linux_package_kind_override("deb"), Some(LinuxPackageKind::Deb));
        assert_eq!(parse_linux_package_kind_override("RPM"), Some(LinuxPackageKind::Rpm));
        assert_eq!(parse_linux_package_kind_override("tar.gz"), Some(LinuxPackageKind::TarGz));

        // Intel macOS must not pick arm64 DMG or fall back to Windows .exe
        assert!(best_asset_for_target(&info, false, "macos", "x86_64").is_none());
    }

    #[test]
    fn test_build_macos_dmg_update_script() {
        let dmg = Path::new("/Users/u/.aitoolplus/updates/aitoolplus-macos-arm64.dmg");
        let app = Path::new("/Applications/AI ToolPlus.app");
        let script = build_macos_dmg_update_script(dmg, app, 4242).unwrap();

        assert!(script.contains("PID=4242"));
        assert!(script.contains("'/Users/u/.aitoolplus/updates/aitoolplus-macos-arm64.dmg'"));
        assert!(script.contains("'/Applications/AI ToolPlus.app'"));
        assert!(script.contains("run_update.log"));
        assert!(script.contains("hdiutil attach \"$DMG\" -nobrowse"));
        assert!(script.contains("ditto \"$SRC_APP\" \"$APP\""));
        assert!(script.contains("xattr -cr \"$APP\""));
        assert!(script.contains("mv \"$BACKUP\" \"$APP\""));
        assert!(script.contains("osascript -e"));
        assert!(script.contains("with administrator privileges"));
        assert!(script.contains("touch \"$APP\""));
        assert!(script.contains("open -a \"$APP\""));
        assert!(script.contains("open -n \"$APP\""));
        assert!(script.contains("nohup \"$APP/Contents/MacOS/aitoolplus\""));
    }

    #[test]
    fn test_build_linux_update_scripts_tar_deb_rpm() {
        let tar_script = build_linux_update_script(
            Path::new("/home/u/.aitoolplus/updates/aitoolplus-linux-x86_64.tar.gz"),
            Path::new("/home/u/.local/bin/aitoolplus"),
            1001,
        )
        .unwrap();
        assert!(tar_script.contains("PID=1001"));
        assert!(tar_script.contains("run_update.log"));
        assert!(tar_script.contains("mktemp -d /tmp/aitoolplus-tar.XXXXXX"));
        assert!(tar_script.contains("tar -xzf \"$SRC\" -C \"$TMP\""));
        assert!(tar_script.contains("mv -f \"$STAGED\" \"$DST_EXE\""));
        assert!(tar_script.contains("pkexec install -m 755"));
        assert!(tar_script.contains("setsid -f \"$DST_EXE\""));
        assert!(tar_script.contains("nohup \"$DST_EXE\" </dev/null"));

        let deb_script = build_linux_update_script(
            Path::new("/home/u/.aitoolplus/updates/aitoolplus-linux-amd64.deb"),
            Path::new("/usr/bin/aitoolplus"),
            1002,
        )
        .unwrap();
        assert!(deb_script.contains("PID=1002"));
        assert!(deb_script.contains("run_update.log"));
        assert!(deb_script.contains("TMP_PKG=\"/tmp/aitoolplus-update-$$.deb\""));
        assert!(deb_script.contains("chmod 644 \"$TMP_PKG\""));
        assert!(deb_script.contains("pkexec env DEBIAN_FRONTEND=noninteractive apt-get install -y --reinstall \"$TMP_PKG\""));
        assert!(deb_script.contains("pkexec dpkg -i \"$TMP_PKG\""));
        assert!(deb_script.contains("setsid -f \"$LAUNCH_EXE\""));
        assert!(deb_script.contains("nohup \"$LAUNCH_EXE\" </dev/null"));

        let rpm_script = build_linux_update_script(
            Path::new("/home/u/.aitoolplus/updates/aitoolplus-linux-x86_64.rpm"),
            Path::new("/usr/bin/aitoolplus"),
            1003,
        )
        .unwrap();
        assert!(rpm_script.contains("PID=1003"));
        assert!(rpm_script.contains("run_update.log"));
        assert!(rpm_script.contains("TMP_PKG=\"/tmp/aitoolplus-update-$$.rpm\""));
        assert!(rpm_script.contains("chmod 644 \"$TMP_PKG\""));
        assert!(rpm_script.contains("pkexec dnf install -y --setopt=localpkg_gpgcheck=0 \"$TMP_PKG\""));
        assert!(rpm_script.contains("pkexec zypper --non-interactive --no-gpg-checks install --allow-unsigned-rpm \"$TMP_PKG\""));
        assert!(rpm_script.contains("pkexec yum install -y --setopt=localpkg_gpgcheck=0 \"$TMP_PKG\""));
        assert!(rpm_script.contains("pkexec rpm -Uvh --replacepkgs \"$TMP_PKG\""));
        assert!(rpm_script.contains("setsid -f \"$LAUNCH_EXE\""));
        assert!(rpm_script.contains("nohup \"$LAUNCH_EXE\" </dev/null"));
    }

    #[test]
    fn test_is_loopback_url_and_candidate_ordering() {
        assert!(is_loopback_url("http://127.0.0.1:8080/latest.json"));
        assert!(is_loopback_url("http://localhost:3000/api"));
        assert!(is_loopback_url("http://[::1]:9000/latest"));
        assert!(!is_loopback_url("https://api.github.com/repos/821869798/aitoolplus/releases/latest"));
        assert!(!is_loopback_url("https://gh-proxy.com/https://github.com/821869798/aitoolplus/releases/latest/download/latest.json"));

        let ghproxy_candidates =
            build_check_candidates(DEFAULT_RELEASES_API, UpdateMirror::GhProxy, "");
        assert_eq!(
            ghproxy_candidates,
            vec![
                "https://gh-proxy.com/https://github.com/821869798/aitoolplus/releases/latest/download/latest.json",
                "https://gh-proxy.org/https://github.com/821869798/aitoolplus/releases/latest/download/latest.json",
                "https://github.com/821869798/aitoolplus/releases/latest/download/latest.json",
            ]
        );
        assert!(ghproxy_candidates.iter().all(|u| !u.contains("api.github.com")));

        let official_candidates =
            build_check_candidates(DEFAULT_RELEASES_API, UpdateMirror::Official, "");
        assert_eq!(
            official_candidates,
            vec![
                "https://github.com/821869798/aitoolplus/releases/latest/download/latest.json",
                "https://gh-proxy.com/https://github.com/821869798/aitoolplus/releases/latest/download/latest.json",
                "https://gh-proxy.org/https://github.com/821869798/aitoolplus/releases/latest/download/latest.json",
            ]
        );
        assert!(official_candidates.iter().all(|u| !u.contains("api.github.com")));

        // Legacy api.github.com override normalizes to static latest.json mirrors without calling REST API
        let legacy_candidates = build_check_candidates(
            "https://api.github.com/repos/821869798/aitoolplus/releases/latest",
            UpdateMirror::GhProxy,
            "",
        );
        assert_eq!(legacy_candidates, ghproxy_candidates);

        let custom_candidates = build_check_candidates(
            "https://example.com/custom-releases.json",
            UpdateMirror::GhProxy,
            "",
        );
        assert_eq!(custom_candidates, vec!["https://example.com/custom-releases.json"]);
    }

    #[test]
    fn test_is_auto_update_check_due() {
        let now = chrono::Utc::now();
        assert!(is_auto_update_check_due(None, now, 4));
        assert!(is_auto_update_check_due(Some(""), now, 4));
        assert!(is_auto_update_check_due(Some("not-a-timestamp"), now, 4));

        let two_hours_ago = (now - chrono::Duration::hours(2)).to_rfc3339();
        assert!(!is_auto_update_check_due(Some(&two_hours_ago), now, 4));

        let four_hours_ago = (now - chrono::Duration::hours(4)).to_rfc3339();
        assert!(is_auto_update_check_due(Some(&four_hours_ago), now, 4));
    }

    #[test]
    fn test_periodic_auto_update_loop_retries_then_detects_new_release_e2e() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let request_count = Arc::new(AtomicUsize::new(0));
        let serve_new_release = Arc::new(AtomicBool::new(false));
        let req_count_srv = request_count.clone();
        let new_rel_srv = serve_new_release.clone();

        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                }
                let n = req_count_srv.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 {
                    let body = "temporary failure";
                    let resp = format!(
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else {
                    let tag = if new_rel_srv.load(Ordering::SeqCst) {
                        "v9.9.9"
                    } else {
                        "v0.2.9"
                    };
                    let json = serde_json::json!({
                        "tag_name": tag,
                        "html_url": format!("https://example.com/releases/{tag}"),
                        "body": "Release notes",
                        "assets": []
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                        json.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                }
            }
        });

        struct MockPeriodicHost {
            api_url: String,
            enabled: bool,
            last_check: Option<String>,
            detected_version: Option<String>,
            serve_new_release: Arc<AtomicBool>,
            skipped_polls: usize,
            total_polls: usize,
        }

        impl AutoUpdateHost for MockPeriodicHost {
            async fn sleep(&mut self, duration: std::time::Duration) {
                tokio::time::sleep(duration).await;
            }

            async fn run_check(&mut self) -> AutoUpdateStep {
                if !self.enabled {
                    return AutoUpdateStep::Handled;
                }
                match check_latest_at(&self.api_url, "0.2.9") {
                    Ok(info) => {
                        self.last_check = Some(chrono::Utc::now().to_rfc3339());
                        if info.update_available {
                            self.detected_version = Some(info.latest_version);
                        } else {
                            // Publish v9.9.9 only after the initial check completes with v0.2.9.
                            self.serve_new_release.store(true, Ordering::SeqCst);
                        }
                        AutoUpdateStep::Handled
                    }
                    Err(_) => AutoUpdateStep::RetryableFailure,
                }
            }

            async fn should_poll(&mut self, check_interval: chrono::Duration) -> Option<bool> {
                if self.detected_version.is_some() || self.total_polls >= 40 {
                    return None;
                }
                self.total_polls += 1;
                let due = is_auto_update_check_due_duration(
                    self.last_check.as_deref(),
                    chrono::Utc::now(),
                    check_interval,
                );
                if !due {
                    self.skipped_polls += 1;
                }
                Some(due)
            }
        }

        let schedule = AutoUpdateSchedule {
            initial_delay: std::time::Duration::from_millis(2),
            retry_delays: vec![
                std::time::Duration::from_millis(5),
                std::time::Duration::from_millis(5),
            ],
            poll_interval: std::time::Duration::from_millis(12),
            check_interval: chrono::Duration::milliseconds(45),
        };

        let mut host = MockPeriodicHost {
            api_url: format!("http://{address}/api/latest"),
            enabled: true,
            last_check: None,
            detected_version: None,
            serve_new_release,
            skipped_polls: 0,
            total_polls: 0,
        };

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(drive_auto_update_loop(schedule, &mut host));
        server.join().unwrap();

        assert_eq!(request_count.load(Ordering::SeqCst), 3);
        assert!(host.skipped_polls >= 1, "expected at least one early poll skip before check_interval elapsed");
        assert_eq!(host.detected_version.as_deref(), Some("9.9.9"));
    }

    #[test]
    fn test_periodic_auto_update_loop_respects_disabled_flag() {
        struct DisabledHost {
            checks_executed: usize,
            polls_seen: usize,
        }

        impl AutoUpdateHost for DisabledHost {
            async fn sleep(&mut self, duration: std::time::Duration) {
                tokio::time::sleep(duration).await;
            }

            async fn run_check(&mut self) -> AutoUpdateStep {
                self.checks_executed += 1;
                AutoUpdateStep::Handled
            }

            async fn should_poll(&mut self, _check_interval: chrono::Duration) -> Option<bool> {
                self.polls_seen += 1;
                if self.polls_seen >= 2 {
                    None
                } else {
                    Some(false)
                }
            }
        }

        let schedule = AutoUpdateSchedule {
            initial_delay: std::time::Duration::from_millis(1),
            retry_delays: vec![std::time::Duration::from_millis(1)],
            poll_interval: std::time::Duration::from_millis(1),
            check_interval: chrono::Duration::hours(4),
        };
        let mut host = DisabledHost {
            checks_executed: 0,
            polls_seen: 0,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(drive_auto_update_loop(schedule, &mut host));

        assert_eq!(host.checks_executed, 1);
        assert_eq!(host.polls_seen, 2);
    }

    #[test]
    fn test_update_mirror_ordered_routes_priority_and_dedup() {
        let orig = "https://github.com/821869798/aitoolplus/releases/latest/download/latest.json";

        let mirror_routes = UpdateMirror::GhProxy.ordered_routes(orig, "");
        assert_eq!(
            mirror_routes.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(),
            vec!["gh-proxy.com", "gh-proxy.org", "GitHub"]
        );
        assert_eq!(mirror_routes[2].1, orig);

        let official_routes = UpdateMirror::Official.ordered_routes(orig, "");
        assert_eq!(
            official_routes.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(),
            vec!["GitHub", "gh-proxy.com", "gh-proxy.org"]
        );
        assert_eq!(official_routes[0].1, orig);

        // Already-proxied input must be normalized without double prefixing.
        let already_proxied = format!("https://gh-proxy.com/{orig}");
        let normalized = UpdateMirror::GhProxy.ordered_routes(&already_proxied, "");
        assert_eq!(normalized[0].1, already_proxied);
        assert_eq!(normalized[2].1, orig);

        // Custom HTTPS mirror prefix is placed before default mirrors in GhProxy mode
        // and after GitHub in Official mode.
        let custom = "https://mirror.example.com/";
        let custom_mirror = UpdateMirror::GhProxy.ordered_routes(orig, custom);
        assert_eq!(custom_mirror[0].0, "mirror.example.com");
        assert_eq!(custom_mirror[0].1, format!("https://mirror.example.com/{orig}"));
        let custom_official = UpdateMirror::Official.ordered_routes(orig, custom);
        assert_eq!(custom_official[0].0, "GitHub");
        assert_eq!(custom_official[1].0, "mirror.example.com");

        // Serde backward compatibility alias "mirror" maps to GhProxy.
        let parsed: UpdateMirror = serde_json::from_str("\"mirror\"").unwrap();
        assert_eq!(parsed, UpdateMirror::GhProxy);
        assert_eq!(serde_json::to_string(&UpdateMirror::GhProxy).unwrap(), "\"ghproxy\"");
        assert_eq!(serde_json::to_string(&UpdateMirror::Official).unwrap(), "\"official\"");
    }

    #[test]
    fn test_live_gh_proxy_com_and_org_mirror_checks() {
        match check_latest_with_mirror("0.0.1", UpdateMirror::GhProxy, "") {
            Ok(info) => {
                assert!(info.update_available);
                assert!(best_asset_for_target(&info, true, "windows", "x86_64").is_some());
                assert!(best_asset_for_target(&info, false, "macos", "aarch64").is_some());
                assert!(best_asset_for_target(&info, false, "linux", "x86_64").is_some());
            }
            Err(e) => {
                eprintln!("Skipping live gh-proxy.com test due to network error: {e}");
            }
        }

        let org_url = "https://gh-proxy.org/https://github.com/821869798/aitoolplus/releases/latest/download/latest.json";
        match check_latest_at(org_url, "0.0.1") {
            Ok(info) => {
                assert!(info.update_available);
                assert!(!info.assets.is_empty());
            }
            Err(e) => {
                eprintln!("Skipping live gh-proxy.org test due to network error: {e}");
            }
        }
    }
}




//! Ed25519-signed `nsh-updater` integration with seamless fallback to the
//! legacy unsigned `latest.json` feed for pre-`nsh-updater` releases.

use std::path::Path;

use aitoolplus_core::updater::{self, UpdateAsset, UpdateInfo, UpdateMirror};

pub const APP_ID: &str = "com.unifan.aitoolplus";
pub const GITHUB_NSH_MANIFEST_URL: &str =
    "https://github.com/821869798/aitoolplus/releases/latest/download/nsh-latest.json";
pub const PUBLIC_KEY: &str = "SYiS1VKJddL0v4v59ftcBRLTkkXwexFQ/29reBR0qoQ=";

const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
const MAX_SIG_BYTES: usize = 16 * 1024;
const MIRROR_GH_PROXY_COM: &str = "https://gh-proxy.com/";
const MIRROR_GH_PROXY_ORG: &str = "https://gh-proxy.org/";

#[derive(Debug, Clone)]
pub struct NshSignedAsset {
    pub version: String,
    pub url: String,
    pub canonical_url: String,
    pub sha256: String,
    pub size: Option<u64>,
    pub filename: String,
}

#[derive(Debug, Clone)]
pub struct CheckedUpdate {
    pub info: UpdateInfo,
    pub nsh_signed: Option<NshSignedAsset>,
    pub source: Option<String>,
}

/// Match Inno Setup uninstaller files (`unins000.exe`, `.dat`, `.msg`) that
/// `nsh-updater` preserves when swapping entries in an app directory.
fn is_inno_uninstaller_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some((stem, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    matches!(ext, "exe" | "dat" | "msg")
        && stem.len() == 8
        && stem.starts_with("unins")
        && stem[5..].bytes().all(|b| b.is_ascii_digit())
}

/// Ensure a Windows directory contains only the app executable, Inno Setup
/// uninstaller files, or `.nsh-updater-*` leftovers so directory-level entry
/// swapping can never disturb unrelated user files (e.g. a portable exe in
/// `Downloads` or `Desktop`).
#[cfg(any(target_os = "windows", test))]
fn is_dedicated_windows_dir(root: &Path, exe_name: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    let mut saw_any = false;
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        saw_any = true;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let allowed = name.eq_ignore_ascii_case(exe_name)
            || name.eq_ignore_ascii_case("app.ico")
            || is_inno_uninstaller_file(&name)
            || name.starts_with(".nsh-updater-");
        if !allowed {
            return false;
        }
    }
    saw_any
}

/// Ensure a Linux directory is an app-exclusive directory rather than a shared
/// bin/user directory (`/usr/bin`, `~/.local/bin`, `Downloads`, etc.).
#[cfg(any(target_os = "linux", test))]
fn is_dedicated_linux_dir(root: &Path, exe_name: &str) -> bool {
    if let Some(dir_name) = root.file_name().and_then(|n| n.to_str())
        && matches!(
            dir_name,
            "bin" | "sbin" | "usr" | "local" | "Desktop" | "Downloads"
        )
    {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    let mut saw_any = false;
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        saw_any = true;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != exe_name && !name.starts_with(".nsh-updater-") {
            return false;
        }
    }
    saw_any
}

/// Resolve the running desktop installation handle for `nsh-updater`.
/// Returns `None` in debug builds, non-desktop targets, Scoop installs, or
/// non-exclusive directories (e.g. portable exe in `Downloads` or `/usr/bin`).
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub fn current_installation() -> Option<nsh_updater::install::Installation> {
    if cfg!(debug_assertions) || updater::is_scoop_install() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let root = if cfg!(target_os = "macos") {
        let bundle = exe.parent()?.parent()?.parent()?;
        if bundle.extension().is_some_and(|e| e == "app") {
            bundle
        } else {
            return None;
        }
    } else {
        let parent = exe.parent()?;
        let exe_name = exe.file_name()?.to_str()?;
        #[cfg(target_os = "windows")]
        if !is_dedicated_windows_dir(parent, exe_name) {
            return None;
        }
        #[cfg(target_os = "linux")]
        if !is_dedicated_linux_dir(parent, exe_name) {
            return None;
        }
        parent
    };
    nsh_updater::install::Installation::directory(root, &exe)
}

pub fn cleanup_leftovers() {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    if let Some(inst) = current_installation() {
        inst.remove_leftovers();
    }
}

pub fn can_install_via_nsh() -> bool {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        current_installation().is_some_and(|inst| inst.can_install())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

/// Return ordered `(route_label, url)` candidates for `nsh-latest.json`.
pub fn ordered_manifest_routes(
    mirror: UpdateMirror,
    custom_prefix: &str,
) -> Vec<(String, String)> {
    mirror.ordered_routes(GITHUB_NSH_MANIFEST_URL, custom_prefix)
}

/// Return ordered candidate URLs for `nsh-latest.json` according to mirror preference.
#[cfg_attr(not(test), allow(dead_code))]
pub fn ordered_manifest_urls(mirror: UpdateMirror, custom_prefix: &str) -> Vec<String> {
    ordered_manifest_routes(mirror, custom_prefix)
        .into_iter()
        .map(|(_, url)| url)
        .collect()
}

fn strip_known_mirror_prefix(url: &str, custom_prefix: &str) -> String {
    let trimmed = url.trim();
    let custom = custom_prefix.trim().trim_end_matches('/');
    if custom.starts_with("https://") {
        let with_slash = format!("{custom}/");
        if let Some(rest) = trimmed.strip_prefix(&with_slash) {
            return rest.to_owned();
        }
    }
    for prefix in [MIRROR_GH_PROXY_COM, MIRROR_GH_PROXY_ORG] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    trimmed.to_owned()
}

fn filename_from_url(url: &str, fallback: &str) -> String {
    url.split('?')
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

fn updater_config(manifest_url: &str, version: &str) -> nsh_updater::Config {
    let mut cfg = nsh_updater::Config::default();
    cfg.id = APP_ID.to_owned();
    cfg.version = version.to_owned();
    cfg.name = Some("AI ToolPlus".to_owned());
    cfg.url = Some(manifest_url.to_owned());
    cfg.public_key = Some(PUBLIC_KEY.to_owned());
    cfg
}

/// Check `nsh-latest.json` + `.sig` with Ed25519 signature verification first.
///
/// - If a signed manifest is fetched and fails verification, **do not** silently
///   downgrade to the unsigned legacy `latest.json` feed.
/// - If all candidates return HTTP 404 (e.g. latest release predates `nsh-latest.json`),
///   transparently fall back to the legacy `latest.json` updater.
pub fn check_latest_with_nsh_or_fallback(
    current_version: &str,
    mirror: UpdateMirror,
    custom_prefix: &str,
) -> Result<CheckedUpdate, String> {
    // Non-nsh installations (read-only `/usr/bin`, Program Files, portable exe in
    // Downloads, Scoop, or debug builds) must receive their native elevated/single-file
    // asset from `latest.json` instead of a `-nsh` archive.
    if !can_install_via_nsh() {
        let (info, source) =
            updater::check_latest_with_mirror_and_source(current_version, mirror, custom_prefix)?;
        return Ok(CheckedUpdate {
            info,
            nsh_signed: None,
            source: Some(source),
        });
    }

    let version = std::env::var("AITOOLPLUS_CURRENT_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| current_version.trim().trim_start_matches('v').to_owned());

    let mut saw_404 = false;
    let mut saw_sig_or_manifest_err: Option<String> = None;
    let mut last_err: Option<String> = None;

    for (route_label, manifest_url) in ordered_manifest_routes(mirror, custom_prefix) {
        let manifest_bytes = match updater::fetch_url_bytes(&manifest_url, MAX_MANIFEST_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                saw_404 = true;
                continue;
            }
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };

        let sig_url = format!("{manifest_url}.sig");
        let sig_bytes = match updater::fetch_url_bytes(&sig_url, MAX_SIG_BYTES) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                saw_404 = true;
                continue;
            }
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };

        let cfg = updater_config(&manifest_url, &version);
        let platform = nsh_updater::platform();
        match cfg.check(&manifest_bytes, Some(&sig_bytes), &platform) {
            Ok(Some(avail)) => {
                let Some(sha256) = avail.sha256.filter(|s| !s.trim().is_empty()) else {
                    let msg = "signed update manifest missing sha256 digest".to_owned();
                    saw_sig_or_manifest_err = Some(msg.clone());
                    last_err = Some(msg);
                    continue;
                };
                let canonical_url = strip_known_mirror_prefix(&avail.url, custom_prefix);
                let filename = filename_from_url(
                    &canonical_url,
                    &format!("aitoolplus-{}-{platform}.tar.gz", avail.version),
                );
                let release_url = format!(
                    "https://github.com/821869798/aitoolplus/releases/tag/v{}",
                    avail.version
                );
                let info = UpdateInfo {
                    current_version: version,
                    latest_version: avail.version.clone(),
                    update_available: true,
                    release_url,
                    release_notes: avail.notes.unwrap_or_default(),
                    published_at: None,
                    assets: vec![UpdateAsset {
                        name: filename.clone(),
                        download_url: canonical_url.clone(),
                        size: avail.size.unwrap_or(0),
                    }],
                };
                return Ok(CheckedUpdate {
                    info,
                    nsh_signed: Some(NshSignedAsset {
                        version: avail.version,
                        url: avail.url,
                        canonical_url,
                        sha256,
                        size: avail.size,
                        filename,
                    }),
                    source: Some(route_label),
                });
            }
            Ok(None) => {
                return Ok(CheckedUpdate {
                    info: UpdateInfo {
                        current_version: version.clone(),
                        latest_version: version,
                        update_available: false,
                        release_url: "https://github.com/821869798/aitoolplus/releases".to_owned(),
                        release_notes: String::new(),
                        published_at: None,
                        assets: Vec::new(),
                    },
                    nsh_signed: None,
                    source: Some(route_label),
                });
            }
            Err(e) => {
                let msg = format!("manifest verification failed: {e}");
                saw_sig_or_manifest_err = Some(msg.clone());
                last_err = Some(msg);
            }
        }
    }

    if let Some(err) = saw_sig_or_manifest_err {
        return Err(err);
    }
    if saw_404 {
        let (info, source) =
            updater::check_latest_with_mirror_and_source(current_version, mirror, custom_prefix)?;
        return Ok(CheckedUpdate {
            info,
            nsh_signed: None,
            source: Some(source),
        });
    }
    Err(last_err.unwrap_or_else(|| "update check failed".to_owned()))
}

/// Replace the running app bundle/directory atomically using `nsh-updater`.
pub fn install_nsh_archive(archive_path: &Path) -> Result<(), String> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let inst = current_installation()
            .ok_or_else(|| "in-app replacement is unavailable for this installation".to_owned())?;
        nsh_core::restart::remember_program();
        let _program = inst.install(archive_path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(archive_path);
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = archive_path;
        Err("unsupported platform".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    #[test]
    fn embedded_public_key_is_valid_ed25519() {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(PUBLIC_KEY.trim())
            .expect("PUBLIC_KEY must be valid base64");
        assert_eq!(decoded.len(), 32, "Ed25519 public key must be 32 bytes");
        let cfg = updater_config(GITHUB_NSH_MANIFEST_URL, "0.3.0");
        cfg.validate().expect("updater config must be valid");
    }

    #[test]
    fn signed_manifest_verifies_and_resolves_mirror_relative_urls() {
        // Public RFC 8032 Ed25519 test vector #1 (NOT a production key).
        let seed_hex = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
        let pub_hex = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let from_hex = |s: &str| -> Vec<u8> {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect()
        };
        let b64 = base64::engine::general_purpose::STANDARD;
        let secret_b64 = b64.encode(from_hex(seed_hex));
        let public_b64 = b64.encode(from_hex(pub_hex));

        let manifest_url = format!("{MIRROR_GH_PROXY_COM}{GITHUB_NSH_MANIFEST_URL}");
        let manifest = serde_json::json!({
            "id": APP_ID,
            "version": "9.9.9",
            "notes": "Test release",
            "platforms": {
                "windows-x86_64": {
                    "url": "aitoolplus-windows-x86_64-nsh.zip",
                    "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size": 1234
                },
                "macos-aarch64": {
                    "url": "aitoolplus-macos-arm64.app.tar.gz",
                    "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    "size": 5678
                }
            }
        });
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let sig = nsh_updater::sign(&secret_b64, &manifest_bytes).expect("sign must succeed");

        let mut cfg = nsh_updater::Config::default();
        cfg.id = APP_ID.to_owned();
        cfg.version = "0.3.0".to_owned();
        cfg.url = Some(manifest_url.clone());
        cfg.public_key = Some(public_b64);

        let avail = cfg
            .check(&manifest_bytes, Some(sig.as_bytes()), "macos-aarch64")
            .expect("valid signature must verify")
            .expect("9.9.9 > 0.3.0 must be available");
        assert_eq!(
            avail.url,
            "https://gh-proxy.com/https://github.com/821869798/aitoolplus/releases/latest/download/aitoolplus-macos-arm64.app.tar.gz"
        );
        assert_eq!(
            strip_known_mirror_prefix(&avail.url, ""),
            "https://github.com/821869798/aitoolplus/releases/latest/download/aitoolplus-macos-arm64.app.tar.gz"
        );
        assert_eq!(
            avail.sha256.as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );

        // Tampering a single byte must fail verification.
        let mut tampered = manifest_bytes.clone();
        if let Some(pos) = tampered.iter().position(|&b| b == b'9') {
            tampered[pos] = b'8';
        }
        assert!(
            cfg.check(&tampered, Some(sig.as_bytes()), "macos-aarch64")
                .is_err(),
            "tampered manifest must be rejected"
        );
    }

    #[test]
    fn dedicated_windows_dir_accepts_inno_and_rejects_shared_downloads() {
        let base = std::env::temp_dir().join(format!(
            "aitoolplus-nsh-win-guard-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let inno_dir = base.join("AI ToolPlus");
        std::fs::create_dir_all(&inno_dir).unwrap();
        std::fs::write(inno_dir.join("aitoolplus.exe"), b"").unwrap();
        std::fs::write(inno_dir.join("app.ico"), b"").unwrap();
        std::fs::write(inno_dir.join("unins000.exe"), b"").unwrap();
        std::fs::write(inno_dir.join("unins000.dat"), b"").unwrap();
        std::fs::write(inno_dir.join(".nsh-updater-old-1-aitoolplus.exe"), b"").unwrap();
        assert!(is_dedicated_windows_dir(&inno_dir, "aitoolplus.exe"));

        let shared_dir = base.join("Downloads");
        std::fs::create_dir_all(&shared_dir).unwrap();
        std::fs::write(shared_dir.join("aitoolplus.exe"), b"").unwrap();
        std::fs::write(shared_dir.join("important.pdf"), b"").unwrap();
        assert!(!is_dedicated_windows_dir(&shared_dir, "aitoolplus.exe"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn dedicated_linux_dir_accepts_app_dir_and_rejects_local_bin() {
        let base = std::env::temp_dir().join(format!(
            "aitoolplus-nsh-linux-guard-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let app_dir = base.join("aitoolplus");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::write(app_dir.join("aitoolplus"), b"").unwrap();
        assert!(is_dedicated_linux_dir(&app_dir, "aitoolplus"));

        let bin_dir = base.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        std::fs::write(bin_dir.join("aitoolplus"), b"").unwrap();
        assert!(!is_dedicated_linux_dir(&bin_dir, "aitoolplus"));

        let _ = std::fs::remove_dir_all(&base);
    }
}

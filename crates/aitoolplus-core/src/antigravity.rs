//! Antigravity (Google / Gemini Code Assist) account management.
//!
//! Provides account authentication, token refresh, quota monitoring,
//! and seamless credential switching for Antigravity.
//!
//! STRICT CONSTRAINT: Zero reverse proxy, zero proxy server, zero proxy pool.
//! Pure client-side account management, quota inspection, and credential switching.

use std::path::{Path, PathBuf};
use std::time::Duration;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

// Google OAuth configuration
pub const CLIENT_ID: &str = "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";
pub const CLIENT_SECRET: &str = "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";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";

pub const NATIVE_USER_AGENT: &str = "vscode/1.96.2 (Antigravity/4.3.0)";
pub const OFFICIAL_HUB_VERSION: &str = "2.23.1";
pub const OFFICIAL_HUB_CL: &str = "998881661";

/// Returns the official Antigravity Hub User-Agent matching Antigravity-Manager v4.9.8:
/// `antigravity/hub/2.23.1 (aidev_client; os_type={os}; arch={arch}; cl=998881661)`
pub fn official_hub_user_agent() -> &'static str {
    static HUB_UA: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let os_type = match std::env::consts::OS {
            "windows" => "windows",
            "macos" => "darwin",
            "linux" => "linux",
            other => other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => other,
        };
        format!(
            "antigravity/hub/{} (aidev_client; os_type={}; arch={}; cl={})",
            OFFICIAL_HUB_VERSION, os_type, arch, OFFICIAL_HUB_CL
        )
    });
    HUB_UA.as_str()
}

// Quota API endpoints (fallback order: Daily → Sandbox, matching Antigravity-Manager v5.0.4)
// Prod (`cloudcode-pa.googleapis.com`) is excluded from quota reads because its values diverge from Daily/Sandbox.
pub const QUOTA_MODELS_ENDPOINTS: [&str; 2] = [
    "https://daily-cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels",
    "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:fetchAvailableModels",
];

// Quota Summary API endpoints (weekly + 5h grouped quota, fallback order: Daily → Sandbox)
pub const QUOTA_SUMMARY_ENDPOINTS: [&str; 2] = [
    "https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
    "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:retrieveUserQuotaSummary",
];

pub const LOAD_PROJECT_ENDPOINTS: [&str; 3] = [
    "https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
    "https://daily-cloudcode-pa.sandbox.googleapis.com/v1internal:loadCodeAssist",
    "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
];

static AGENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build()
});

/// A single model quota item.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelQuotaInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub percentage: i32, // 0 - 100
    pub reset_time: String,
    #[serde(default)]
    pub supports_thinking: bool,
    #[serde(default)]
    pub recommended: bool,
}

/// Grouped quota item (5h or weekly bucket).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QuotaGroupInfo {
    pub display_name: String,
    pub window: String, // "5h" or "weekly"
    pub remaining_fraction: f64, // 0.0 - 1.0
    pub reset_time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_id: Option<String>,
}

/// Overall quota data for an Antigravity account.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AntigravityQuota {
    pub models: Vec<ModelQuotaInfo>,
    #[serde(default)]
    pub quota_groups: Vec<QuotaGroupInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_5h: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_weekly: Option<f64>,
    pub last_updated: i64,
    #[serde(default)]
    pub is_forbidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forbidden_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_models: Vec<String>,
}

impl Default for AntigravityQuota {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            quota_groups: Vec::new(),
            window_5h: None,
            window_weekly: None,
            last_updated: Utc::now().timestamp(),
            is_forbidden: false,
            forbidden_reason: None,
            subscription_tier: None,
            raw_tier: None,
            disabled_models: Vec::new(),
        }
    }
}

/// Model capability flags derived from active models and quota groups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AntigravityModelCapabilities {
    pub has_flagship: bool,
    pub flagship_label: Option<String>,
    pub has_claude_55: bool,
    pub has_claude_46: bool,
    pub has_gpt: bool,
}

/// Device fingerprint profile for Antigravity isolation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct DeviceProfile {
    pub machine_id: String,
    pub mac_machine_id: String,
    pub dev_device_id: String,
    pub sqm_id: String,
}

impl DeviceProfile {
    pub fn generate_random() -> Self {
        let u1 = uuid::Uuid::new_v4();
        let u2 = uuid::Uuid::new_v4();
        let u3 = uuid::Uuid::new_v4();
        let u4 = uuid::Uuid::new_v4();
        Self {
            machine_id: format!("auth0|user_{}", u1.simple()),
            mac_machine_id: u2.to_string(),
            dev_device_id: u3.to_string(),
            sqm_id: format!("{{{}}}", u4.to_string().to_uppercase()),
        }
    }
}

/// An Antigravity / Google account.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AntigravityAccount {
    pub id: String,
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
    pub expiry_timestamp: i64, // in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>, // "FREE", "PRO", "ULTRA", "ENTERPRISE"
    pub is_active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota: Option<AntigravityQuota>,
    pub created_at: i64,
    pub last_used: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_label: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_profile: Option<DeviceProfile>,
}

impl AntigravityAccount {
    pub fn new(id: String, email: String, access_token: String, refresh_token: String, expiry_timestamp: i64) -> Self {
        let now = Utc::now().timestamp();
        Self {
            id,
            email,
            name: None,
            picture: None,
            access_token,
            refresh_token,
            expiry_timestamp,
            project_id: None,
            tier: None,
            is_active: false,
            quota: None,
            created_at: now,
            last_used: now,
            custom_label: None,
            disabled: false,
            disabled_reason: None,
            device_profile: None,
        }
    }

    /// Check if token is expired or will expire within 5 minutes.
    pub fn is_token_expiring(&self) -> bool {
        let now = Utc::now().timestamp();
        self.expiry_timestamp <= now + 300
    }

    /// Resolve account subscription tier ("ULTRA", "PRO", "PLUS", "ENTERPRISE", or "FREE").
    /// Strictly uses authoritative `tier` / `quota.subscription_tier` normalized via `normalize_subscription_tier`.
    /// Never infers tier from `quota.models` (fetchAvailableModels returns all 33 models for FREE accounts too).
    pub fn get_tier(&self) -> &str {
        if let Some(t) = &self.tier {
            let s = t.trim();
            if !s.is_empty() {
                return match normalize_subscription_tier(s).as_str() {
                    "ULTRA" => "ULTRA",
                    "PRO" => "PRO",
                    "PLUS" => "PLUS",
                    "ENTERPRISE" => "ENTERPRISE",
                    _ => "FREE",
                };
            }
        }
        if let Some(q) = &self.quota {
            if let Some(t) = &q.subscription_tier {
                let s = t.trim();
                if !s.is_empty() {
                    return match normalize_subscription_tier(s).as_str() {
                        "ULTRA" => "ULTRA",
                        "PRO" => "PRO",
                        "PLUS" => "PLUS",
                        "ENTERPRISE" => "ENTERPRISE",
                        _ => "FREE",
                    };
                }
            }
        }
        "FREE"
    }

    /// Derive model capability flags from active models and dedicated quota groups.
    pub fn model_capabilities(&self) -> AntigravityModelCapabilities {
        let mut caps = AntigravityModelCapabilities::default();
        let Some(q) = &self.quota else {
            return caps;
        };

        let mut active_codenames: Vec<String> = Vec::new();
        for m in &q.models {
            let nl = m.name.trim().to_lowercase();
            if nl.contains("-disabled") || nl.ends_with("_disabled") || nl.contains("-sonar") {
                continue;
            }
            if let Some(code) = extract_gemini4_codename(&nl) {
                if code != "hydrogen" && !active_codenames.iter().any(|c| c == &code) {
                    active_codenames.push(code);
                }
            }
            if nl.contains("claude") && (nl.contains("5-5") || nl.contains("5.5")) {
                caps.has_claude_55 = true;
            }
            if nl.contains("claude") && (nl.contains("4-6") || nl.contains("4.6")) {
                caps.has_claude_46 = true;
            }
            if nl.starts_with("gpt") {
                caps.has_gpt = true;
            }
        }

        let mut dedicated_group_codes: Vec<String> = Vec::new();
        for g in &q.quota_groups {
            let d = g.display_name.to_lowercase();
            let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
            if let Some(code) = extract_group_g4_codename_with_known(&d, &bid, &active_codenames) {
                if code != "hydrogen" && !dedicated_group_codes.iter().any(|c| c == &code) {
                    dedicated_group_codes.push(code);
                }
            }
        }

        let tier = self.get_tier();
        let is_high_tier_empty_fallback =
            (tier == "ULTRA" || tier == "ENTERPRISE") && q.models.is_empty();
        caps.has_flagship = !active_codenames.is_empty()
            || !dedicated_group_codes.is_empty()
            || is_high_tier_empty_fallback;

        if caps.has_flagship {
            let preferred_code = active_codenames
                .iter()
                .find(|c| c.as_str() == "neon")
                .or_else(|| active_codenames.iter().find(|c| c.as_str() == "argon"))
                .or_else(|| active_codenames.first())
                .or_else(|| dedicated_group_codes.iter().find(|c| c.as_str() == "neon"))
                .or_else(|| dedicated_group_codes.iter().find(|c| c.as_str() == "argon"))
                .or_else(|| dedicated_group_codes.first());
            caps.flagship_label = Some(
                preferred_code
                    .map(|c| capitalize_word(c))
                    .unwrap_or_else(|| "Neon".to_string()),
            );
        }

        caps
    }

    /// Check whether this account has active Argon or Neon model access (or a dedicated Argon/Neon quota group).
    pub fn has_argon_or_neon(&self) -> bool {
        let Some(q) = &self.quota else {
            return false;
        };
        let has_in_models = q.models.iter().any(|m| {
            let nl = m.name.trim().to_lowercase();
            if nl.contains("-disabled") || nl.ends_with("_disabled") {
                return false;
            }
            matches!(
                extract_gemini4_codename(&nl).as_deref(),
                Some("argon" | "neon")
            ) || nl.contains("argon")
                || nl.contains("neon")
        });
        if has_in_models {
            return true;
        }
        q.quota_groups.iter().any(|g| {
            let d = g.display_name.to_lowercase();
            let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
            d.contains("argon") || d.contains("neon") || bid.contains("argon") || bid.contains("neon")
        })
    }

    /// Detect AI Plus ("假 Pro"): when `tier` is `PRO`, having active Argon or Neon model access
    /// is treated as true `PRO`; otherwise (once quota/disabled models are fetched) it is classified as `PLUS`.
    pub fn is_ai_plus(&self) -> bool {
        let tier = self.get_tier();
        if tier == "PLUS" {
            return true;
        }
        if tier != "PRO" {
            return false;
        }
        let Some(q) = &self.quota else {
            return false;
        };
        if q.is_forbidden || (q.models.is_empty() && q.disabled_models.is_empty()) {
            return false;
        }
        !self.has_argon_or_neon()
    }

    /// Effective subscription tier for UI display & persistence ("PLUS" when AI Plus is detected).
    pub fn get_effective_tier(&self) -> &str {
        if self.is_ai_plus() {
            "PLUS"
        } else {
            self.get_tier()
        }
    }

    /// Normalize and synchronize `self.tier` and `self.quota.subscription_tier` in-place.
    pub fn ensure_subscription_tier(&mut self) {
        let resolved = self.get_effective_tier().to_string();
        self.tier = Some(resolved.clone());
        if let Some(q) = &mut self.quota {
            q.subscription_tier = Some(resolved);
        }
    }
}

/// Active account status across the three Antigravity clients:
/// - `classic`: Antigravity native desktop app (APP / 经典款)
/// - `ide`: Antigravity IDE (VS Code fork)
/// - `agy`: Antigravity CLI (`agy`)
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveClientsStatus {
    pub classic_account_id: Option<String>,
    pub ide_account_id: Option<String>,
    pub agy_account_id: Option<String>,
}

impl ActiveClientsStatus {
    pub fn is_classic(&self, account_id: &str) -> bool {
        self.classic_account_id.as_deref() == Some(account_id)
    }

    pub fn is_ide(&self, account_id: &str) -> bool {
        self.ide_account_id.as_deref() == Some(account_id)
    }

    pub fn is_agy(&self, account_id: &str) -> bool {
        self.agy_account_id.as_deref() == Some(account_id)
    }

    pub fn is_any_active(&self, account_id: &str) -> bool {
        self.is_classic(account_id) || self.is_ide(account_id) || self.is_agy(account_id)
    }
}

/// Persistent store of Antigravity accounts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AntigravityStore {
    pub accounts: Vec<AntigravityAccount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_target_ide: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_classic_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_ide_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_agy_account_id: Option<String>,
}

impl AntigravityStore {
    pub fn get_account(&self, id: &str) -> Option<&AntigravityAccount> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn get_account_mut(&mut self, id: &str) -> Option<&mut AntigravityAccount> {
        self.accounts.iter_mut().find(|a| a.id == id)
    }

    pub fn get_active_account(&self) -> Option<&AntigravityAccount> {
        self.accounts.iter().find(|a| a.is_active)
    }

    pub fn remove_account(&mut self, id: &str) -> bool {
        let initial_len = self.accounts.len();
        self.accounts.retain(|a| a.id != id);
        if self.active_account_id.as_deref() == Some(id) {
            self.active_account_id = self.accounts.first().map(|a| a.id.clone());
        }
        if self.current_classic_account_id.as_deref() == Some(id) {
            self.current_classic_account_id = None;
        }
        if self.current_ide_account_id.as_deref() == Some(id) {
            self.current_ide_account_id = None;
        }
        if self.current_agy_account_id.as_deref() == Some(id) {
            self.current_agy_account_id = None;
        }
        self.accounts.len() < initial_len
    }
}

// ---------------------------------------------------------------------------
// Network / API Helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: i64,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    id_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GoogleUserInfo {
    pub email: String,
    pub name: Option<String>,
    pub picture: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QuotaModelResponse {
    #[serde(default)]
    models: std::collections::HashMap<String, ModelInfoJson>,
    #[serde(rename = "agentModelSorts", default)]
    agent_model_sorts: Vec<AgentModelSortJson>,
    #[serde(rename = "imageGenerationModelIds", default)]
    image_generation_model_ids: Vec<String>,
    #[serde(rename = "tieredModelIds", default)]
    tiered_model_ids: Option<std::collections::HashMap<String, Vec<String>>>,
}

#[derive(Debug, Deserialize)]
struct AgentModelSortJson {
    #[serde(default)]
    groups: Vec<AgentModelSortGroupJson>,
}

#[derive(Debug, Deserialize)]
struct AgentModelSortGroupJson {
    #[serde(rename = "modelIds", default)]
    model_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModelInfoJson {
    #[serde(rename = "quotaInfo")]
    quota_info: Option<QuotaInfoJson>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    #[serde(rename = "supportsThinking")]
    supports_thinking: Option<bool>,
    recommended: Option<bool>,
    #[serde(default)]
    disabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct QuotaInfoJson {
    #[serde(rename = "remainingFraction")]
    remaining_fraction: Option<f64>,
    #[serde(rename = "resetTime")]
    reset_time: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QuotaSummaryResponse {
    #[serde(default)]
    groups: Vec<QuotaSummaryGroupJson>,
}

#[derive(Debug, Deserialize)]
struct QuotaSummaryGroupJson {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    #[serde(default)]
    buckets: Vec<QuotaSummaryBucketJson>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct QuotaSummaryBucketJson {
    #[serde(rename = "bucketId")]
    bucket_id: Option<String>,
    window: Option<String>,
    #[serde(rename = "remainingFraction")]
    remaining_fraction: Option<f64>,
    #[serde(rename = "resetTime")]
    reset_time: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoadProjectResponse {
    #[serde(rename = "cloudaicompanionProject")]
    project_id: Option<String>,
    #[serde(rename = "currentTier")]
    current_tier: Option<TierJson>,
    #[serde(rename = "paidTier")]
    paid_tier: Option<TierJson>,
    #[serde(rename = "allowedTiers")]
    allowed_tiers: Option<Vec<TierJson>>,
}

#[derive(Debug, Deserialize)]
struct TierJson {
    #[serde(rename = "isDefault")]
    is_default: Option<bool>,
    id: Option<String>,
    #[serde(rename = "quotaTier")]
    quota_tier: Option<String>,
    name: Option<String>,
    slug: Option<String>,
}

impl TierJson {
    fn extract_raw(&self) -> Option<String> {
        self.id
            .clone()
            .or_else(|| self.name.clone())
            .or_else(|| self.quota_tier.clone())
            .or_else(|| self.slug.clone())
    }
}

/// Refresh an access token using a refresh token.
pub fn refresh_access_token(refresh_token: &str) -> Result<(String, i64), String> {
    info!("Refreshing Antigravity access token...");
    let resp = AGENT.post(TOKEN_URL)
        .set("User-Agent", NATIVE_USER_AGENT)
        .timeout(Duration::from_secs(15))
        .send_form(&[
            ("client_id", CLIENT_ID),
            ("client_secret", CLIENT_SECRET),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .map_err(|e| format!("Token refresh request failed: {}", e))?;

    let token_res: TokenResponse = resp
        .into_json()
        .map_err(|e| format!("Failed to parse token refresh response: {}", e))?;

    Ok((token_res.access_token, token_res.expires_in))
}

/// Exchange an authorization code for an access token, refresh token, and aicode scope flag.
pub fn exchange_auth_code(code: &str, redirect_uri: &str) -> Result<(String, String, i64, bool), String> {
    info!("Exchanging authorization code for Antigravity tokens...");
    let resp = AGENT.post(TOKEN_URL)
        .set("User-Agent", NATIVE_USER_AGENT)
        .timeout(Duration::from_secs(15))
        .send_form(&[
            ("client_id", CLIENT_ID),
            ("client_secret", CLIENT_SECRET),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
        ])
        .map_err(|e| format!("Authorization code exchange failed: {}", e))?;

    let token_res: TokenResponse = resp
        .into_json()
        .map_err(|e| format!("Failed to parse token response: {}", e))?;

    let refresh_token = token_res
        .refresh_token
        .ok_or_else(|| "Google did not return a refresh_token. Make sure prompt=consent is used.".to_string())?;

    let has_aicode = token_res
        .scope
        .as_deref()
        .map(|s| s.contains("https://www.googleapis.com/auth/aicode"))
        .unwrap_or(true);

    if !has_aicode {
        warn!("Google OAuth token is missing https://www.googleapis.com/auth/aicode permission!");
    }

    Ok((token_res.access_token, refresh_token, token_res.expires_in, has_aicode))
}

/// Fetch Google user profile info.
pub fn fetch_user_info(access_token: &str) -> Result<GoogleUserInfo, String> {
    let resp = AGENT.get(USERINFO_URL)
        .set("Authorization", &format!("Bearer {}", access_token))
        .set("User-Agent", NATIVE_USER_AGENT)
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| format!("User info request failed: {}", e))?;

    let user_info: GoogleUserInfo = resp
        .into_json()
        .map_err(|e| format!("Failed to parse user info: {}", e))?;

    Ok(user_info)
}

fn capitalize_word(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn is_generic_gemini_role_token(token: &str) -> bool {
    matches!(
        token,
        "pro"
            | "flash"
            | "lite"
            | "ultra"
            | "nano"
            | "image"
            | "imagen"
            | "thinking"
            | "preview"
            | "latest"
            | "exp"
            | "agent"
            | "worker"
            | "base"
            | "chat"
            | "code"
            | "embedding"
            | "tuned"
            | "default"
            | "general"
            | "standard"
            | "models"
            | "model"
    )
}

fn strip_effort_or_tier_suffix(lower: &str) -> &str {
    for suffix in ["-high", "-medium", "-low", "-xhigh", "-tiered", "-thinking"] {
        if let Some(stripped) = lower.strip_suffix(suffix) {
            return stripped;
        }
    }
    lower
}

/// Extract a Gemini 4+ flagship codename (e.g. `neon`, `argon`, `carbon`, `hydrogen`) from a model ID.
/// Skips disabled variants, internal sonar variants, numeric versions (`gemini-4-1-flash`),
/// and generic role words (`gemini-4-pro-preview`).
pub fn extract_gemini4_codename(model_name: &str) -> Option<String> {
    let lower = model_name.trim().to_lowercase();
    if lower.contains("-disabled")
        || lower.ends_with("_disabled")
        || lower.contains("-sonar")
        || lower == "gemini-flash-worker-agy"
    {
        return None;
    }
    let stripped = strip_effort_or_tier_suffix(&lower);
    if stripped == "gemini-pro-orchestrator-g1-pro" {
        return Some("neon".to_string());
    }
    if let Some(after_gemini) = stripped.strip_prefix("gemini-") {
        if let Some((ver_part, rest)) = after_gemini.split_once('-') {
            let major_ok = ver_part
                .split('.')
                .next()
                .and_then(|m| m.parse::<u32>().ok())
                .map(|m| m >= 4)
                .unwrap_or(false);
            if major_ok {
                let code = rest.split('-').next().unwrap_or("").trim();
                if !code.is_empty()
                    && code.bytes().any(|b| b.is_ascii_alphabetic())
                    && !is_generic_gemini_role_token(code)
                {
                    return Some(code.to_string());
                }
            }
        }
    }
    if lower.contains("argon") {
        return Some("argon".to_string());
    }
    None
}

/// Extract a dedicated Gemini 4+ codename from a quota group display name / bucket ID.
pub fn extract_group_g4_codename(
    display_name_lower: &str,
    bucket_id_lower: &str,
) -> Option<String> {
    if display_name_lower.contains("argon") || bucket_id_lower.contains("argon") {
        return Some("argon".to_string());
    }
    for text in [display_name_lower, bucket_id_lower] {
        let normalized = text.replace('_', "-").replace(' ', "-");
        let parts: Vec<&str> = normalized.split('-').filter(|s| !s.is_empty()).collect();
        for win in parts.windows(3) {
            if win[0] == "gemini" {
                let is_v4_plus = win[1]
                    .split('.')
                    .next()
                    .and_then(|m| m.parse::<u32>().ok())
                    .map(|m| m >= 4)
                    .unwrap_or(false);
                if is_v4_plus
                    && win[2].bytes().any(|b| b.is_ascii_alphabetic())
                    && !is_generic_gemini_role_token(win[2])
                {
                    return Some(win[2].to_string());
                }
                if win[2] == "wtu"
                    && win[1].bytes().any(|b| b.is_ascii_alphabetic())
                    && !is_generic_gemini_role_token(win[1])
                {
                    return Some(win[1].to_string());
                }
            }
        }
    }
    None
}

/// Cross-match known Gemini 4+ codenames against a quota group display name or bucket ID.
/// Only treats a group as dedicated G4 if its normalized tokens match a known codename and it is not
/// the general multi-model `"Gemini Models"` or `"Claude and GPT models"` group.
pub fn extract_group_g4_codename_with_known(
    display_name_lower: &str,
    bucket_id_lower: &str,
    known_codenames: &[String],
) -> Option<String> {
    if let Some(code) = extract_group_g4_codename(display_name_lower, bucket_id_lower) {
        return Some(code);
    }
    let is_general_group = (display_name_lower.contains("gemini")
        && display_name_lower.contains("models"))
        || bucket_id_lower.starts_with("gemini-5h")
        || bucket_id_lower.starts_with("gemini-weekly")
        || display_name_lower.contains("claude")
        || display_name_lower.contains("gpt")
        || bucket_id_lower.contains("3p");
    if is_general_group {
        return None;
    }
    for code in known_codenames {
        if code.is_empty()
            || matches!(
                code.as_str(),
                "gemini" | "models" | "claude" | "gpt" | "3p" | "weekly" | "5h"
            )
        {
            continue;
        }
        let matches_token = [display_name_lower, bucket_id_lower].iter().any(|text| {
            let norm = text.replace('_', "-").replace(' ', "-");
            norm.split('-').any(|tok| tok == code.as_str())
        });
        if matches_token {
            return Some(code.clone());
        }
    }
    None
}

fn parse_version_tuple(s: &str) -> Option<(u32, u32)> {
    let token = s.split('-').next()?;
    let mut parts = token.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts
        .next()
        .and_then(|p| p.parse::<u32>().ok())
        .unwrap_or(0);
    Some((major, minor))
}

fn parse_claude_version_tuple(lower: &str) -> Option<(u32, u32)> {
    let tokens: Vec<&str> = lower.split('-').collect();
    for win in tokens.windows(2) {
        if let (Ok(maj), Ok(min)) = (win[0].parse::<u32>(), win[1].parse::<u32>()) {
            if (3..=9).contains(&maj) {
                return Some((maj, min));
            }
        }
    }
    None
}

/// Filter `fetchAvailableModels` entries against Antigravity-Manager v5.0.4 baseline compliance.
pub fn is_model_compliant_with_baseline(model: &str) -> bool {
    let lower = model.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }

    if lower.contains("-disabled")
        || lower.ends_with("_disabled")
        || lower.starts_with("chat_")
        || lower.starts_with("tab_")
        || lower.contains("internal")
        || lower.contains("-exp")
        || lower.ends_with("-agent")
        || lower == "gemini-3-flash"
        || lower == "gemini-flash-worker-agy"
        || lower == "gemini-4-hydrogen-sonar"
    {
        return false;
    }

    if let Some(rest) = lower.strip_prefix("gemini-") {
        if let Some((major, _minor)) = parse_version_tuple(rest) {
            if major < 3 {
                return false;
            }
            if major >= 4 {
                return true;
            }
        }
    }

    if lower.contains("argon")
        || lower == "gemini-pro-orchestrator-g1-pro"
        || lower == "gemini-3.1-flash-lite"
        || lower == "gemini-3.5-flash-lite"
        || lower == "gemini-3.1-flash-image"
        || lower == "gemini-3-pro-image"
    {
        return true;
    }

    if lower.contains("claude") {
        if (lower.starts_with("claude-sonnet-") || lower.contains("-5-5"))
            && lower.contains("thinking")
        {
            return false;
        }
        if let Some(ver) = parse_claude_version_tuple(&lower) {
            if lower.contains("fable") || lower.contains("mythos") {
                return ver >= (5, 0);
            }
            return ver >= (4, 6);
        }
        return false;
    }

    if lower.contains("gpt") || lower.contains("o1") || lower.contains("o3") {
        return lower == "gpt-oss-120b-medium" || lower == "gpt-oss-120b";
    }

    if lower.contains("image") {
        return lower == "gemini-3.1-flash-image" || lower == "gemini-3-pro-image";
    }

    if lower.contains("pro") {
        if let Some(rest) = lower.strip_prefix("gemini-") {
            if let Some(ver) = parse_version_tuple(rest) {
                return ver >= (3, 1);
            }
        }
        return !lower.contains("2.5") && !lower.contains("2-5") && !lower.contains("1.5");
    }

    if lower.contains("flash") {
        if let Some(rest) = lower.strip_prefix("gemini-") {
            if let Some(ver) = parse_version_tuple(rest) {
                return ver >= (3, 8);
            }
        }
        return false;
    }

    false
}

/// Normalize raw tier string into "FREE", "PRO", "PLUS", "ULTRA", "ENTERPRISE".
/// Matches Antigravity-Manager v5.0.4 `normalize_subscription_tier`, with forward support for `plus`:
/// - `ultra` / `helium` -> `"ULTRA"` (`g1-ultra-tier`, `GOOGLE_ONE_HELIUM`, `GDP_HELIUM`, `Google AI Ultra`)
/// - `free` / `starter` -> `"FREE"` (`free-tier`, `"Antigravity Starter Quota"`)
/// - `plus` -> `"PLUS"` (`g1-plus-tier`, `"Google AI Plus"`)
/// - `pro` / `premium` / `advanced` -> `"PRO"` (`g1-pro-tier`, `"Google AI Pro"`)
/// - `enterprise` / `corp` -> `"ENTERPRISE"`
/// - anything else (including `standard-tier`) -> `"FREE"`
pub fn normalize_subscription_tier(tier: &str) -> String {
    let lower = tier.trim().to_lowercase();
    if lower.contains("ultra") || lower.contains("helium") {
        "ULTRA".to_string()
    } else if lower.contains("free") || lower.contains("starter") {
        "FREE".to_string()
    } else if lower.contains("plus") {
        "PLUS".to_string()
    } else if lower.contains("pro") || lower.contains("premium") || lower.contains("advanced") {
        "PRO".to_string()
    } else if lower.contains("enterprise") || lower.contains("corp") {
        "ENTERPRISE".to_string()
    } else {
        "FREE".to_string()
    }
}

/// Extract normalized subscription tier and raw tier identifier from a parsed `LoadProjectResponse`.
fn extract_raw_and_tier_from_load_project(data: &LoadProjectResponse) -> (String, String) {
    let raw_tier = data
        .paid_tier
        .as_ref()
        .and_then(TierJson::extract_raw)
        .or_else(|| data.current_tier.as_ref().and_then(TierJson::extract_raw))
        .or_else(|| {
            data.allowed_tiers.as_ref().and_then(|allowed| {
                allowed
                    .iter()
                    .find(|t| t.id.as_deref() == Some("free-tier") || t.is_default == Some(true))
                    .and_then(TierJson::extract_raw)
            })
        })
        .unwrap_or_else(|| "free-tier".to_string());

    (normalize_subscription_tier(&raw_tier), raw_tier)
}

/// Extract normalized subscription tier from a parsed `LoadProjectResponse`.
#[cfg(test)]
fn extract_tier_from_load_project(data: &LoadProjectResponse) -> String {
    extract_raw_and_tier_from_load_project(data).0
}

/// Fetch project ID, normalized tier, and raw tier identifier from loadCodeAssist API.
pub fn fetch_project_and_tier_with_raw(
    access_token: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let body = serde_json::json!({
        "metadata": {
            "ideType": "ANTIGRAVITY"
        }
    });

    for endpoint in LOAD_PROJECT_ENDPOINTS {
        let resp = AGENT.post(endpoint)
            .set("Authorization", &format!("Bearer {}", access_token))
            .set("Content-Type", "application/json")
            .set("User-Agent", official_hub_user_agent())
            .timeout(Duration::from_secs(10))
            .send_json(&body);

        if let Ok(res) = resp {
            if let Ok(data) = res.into_json::<LoadProjectResponse>() {
                let project_id = data.project_id.clone();
                let (tier, raw_tier) = extract_raw_and_tier_from_load_project(&data);
                return (project_id, Some(tier), Some(raw_tier));
            }
        }
    }

    (None, None, None)
}

/// Fetch project ID and subscription tier from loadCodeAssist API.
/// Returns `(project_id, tier)` where `tier` is `Some` when any `loadCodeAssist` endpoint responds,
/// or `(None, None)` if all endpoints failed at the network/transport level.
pub fn fetch_project_and_tier(access_token: &str) -> (Option<String>, Option<String>) {
    let (project_id, tier, _) = fetch_project_and_tier_with_raw(access_token);
    (project_id, tier)
}

/// Derive model-level percentage from `fetchAvailableModels` `quotaInfo`.
/// proto3 JSON omits zero float fields, so an omitted `remainingFraction` with a non-empty `resetTime`
/// means the model is exhausted (0%) rather than unknown (`None`).
fn model_quota_percentage(quota_info: Option<&QuotaInfoJson>) -> Option<i32> {
    let qi = quota_info?;
    match qi.remaining_fraction {
        Some(fraction) => Some((fraction * 100.0).round() as i32),
        None if qi.reset_time.as_deref().is_some_and(|s| !s.is_empty()) => Some(0),
        None => None,
    }
}

fn select_bucket_from_group<'a>(
    group: &'a QuotaSummaryGroupJson,
) -> Option<&'a QuotaSummaryBucketJson> {
    let bucket_5h = group.buckets.iter().find(|b| {
        let win = b.window.as_deref().unwrap_or("").to_lowercase();
        let bid = b.bucket_id.as_deref().unwrap_or("").to_lowercase();
        win.contains("5h") || bid.contains("5h") || win.contains("hour") || bid.contains("hour")
    });
    let bucket_weekly = group.buckets.iter().find(|b| {
        let win = b.window.as_deref().unwrap_or("").to_lowercase();
        let bid = b.bucket_id.as_deref().unwrap_or("").to_lowercase();
        win.contains("week") || bid.contains("week") || win.contains("7d") || bid.contains("7d")
    });
    let bucket_frac = |b: &QuotaSummaryBucketJson| -> f64 {
        b.remaining_fraction.unwrap_or_else(|| {
            if b.reset_time.as_deref().is_some_and(|s| !s.is_empty()) {
                0.0
            } else {
                1.0
            }
        })
    };

    match (bucket_5h, bucket_weekly) {
        (Some(h), Some(w)) => {
            let w_frac = bucket_frac(w);
            let h_frac = bucket_frac(h);
            if w_frac <= 0.001 {
                Some(w)
            } else if h_frac <= w_frac {
                Some(h)
            } else {
                Some(w)
            }
        }
        (Some(h), None) => Some(h),
        (None, Some(w)) => Some(w),
        _ => group.buckets.first(),
    }
}

fn is_claude_or_3p_summary_group(group: &QuotaSummaryGroupJson) -> bool {
    let gname = group.display_name.as_deref().unwrap_or("").to_lowercase();
    gname.contains("claude")
        || gname.contains("gpt")
        || gname.contains("3p")
        || group.buckets.iter().any(|b| {
            let bid = b.bucket_id.as_deref().unwrap_or("").to_lowercase();
            let bname = b.display_name.as_deref().unwrap_or("").to_lowercase();
            bid.contains("3p") || bname.contains("claude") || bname.contains("gpt")
        })
}

fn is_dedicated_g4_summary_group(
    group: &QuotaSummaryGroupJson,
    known_codenames: &[String],
) -> bool {
    let gname = group.display_name.as_deref().unwrap_or("").to_lowercase();
    if extract_group_g4_codename_with_known(&gname, "", known_codenames).is_some() {
        return true;
    }
    group.buckets.iter().any(|b| {
        let bid = b.bucket_id.as_deref().unwrap_or("").to_lowercase();
        let bname = b.display_name.as_deref().unwrap_or("").to_lowercase();
        extract_group_g4_codename_with_known(&bname, &bid, known_codenames).is_some()
    })
}

fn find_general_gemini_summary_group<'a>(
    groups: &'a [QuotaSummaryGroupJson],
    known_codenames: &[String],
) -> Option<&'a QuotaSummaryGroupJson> {
    groups
        .iter()
        .find(|g| {
            !is_dedicated_g4_summary_group(g, known_codenames)
                && !is_claude_or_3p_summary_group(g)
                && (g
                    .display_name
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains("gemini")
                    || g.buckets.iter().any(|b| {
                        b.bucket_id
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains("gemini")
                    }))
        })
        .or_else(|| {
            groups.iter().find(|g| {
                !is_dedicated_g4_summary_group(g, known_codenames)
                    && !is_claude_or_3p_summary_group(g)
            })
        })
}

/// Fetch detailed model quota and summary groups.
/// If `project_id` is provided, it tries with and without project_id.
/// If `existing_quota` is provided and the API is rate-limited or transiently fails,
/// the existing model list and quota groups are preserved as fallback.
pub fn fetch_quota(
    access_token: &str,
    project_id: Option<&str>,
    existing_quota: Option<&AntigravityQuota>,
) -> Result<AntigravityQuota, String> {
    let mut quota = AntigravityQuota::default();
    let mut models_fetched = false;
    let mut last_403_reason = None;
    let mut model_level_percentages: std::collections::HashMap<String, Option<i32>> =
        std::collections::HashMap::new();
    let mut known_g4_codenames: Vec<String> = Vec::new();

    // 1. Fetch available models
    for endpoint in QUOTA_MODELS_ENDPOINTS {
        let bodies = if let Some(pid) = project_id.filter(|p| !p.trim().is_empty()) {
            vec![
                serde_json::json!({ "project": pid }),
                serde_json::json!({}),
            ]
        } else {
            vec![serde_json::json!({})]
        };

        let mut endpoint_succeeded = false;

        for body in &bodies {
            let resp = AGENT.post(endpoint)
                .set("Authorization", &format!("Bearer {}", access_token))
                .set("Content-Type", "application/json")
                .set("User-Agent", official_hub_user_agent())
                .timeout(Duration::from_secs(10))
                .send_json(body);

            match resp {
                Ok(res) => {
                    if let Ok(data) = res.into_json::<QuotaModelResponse>() {
                        let mut official_supported_ids = std::collections::HashSet::new();
                        for sort in &data.agent_model_sorts {
                            for group in &sort.groups {
                                for id in &group.model_ids {
                                    official_supported_ids.insert(id.trim().to_lowercase());
                                }
                            }
                        }
                        for id in &data.image_generation_model_ids {
                            official_supported_ids.insert(id.trim().to_lowercase());
                        }
                        if let Some(ref tiered_map) = data.tiered_model_ids {
                            for ids in tiered_map.values() {
                                for id in ids {
                                    official_supported_ids.insert(id.trim().to_lowercase());
                                }
                            }
                        }

                        let mut models = Vec::new();
                        let mut disabled_models = Vec::new();
                        for (name, info) in data.models {
                            let name_lower = name.trim().to_lowercase();
                            let is_disabled = info.disabled.unwrap_or(false)
                                || name_lower.contains("-disabled")
                                || name_lower.ends_with("_disabled");
                            if is_disabled {
                                disabled_models.push(name);
                                continue;
                            }
                            if name_lower == "gemini-flash-worker-agy" {
                                continue;
                            }
                            let in_official_sort = official_supported_ids.is_empty()
                                || official_supported_ids.contains(&name_lower);
                            if !in_official_sort || !is_model_compliant_with_baseline(&name) {
                                continue;
                            }

                            if let Some(code) = extract_gemini4_codename(&name_lower) {
                                if !known_g4_codenames.iter().any(|c| c == &code) {
                                    known_g4_codenames.push(code);
                                }
                            }

                            let q_info = info.quota_info.as_ref();
                            let model_pct = model_quota_percentage(q_info);
                            let reset_time = q_info
                                .and_then(|qi| qi.reset_time.clone())
                                .unwrap_or_default();
                            model_level_percentages.insert(name_lower, model_pct);

                            models.push(ModelQuotaInfo {
                                name,
                                display_name: info.display_name,
                                percentage: model_pct.unwrap_or(100),
                                reset_time,
                                supports_thinking: info.supports_thinking.unwrap_or(false),
                                recommended: info.recommended.unwrap_or(false),
                            });
                        }

                        disabled_models.sort();
                        disabled_models.dedup();
                        quota.disabled_models = disabled_models;

                        // Sort models: priority to Gemini 4 Neon/Argon/Carbon/Hydrogen, 3.8 Flash, Claude 5.5, Claude 4.6, GPT-120B
                        models.sort_by(|a, b| {
                            let score = |m: &ModelQuotaInfo| -> i32 {
                                let n = m.name.to_lowercase();
                                if n.contains("gemini-4-neon") || n == "gemini-pro-orchestrator-g1-pro" {
                                    120
                                } else if n.contains("gemini-4-argon") {
                                    110
                                } else if n.contains("gemini-4-") {
                                    100
                                } else if n.contains("gemini-3.8-flash") {
                                    90
                                } else if n.contains("claude") && (n.contains("5-5") || n.contains("5.5")) {
                                    85
                                } else if n.contains("claude") {
                                    75
                                } else if n.starts_with("gpt") {
                                    65
                                } else if n.contains("gemini") {
                                    50
                                } else {
                                    10
                                }
                            };
                            score(b).cmp(&score(a)).then_with(|| a.name.cmp(&b.name))
                        });

                        quota.models = models;
                        models_fetched = true;
                        endpoint_succeeded = true;
                        last_403_reason = None;
                        break;
                    }
                }
                Err(ureq::Error::Status(403, resp)) => {
                    // Record reason and continue trying without project_id or next endpoint
                    last_403_reason = resp.into_string().ok();
                    continue;
                }
                Err(_) => continue,
            }
        }

        if endpoint_succeeded {
            break;
        }
    }

    // If all model endpoints failed with 403, mark as forbidden if it is a real TOS violation
    if !models_fetched && last_403_reason.is_some() {
        if let Some(reason) = &last_403_reason {
            if reason.contains("TOS_VIOLATION") || reason.contains("violation of Terms of Service") {
                quota.is_forbidden = true;
                quota.forbidden_reason = last_403_reason;
                return Ok(quota);
            }
        }
    }

    // 2. Fetch quota summary (5h, weekly, and any dedicated Gemini 4+ buckets)
    let summary_bodies = if let Some(pid) = project_id.filter(|p| !p.trim().is_empty()) {
        vec![
            serde_json::json!({ "project": pid }),
            serde_json::json!({}),
        ]
    } else {
        vec![serde_json::json!({})]
    };

    let mut summary_fetched = false;
    for endpoint in QUOTA_SUMMARY_ENDPOINTS {
        for body in &summary_bodies {
            let resp = AGENT.post(endpoint)
                .set("Authorization", &format!("Bearer {}", access_token))
                .set("Content-Type", "application/json")
                .set("User-Agent", official_hub_user_agent())
                .timeout(Duration::from_secs(10))
                .send_json(body);

            if let Ok(res) = resp {
                if let Ok(data) = res.into_json::<QuotaSummaryResponse>() {
                    for group in &data.groups {
                        let group_name = group.display_name.clone().unwrap_or_else(|| "General".to_string());
                        let is_g4_group = is_dedicated_g4_summary_group(group, &known_g4_codenames);
                        let is_claude_group = !is_g4_group && is_claude_or_3p_summary_group(group);
                        let is_gemini_group = !is_g4_group && !is_claude_group;

                        for bucket in &group.buckets {
                            let window = bucket.window.clone().unwrap_or_default();
                            let reset_time = bucket.reset_time.clone().unwrap_or_default();
                            let fraction = bucket.remaining_fraction.unwrap_or_else(|| {
                                if reset_time.is_empty() { 1.0 } else { 0.0 }
                            });
                            let bucket_id = bucket.bucket_id.clone();
                            let display_name = group_name.clone();

                            let win_lower = window.to_lowercase();
                            let bid_lower = bucket_id.as_deref().unwrap_or("").to_lowercase();
                            let is_5h = win_lower.contains("5h") || bid_lower.contains("5h") || win_lower.contains("hour");
                            let is_weekly = win_lower.contains("week") || bid_lower.contains("week") || win_lower.contains("7d") || bid_lower.contains("7d");

                            if is_gemini_group {
                                if is_5h && quota.window_5h.is_none() {
                                    quota.window_5h = Some(fraction);
                                } else if is_weekly && quota.window_weekly.is_none() {
                                    quota.window_weekly = Some(fraction);
                                }
                            }

                            quota.quota_groups.push(QuotaGroupInfo {
                                display_name,
                                window,
                                remaining_fraction: fraction,
                                reset_time,
                                bucket_id,
                            });
                        }
                    }

                    // Fuse group bucket quotas into models.
                    // Gemini 4+ models (including Argon) match a dedicated codename group if present,
                    // otherwise fall back to the general Gemini Models group (since upstream moved Argon into Gemini Models).
                    for model in quota.models.iter_mut() {
                        let name_lower = model.name.trim().to_lowercase();
                        let g4_code = extract_gemini4_codename(&name_lower);
                        let is_claude_or_gpt = g4_code.is_none()
                            && (name_lower.starts_with("claude") || name_lower.starts_with("gpt"));

                        let matched_group = if is_claude_or_gpt {
                            data.groups
                                .iter()
                                .find(|g| !is_dedicated_g4_summary_group(g, &known_g4_codenames) && is_claude_or_3p_summary_group(g))
                        } else if let Some(ref code) = g4_code {
                            data.groups
                                .iter()
                                .find(|g| {
                                    let gname = g.display_name.as_deref().unwrap_or("").to_lowercase();
                                    gname.contains(code.as_str())
                                        || g.buckets.iter().any(|b| {
                                            let bid = b.bucket_id.as_deref().unwrap_or("").to_lowercase();
                                            let bname = b.display_name.as_deref().unwrap_or("").to_lowercase();
                                            bid.contains(code.as_str()) || bname.contains(code.as_str())
                                        })
                                })
                                .or_else(|| find_general_gemini_summary_group(&data.groups, &known_g4_codenames))
                        } else {
                            find_general_gemini_summary_group(&data.groups, &known_g4_codenames)
                        };

                        if let Some(group) = matched_group {
                            if let Some(b) = select_bucket_from_group(group) {
                                let g_reset = b.reset_time.as_deref().unwrap_or("");
                                let fraction = b.remaining_fraction.unwrap_or_else(|| {
                                    if g_reset.is_empty() { 1.0 } else { 0.0 }
                                });
                                let g_pct = (fraction * 100.0).round() as i32;
                                let model_pct = model_level_percentages.get(&name_lower).copied().flatten();
                                let m_reset = model.reset_time.clone();

                                let (final_pct, final_reset) = match model_pct {
                                    Some(m_p) if m_p <= 0 => (
                                        0,
                                        if !m_reset.is_empty() {
                                            m_reset
                                        } else {
                                            g_reset.to_string()
                                        },
                                    ),
                                    Some(m_p) => {
                                        let p = m_p.min(g_pct);
                                        let r = if p == g_pct && !g_reset.is_empty() {
                                            g_reset.to_string()
                                        } else if !m_reset.is_empty() {
                                            m_reset
                                        } else {
                                            g_reset.to_string()
                                        };
                                        (p, r)
                                    }
                                    None => (
                                        g_pct,
                                        if !g_reset.is_empty() {
                                            g_reset.to_string()
                                        } else {
                                            m_reset
                                        },
                                    ),
                                };

                                model.percentage = final_pct;
                                model.reset_time = final_reset;
                            }
                        }
                    }

                    summary_fetched = true;
                    break;
                }
            }
        }
        if summary_fetched {
            break;
        }
    }

    // [3P ISOLATION] If the account has no active Claude or GPT models at all, drop any upstream
    // 3P quota group so UI and pool logic don't surface a ghost 3P bar.
    if models_fetched {
        let has_claude_or_gpt = quota.models.iter().any(|m| {
            let n = m.name.trim().to_lowercase();
            n.starts_with("claude") || n.starts_with("gpt")
        });
        if !has_claude_or_gpt {
            quota.quota_groups.retain(|g| {
                let gname = g.display_name.to_lowercase();
                let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
                !gname.contains("claude")
                    && !gname.contains("gpt")
                    && !gname.contains("3p")
                    && !bid.contains("3p")
            });
        }
    }

    // Fallback: If models or quota_groups could not be fetched (e.g. network error or rate limit 429),
    // retain existing cached quota data instead of wiping them out. When retrieveUserQuotaSummary
    // succeeds (`summary_fetched == true`), use the fresh groups authoritatively without merging stale groups.
    if let Some(existing) = existing_quota {
        if !models_fetched && quota.models.is_empty() && !existing.models.is_empty() {
            quota.models = existing.models.clone();
            if quota.disabled_models.is_empty() && !existing.disabled_models.is_empty() {
                quota.disabled_models = existing.disabled_models.clone();
            }
        }
        if !summary_fetched && quota.quota_groups.is_empty() && !existing.quota_groups.is_empty() {
            quota.quota_groups = existing.quota_groups.clone();
            if quota.window_5h.is_none() {
                quota.window_5h = existing.window_5h;
            }
            if quota.window_weekly.is_none() {
                quota.window_weekly = existing.window_weekly;
            }
        }
        if quota.subscription_tier.is_none() {
            quota.subscription_tier = existing.subscription_tier.clone();
        }
        if quota.raw_tier.is_none() {
            quota.raw_tier = existing.raw_tier.clone();
        }
    }

    if !models_fetched && quota.models.is_empty() {
        warn!("Failed to fetch models from all endpoints");
    }

    quota.last_updated = Utc::now().timestamp();
    Ok(quota)
}

// ---------------------------------------------------------------------------
// Credential Switcher & System Keyring Integration
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
mod win_cred {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[repr(C)]
    struct FILETIME {
        dw_low_date_time: u32,
        dw_high_date_time: u32,
    }

    #[repr(C)]
    struct CREDENTIALW {
        flags: u32,
        cred_type: u32,
        target_name: *const u16,
        comment: *const u16,
        last_written: FILETIME,
        credential_blob_size: u32,
        credential_blob: *const u8,
        persist: u32,
        attribute_count: u32,
        attributes: *const std::ffi::c_void,
        target_alias: *const u16,
        user_name: *const u16,
    }

    #[repr(C)]
    struct CREDENTIALW_READ {
        flags: u32,
        cred_type: u32,
        target_name: *const u16,
        comment: *const u16,
        last_written: FILETIME,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *const std::ffi::c_void,
        target_alias: *const u16,
        user_name: *const u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const CREDENTIALW, flags: u32) -> i32;
        fn CredDeleteW(target_name: *const u16, type_: u32, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            type_: u32,
            flags: u32,
            credential: *mut *mut CREDENTIALW_READ,
        ) -> i32;
        fn CredFree(buffer: *mut std::ffi::c_void);
    }

    pub fn write_keyring(payload_json: &str) -> Result<(), String> {
        let target = "gemini:antigravity";
        let user = "antigravity";
        let secret = payload_json.as_bytes();

        let target_wide: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let user_wide: Vec<u16> = std::ffi::OsStr::new(user)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let cred = CREDENTIALW {
            flags: 0,
            cred_type: 1, // CRED_TYPE_GENERIC
            target_name: target_wide.as_ptr(),
            comment: ptr::null(),
            last_written: FILETIME {
                dw_low_date_time: 0,
                dw_high_date_time: 0,
            },
            credential_blob_size: secret.len() as u32,
            credential_blob: secret.as_ptr(),
            persist: 2, // CRED_PERSIST_LOCAL_MACHINE
            attribute_count: 0,
            attributes: ptr::null(),
            target_alias: ptr::null(),
            user_name: user_wide.as_ptr(),
        };

        unsafe {
            let _ = CredDeleteW(target_wide.as_ptr(), 1, 0);
            let res = CredWriteW(&cred, 0);
            if res == 0 {
                let err = std::io::Error::last_os_error();
                return Err(format!("Windows CredWriteW failed: {}", err));
            }
        }
        Ok(())
    }

    pub fn read_keyring() -> Result<String, String> {
        let target = "gemini:antigravity";
        let target_wide: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut cred_ptr: *mut CREDENTIALW_READ = ptr::null_mut();
        unsafe {
            let res = CredReadW(target_wide.as_ptr(), 1, 0, &mut cred_ptr);
            if res == 0 || cred_ptr.is_null() {
                return Err("No credential found in Windows Credential Manager".to_string());
            }

            let cred = &*cred_ptr;
            let blob = std::slice::from_raw_parts(
                cred.credential_blob,
                cred.credential_blob_size as usize,
            );
            let payload_str = String::from_utf8_lossy(blob).to_string();
            CredFree(cred_ptr as *mut std::ffi::c_void);
            Ok(payload_str)
        }
    }
}

/// Write credentials to system keyring (Windows Credential Manager / macOS Keychain / Linux Secret Service).
pub fn write_to_system_keyring(account: &AntigravityAccount) -> Result<(), String> {
    let expiry_datetime = DateTime::from_timestamp(account.expiry_timestamp, 0)
        .unwrap_or_else(Utc::now);
    let expiry_str = expiry_datetime.to_rfc3339_opts(chrono::SecondsFormat::Micros, true);

    #[derive(Serialize)]
    struct KeyringTokenDetails {
        access_token: String,
        token_type: String,
        refresh_token: String,
        expiry: String,
    }

    #[derive(Serialize)]
    struct KeyringPayload {
        token: KeyringTokenDetails,
        auth_method: String,
        id_token_email: String,
    }

    let payload = KeyringPayload {
        token: KeyringTokenDetails {
            access_token: account.access_token.clone(),
            token_type: "Bearer".to_string(),
            refresh_token: account.refresh_token.clone(),
            expiry: expiry_str,
        },
        auth_method: "consumer".to_string(),
        id_token_email: account.email.clone(),
    };

    let payload_json = serde_json::to_string(&payload)
        .map_err(|e| format!("Failed to serialize keyring payload: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        win_cred::write_keyring(&payload_json)?;
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let encoded_payload = STANDARD.encode(&payload_json);
        let full_keyring_value = format!("go-keyring-base64:{}", encoded_payload);
        let _ = Command::new("security")
            .args(["delete-generic-password", "-s", "gemini", "-a", "antigravity"])
            .output();
        let _ = Command::new("security")
            .args(["add-generic-password", "-s", "gemini", "-a", "antigravity", "-w", &full_keyring_value, "-A"])
            .output();
    }

    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::Command;
        use std::sync::mpsc;

        // Antigravity-Manager [FIX #3418]: agy CLI reads from the 'login' collection.
        // Without --collection, secret-tool writes to 'default' and agy keeps reading stale 'login'.
        let store_to_collection = |collection_opt: Option<&str>, payload: &[u8]| -> Result<(), String> {
            let mut cmd = Command::new("secret-tool");
            cmd.arg("store");
            if let Some(col) = collection_opt {
                cmd.arg(format!("--collection={}", col));
                cmd.arg("--label=Password for 'antigravity' on 'gemini'");
            } else {
                cmd.arg("--label=gemini");
            }
            cmd.args(["service", "gemini", "username", "antigravity"]);
            cmd.stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());

            let mut child = cmd
                .spawn()
                .map_err(|e| format!("Failed to spawn secret-tool: {}", e))?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(payload)
                    .map_err(|e| format!("Failed to write to secret-tool stdin: {}", e))?;
            }

            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(child.wait_with_output());
            });
            let output = rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .map_err(|_| "Keyring write timed out (10s) waiting for secret-tool".to_string())?
                .map_err(|e| format!("Failed to wait for secret-tool: {}", e))?;

            if !output.status.success() {
                let err_msg = String::from_utf8_lossy(&output.stderr);
                return Err(format!("Linux secret-tool failed: {}", err_msg.trim()));
            }
            Ok(())
        };

        let login_res = store_to_collection(
            Some("/org/freedesktop/secrets/collection/login"),
            payload_json.as_bytes(),
        );
        let default_res = store_to_collection(None, payload_json.as_bytes());
        if login_res.is_err() && default_res.is_err() {
            return login_res;
        }
    }

    Ok(())
}

/// Extracted credential fields from system keyring or `antigravity-oauth-token` JSON payloads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyringCredential {
    pub refresh_token: String,
    pub id_token_email: Option<String>,
}

/// Read only from system keyring (no file fallback), returning both refresh token and optional email.
pub fn read_from_system_keyring_only_detail() -> Result<KeyringCredential, String> {
    #[cfg(target_os = "windows")]
    {
        let payload_str = win_cred::read_keyring()?;
        extract_credential_from_payload(&payload_str)
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let output = Command::new("security")
            .args(["find-generic-password", "-s", "gemini", "-a", "antigravity", "-w"])
            .output()
            .map_err(|e| format!("Security command failed: {}", e))?;
        if !output.status.success() {
            return Err("No credential in macOS Keychain".to_string());
        }
        let secret_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let payload_str = if secret_str.starts_with("go-keyring-base64:") {
            let b64_part = &secret_str["go-keyring-base64:".len()..];
            let decoded = STANDARD.decode(b64_part).map_err(|e| e.to_string())?;
            String::from_utf8(decoded).map_err(|e| e.to_string())?
        } else {
            secret_str
        };
        extract_credential_from_payload(&payload_str)
    }

    #[cfg(target_os = "linux")]
    {
        use std::process::Command;
        let output = Command::new("secret-tool")
            .args(["lookup", "service", "gemini", "username", "antigravity"])
            .output()
            .map_err(|e| format!("secret-tool failed: {}", e))?;
        if !output.status.success() {
            return Err("No credential in Linux secret-tool".to_string());
        }
        let payload_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        extract_credential_from_payload(&payload_str)
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Err("Keyring not supported on this operating system".to_string())
    }
}

/// Read refresh token from system keyring (strictly OS keyring, no stale file fallback).
pub fn read_from_system_keyring() -> Result<String, String> {
    read_from_system_keyring_only_detail().map(|c| c.refresh_token)
}

fn extract_credential_from_payload(payload_str: &str) -> Result<KeyringCredential, String> {
    let json: serde_json::Value = serde_json::from_str(payload_str)
        .map_err(|e| format!("Failed to parse keyring JSON: {}", e))?;

    let refresh_token = json
        .get("token")
        .and_then(|t| t.get("refresh_token"))
        .and_then(|v| v.as_str())
        .or_else(|| json.get("refresh_token").and_then(|v| v.as_str()))
        .map(|s| s.to_string())
        .ok_or_else(|| "Refresh token not found in keyring payload".to_string())?;

    let id_token_email = json
        .get("id_token_email")
        .and_then(|v| v.as_str())
        .or_else(|| json.get("email").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    Ok(KeyringCredential {
        refresh_token,
        id_token_email,
    })
}

fn extract_refresh_token_from_payload(payload_str: &str) -> Result<String, String> {
    extract_credential_from_payload(payload_str).map(|c| c.refresh_token)
}

/// Verify that the system keyring currently holds the expected refresh token (matching Antigravity-Manager `verify_agy_credentials`).
pub fn verify_agy_credentials(expected_rt: &str) -> Result<(), String> {
    let stored = read_from_system_keyring_only_detail()
        .map_err(|e| format!("Verification failed (read back from keyring): {}", e))?;
    if expected_rt.is_empty() || stored.refresh_token != expected_rt {
        return Err("Verification failed: stored refresh token in system keyring does not match written token".to_string());
    }
    Ok(())
}

/// Count currently running `agy` CLI processes (which hold old OAuth tokens in memory and may overwrite the system keyring when refreshing).
pub fn count_running_agy_processes() -> usize {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq agy.exe", "/NH", "/FO", "CSV"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return 0;
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        stdout
            .lines()
            .filter(|line| line.to_ascii_lowercase().contains("\"agy.exe\""))
            .count()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let Ok(out) = std::process::Command::new("pgrep")
            .args(["-x", "agy"])
            .output()
        else {
            return 0;
        };
        if !out.status.success() {
            return 0;
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
    }
}

#[cfg(unix)]
fn set_owner_only_perms(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

fn format_agy_oauth_token_json(account: &AntigravityAccount) -> Result<String, String> {
    let expiry_secs = if account.expiry_timestamp > 10_000_000_000 {
        account.expiry_timestamp / 1000
    } else {
        account.expiry_timestamp
    };
    let expiry_iso = chrono::DateTime::<Utc>::from_timestamp(expiry_secs, 0)
        .unwrap_or_else(Utc::now)
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);

    #[derive(Serialize)]
    struct AgyTokenDetail {
        access_token: String,
        token_type: String,
        refresh_token: String,
        expiry: String,
        expires_in: i64,
    }

    #[derive(Serialize)]
    struct AgyOAuthTokenFile {
        token: AgyTokenDetail,
        auth_method: String,
        id_token_email: String,
    }

    let payload = AgyOAuthTokenFile {
        token: AgyTokenDetail {
            access_token: account.access_token.clone(),
            token_type: "Bearer".to_string(),
            refresh_token: account.refresh_token.clone(),
            expiry: expiry_iso,
            expires_in: 3599,
        },
        auth_method: "consumer".to_string(),
        id_token_email: account.email.clone(),
    };

    serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to serialize agy token: {}", e))
}

fn sync_existing_standalone_fallback(home_dir: &Path, account: &AntigravityAccount) {
    let standalone_path = home_dir.join(".gemini").join("jetski-standalone-oauth-token");
    match std::fs::symlink_metadata(&standalone_path) {
        Ok(_) => {
            if let Ok(json_str) = format_agy_oauth_token_json(account) {
                if let Err(e) = std::fs::write(&standalone_path, &json_str) {
                    tracing::warn!("Failed to sync jetski-standalone-oauth-token: {}", e);
                } else {
                    #[cfg(unix)]
                    set_owner_only_perms(&standalone_path);
                }
            }
        }
        Err(_) => {}
    }
}

/// Remove stale Antigravity Desktop `credential-user-scope` marker file (CC-Switch parity).
pub fn clear_desktop_user_scope() {
    #[cfg(target_os = "windows")]
    let dir = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join("Antigravity"));
    #[cfg(target_os = "macos")]
    let dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join("Library/Application Support/Antigravity"));
    #[cfg(target_os = "linux")]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|p| p.join("Antigravity"));
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let dir: Option<PathBuf> = None;

    if let Some(dir) = dir {
        let scope_path = dir.join("credential-user-scope");
        if let Err(err) = std::fs::remove_file(&scope_path) {
            if err.kind() != std::io::ErrorKind::NotFound {
                tracing::debug!("Failed to remove credential-user-scope {:?}: {}", scope_path, err);
            }
        }
    }
}

/// Write file-based credentials matching `Antigravity-Manager` (`write_to_file_credentials_to_dir`):
/// 1. `~/.gemini/jetski-standalone-oauth-token` (primary fallback for `agy` 1.5+ and Standalone)
/// 2. `~/.gemini/antigravity-cli/antigravity-oauth-token` ONLY when `sync_agy_cli == true` (`[FIX #3728]`)
/// 3. `~/.gemini/oauth_creds.json` and `~/.gemini/google_accounts.json`
pub fn write_file_credentials_for_target(
    home_dir: &Path,
    account: &AntigravityAccount,
    sync_agy_cli: bool,
) -> Result<(), String> {
    let gemini_dir = home_dir.join(".gemini");
    if !gemini_dir.exists() {
        std::fs::create_dir_all(&gemini_dir)
            .map_err(|e| format!("Failed to create .gemini directory: {}", e))?;
    }

    let json_str = format_agy_oauth_token_json(account)?;

    // 1. Standalone / agy 1.5+ native fallback credential
    let standalone_path = gemini_dir.join("jetski-standalone-oauth-token");
    if let Err(e) = std::fs::write(&standalone_path, &json_str) {
        tracing::warn!("Failed to write jetski-standalone-oauth-token: {}", e);
    } else {
        #[cfg(unix)]
        set_owner_only_perms(&standalone_path);
    }

    // 2. CLI-specific credential file: strictly gated by sync_agy_cli ([FIX #3728]).
    // Never overwrite stale `.bak` backups or stomp CLI when switching Classic/IDE.
    if sync_agy_cli {
        let cli_dir = gemini_dir.join("antigravity-cli");
        if !cli_dir.exists() {
            std::fs::create_dir_all(&cli_dir)
                .map_err(|e| format!("Failed to create antigravity-cli directory: {}", e))?;
        }
        let agy_token_path = cli_dir.join("antigravity-oauth-token");
        std::fs::write(&agy_token_path, &json_str)
            .map_err(|e| format!("Failed to write antigravity-oauth-token: {}", e))?;
        #[cfg(unix)]
        set_owner_only_perms(&agy_token_path);
        info!(
            "Synced credentials to ~/.gemini/antigravity-cli/antigravity-oauth-token for: {}",
            account.email
        );
    }

    // 3. Gemini CLI / OAuth fallback files (`oauth_creds.json` + `google_accounts.json`)
    let expiry_ms = if account.expiry_timestamp > 10_000_000_000 {
        account.expiry_timestamp
    } else {
        account.expiry_timestamp * 1000
    };

    #[derive(Serialize)]
    struct OAuthCredsFile {
        access_token: String,
        refresh_token: String,
        token_type: String,
        expiry_date: i64,
        scope: String,
    }

    let creds = OAuthCredsFile {
        access_token: account.access_token.clone(),
        refresh_token: account.refresh_token.clone(),
        token_type: "Bearer".to_string(),
        expiry_date: expiry_ms,
        scope: "openid https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs https://www.googleapis.com/auth/aicode".to_string(),
    };

    let creds_path = gemini_dir.join("oauth_creds.json");
    let creds_str = serde_json::to_string_pretty(&creds)
        .map_err(|e| format!("Failed to serialize oauth_creds: {}", e))?;
    std::fs::write(&creds_path, creds_str)
        .map_err(|e| format!("Failed to write oauth_creds.json: {}", e))?;
    #[cfg(unix)]
    set_owner_only_perms(&creds_path);

    #[derive(Serialize)]
    struct GoogleAccountsFile {
        active: String,
        old: Vec<String>,
    }

    let accounts_info = GoogleAccountsFile {
        active: account.email.clone(),
        old: vec![],
    };

    let accounts_path = gemini_dir.join("google_accounts.json");
    if let Ok(accounts_str) = serde_json::to_string_pretty(&accounts_info) {
        let _ = std::fs::write(&accounts_path, accounts_str);
        #[cfg(unix)]
        set_owner_only_perms(&accounts_path);
    }

    info!("Synced credentials to ~/.gemini/oauth_creds.json for: {}", account.email);
    Ok(())
}

/// Write Antigravity CLI (agy) file credentials:
/// `~/.gemini/antigravity-cli/antigravity-oauth-token` and `~/.gemini/jetski-standalone-oauth-token`.
pub fn write_agy_cli_credentials(home_dir: &Path, account: &AntigravityAccount) -> Result<(), String> {
    write_file_credentials_for_target(home_dir, account, true)
}

/// Read ONLY live active CLI file credentials (`jetski-standalone-oauth-token` or
/// `~/.gemini/antigravity-cli/antigravity-oauth-token`).
/// Never treats stale `.bak` backup files as the live active CLI account.
pub fn read_live_agy_file_credentials(home_dir: &Path) -> Option<KeyringCredential> {
    let gemini_dir = home_dir.join(".gemini");
    let live_paths = [
        gemini_dir.join("jetski-standalone-oauth-token"),
        gemini_dir.join("antigravity-cli").join("antigravity-oauth-token"),
    ];
    for path in live_paths {
        if !path.exists() {
            continue;
        }
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(cred) = extract_credential_from_payload(&content) {
                if !cred.refresh_token.trim().is_empty() {
                    return Some(cred);
                }
            }
        }
    }
    None
}

/// Scan Antigravity CLI native and backup credential files (used for account import/discovery only).
pub fn read_antigravity_cli_credentials(home_dir: &Path) -> Option<String> {
    if let Some(live) = read_live_agy_file_credentials(home_dir) {
        return Some(live.refresh_token);
    }
    let cli_dir = home_dir.join(".gemini").join("antigravity-cli");
    for filename in [
        "antigravity-oauth-token.antigravity.bak",
        "antigravity-oauth-token.bak",
    ] {
        let path = cli_dir.join(filename);
        if !path.exists() {
            continue;
        }
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(rt) = extract_refresh_token_from_payload(&content) {
                if !rt.trim().is_empty() {
                    return Some(rt);
                }
            }
        }
    }
    None
}

/// Write file credentials (`sync_agy_cli = false`): `~/.gemini/jetski-standalone-oauth-token`,
/// `~/.gemini/oauth_creds.json`, and `~/.gemini/google_accounts.json`.
pub fn write_file_credentials(home_dir: &Path, account: &AntigravityAccount) -> Result<(), String> {
    write_file_credentials_for_target(home_dir, account, false)
}

/// Read refresh token from `~/.gemini/oauth_creds.json`.
pub fn read_file_credentials(home_dir: &Path) -> Result<String, String> {
    let creds_path = home_dir.join(".gemini").join("oauth_creds.json");
    if !creds_path.exists() {
        return Err(format!("File not found: {}", creds_path.display()));
    }

    let content = std::fs::read_to_string(&creds_path)
        .map_err(|e| format!("Failed to read oauth_creds.json: {}", e))?;

    let json: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse oauth_creds.json: {}", e))?;

    json.get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Refresh token not found in oauth_creds.json".to_string())
}

// ---------------------------------------------------------------------------
// Store & Account Lifecycle
// ---------------------------------------------------------------------------

pub fn store_path(app_data: &Path) -> PathBuf {
    app_data.join("antigravity_accounts.json")
}

pub fn load_store(app_data: &Path) -> AntigravityStore {
    let path = store_path(app_data);
    if !path.exists() {
        return AntigravityStore::default();
    }
    let mut store: AntigravityStore = match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => AntigravityStore::default(),
    };
    // Auto-heal false 403s caused by previous sandbox domain endpoint bug and normalize subscription tiers
    for acc in &mut store.accounts {
        acc.ensure_subscription_tier();
        if let Some(quota) = &mut acc.quota {
            if quota.is_forbidden {
                if let Some(reason) = &quota.forbidden_reason {
                    if reason.contains("The caller does not have permission") && !reason.contains("TOS_VIOLATION") {
                        quota.is_forbidden = false;
                        quota.forbidden_reason = None;
                    }
                }
            }
        }
    }
    store
}

pub fn save_store(app_data: &Path, store: &AntigravityStore) -> Result<(), String> {
    let path = store_path(app_data);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let s = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Failed to serialize antigravity store: {}", e))?;
    std::fs::write(&path, s)
        .map_err(|e| format!("Failed to write antigravity store: {}", e))?;
    Ok(())
}

/// Ensure that the account's token is fresh, refreshing if needed.
pub fn ensure_fresh_token(account: &mut AntigravityAccount) -> Result<(), String> {
    if account.is_token_expiring() {
        info!("Token expiring for {}, refreshing...", account.email);
        let (new_access, expires_in) = refresh_access_token(&account.refresh_token)?;
        account.access_token = new_access;
        account.expiry_timestamp = Utc::now().timestamp() + expires_in;
    }
    Ok(())
}

/// Create or update an account from a refresh token.
/// Refreshes token, queries user info, project & tier, and quota.
pub fn build_account_from_refresh_token(
    refresh_token: &str,
    existing_id: Option<String>,
    label: Option<String>,
) -> Result<AntigravityAccount, String> {
    let (access_token, expires_in) = refresh_access_token(refresh_token)?;
    let expiry_timestamp = Utc::now().timestamp() + expires_in;

    let user_info = fetch_user_info(&access_token)?;
    let (project_id, tier, raw_tier) = fetch_project_and_tier_with_raw(&access_token);
    let mut quota = fetch_quota(&access_token, project_id.as_deref(), None).ok();
    if let Some(q) = &mut quota {
        if let Some(t) = &tier {
            q.subscription_tier = Some(t.clone());
        }
        if let Some(rt) = raw_tier {
            q.raw_tier = Some(rt);
        }
    }

    let id = existing_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut account = AntigravityAccount::new(id, user_info.email, access_token, refresh_token.to_string(), expiry_timestamp);
    account.name = user_info.name;
    account.picture = user_info.picture;
    account.project_id = project_id;
    account.tier = tier;
    account.quota = quota;
    account.custom_label = label;
    account.ensure_subscription_tier();

    Ok(account)
}

#[derive(Debug, Clone)]
pub struct ImportedOAuthState {
    pub refresh_token: String,
    pub is_gcp_tos: bool,
    pub project_id: Option<String>,
}

/// Protobuf Varint writer
pub fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut buf = Vec::new();
    while value >= 0x80 {
        buf.push(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
    buf.push(value as u8);
    buf
}

/// Encode a length-delimited Protobuf field (wire_type = 2)
pub fn encode_len_delim_field(field_num: u32, data: &[u8]) -> Vec<u8> {
    let tag = (field_num << 3) | 2;
    let mut f = encode_varint(tag as u64);
    f.extend(encode_varint(data.len() as u64));
    f.extend_from_slice(data);
    f
}

/// Encode a UTF-8 string Protobuf field (wire_type = 2)
pub fn encode_string_field(field_num: u32, value: &str) -> Vec<u8> {
    encode_len_delim_field(field_num, value.as_bytes())
}

/// Encode a Varint Protobuf field (wire_type = 0)
pub fn encode_varint_field(field_num: u32, value: u64) -> Vec<u8> {
    let tag = field_num << 3;
    let mut f = encode_varint(tag as u64);
    f.extend(encode_varint(value));
    f
}

/// Create OAuthTokenInfo binary payload (matching Antigravity-Manager `create_oauth_info`)
pub fn create_oauth_info(
    access_token: &str,
    refresh_token: &str,
    expiry: i64,
    is_gcp_tos: bool,
) -> Vec<u8> {
    let mut info = Vec::new();
    info.extend(encode_string_field(1, access_token));
    info.extend(encode_string_field(2, "Bearer"));
    info.extend(encode_string_field(3, refresh_token));

    let mut timestamp_data = encode_varint_field(1, expiry as u64);
    timestamp_data.extend(encode_varint_field(2, 0));
    info.extend(encode_len_delim_field(4, &timestamp_data));

    if is_gcp_tos {
        info.extend(encode_varint_field(6, 1));
    }
    info
}

fn create_unified_topic_row_entry(sentinel_key: &str, payload: &[u8]) -> Vec<u8> {
    use base64::{engine::general_purpose, Engine as _};
    let encoded_payload = general_purpose::STANDARD.encode(payload);
    let row = encode_string_field(1, &encoded_payload);

    let mut entry = Vec::new();
    entry.extend(encode_string_field(1, sentinel_key));
    entry.extend(encode_len_delim_field(2, &row));
    entry
}

/// Update or create a Unified State Topic entry (`Topic.data` map entry)
pub fn create_unified_topic_entry(
    existing_outer_b64: Option<&str>,
    sentinel_key: &str,
    payload: &[u8],
) -> String {
    use base64::{engine::general_purpose, Engine as _};

    let mut topic_bytes = Vec::new();
    if let Some(existing_b64) = existing_outer_b64 {
        if let Ok(existing_blob) = general_purpose::STANDARD.decode(existing_b64.trim()) {
            let mut offset = 0;
            while offset < existing_blob.len() {
                let Ok((tag, new_offset)) = read_varint(&existing_blob, offset) else {
                    break;
                };
                let wire_type = (tag & 7) as u8;
                let field_num = (tag >> 3) as u32;
                let Ok(next_offset) = skip_field(&existing_blob, new_offset, wire_type) else {
                    break;
                };

                let mut should_keep = true;
                if field_num == 1 && wire_type == 2 {
                    if let Ok((length, content_offset)) = read_varint(&existing_blob, new_offset) {
                        let length = length as usize;
                        if content_offset + length <= existing_blob.len() {
                            let entry_blob = &existing_blob[content_offset..content_offset + length];
                            if let Ok(Some(key_bytes)) = find_field(entry_blob, 1) {
                                if key_bytes.as_slice() == sentinel_key.as_bytes() {
                                    should_keep = false;
                                }
                            }
                        }
                    }
                }

                if should_keep {
                    topic_bytes.extend_from_slice(&existing_blob[offset..next_offset]);
                }
                offset = next_offset;
            }
        }
    }

    let entry = create_unified_topic_row_entry(sentinel_key, payload);
    topic_bytes.extend(encode_len_delim_field(1, &entry));
    general_purpose::STANDARD.encode(&topic_bytes)
}

/// Remove a sentinel key from a Unified State Topic entry (`Topic.data` map entry)
pub fn remove_unified_topic_entry(
    existing_outer_b64: Option<&str>,
    sentinel_key: &str,
) -> Option<String> {
    use base64::{engine::general_purpose, Engine as _};

    let existing_b64 = existing_outer_b64?;
    let existing_blob = general_purpose::STANDARD.decode(existing_b64.trim()).ok()?;
    let mut topic_bytes = Vec::new();
    let mut offset = 0;

    while offset < existing_blob.len() {
        let (tag, new_offset) = read_varint(&existing_blob, offset).ok()?;
        let wire_type = (tag & 7) as u8;
        let field_num = (tag >> 3) as u32;
        let next_offset = skip_field(&existing_blob, new_offset, wire_type).ok()?;

        let mut should_keep = true;
        if field_num == 1 && wire_type == 2 {
            let (length, content_offset) = read_varint(&existing_blob, new_offset).ok()?;
            let length = length as usize;
            if content_offset + length <= existing_blob.len() {
                let entry_blob = &existing_blob[content_offset..content_offset + length];
                if let Ok(Some(key_bytes)) = find_field(entry_blob, 1) {
                    if key_bytes.as_slice() == sentinel_key.as_bytes() {
                        should_keep = false;
                    }
                }
            }
        }

        if should_keep {
            topic_bytes.extend_from_slice(&existing_blob[offset..next_offset]);
        }
        offset = next_offset;
    }

    if topic_bytes.is_empty() {
        None
    } else {
        Some(general_purpose::STANDARD.encode(&topic_bytes))
    }
}

/// Inject OAuth token and user status into a `state.vscdb` SQLite database (matching Antigravity-Manager `db::inject_token`)
pub fn inject_token_to_db(db_path: &Path, account: &AntigravityAccount) -> Result<(), String> {
    let conn = rusqlite::Connection::open(db_path)
        .map_err(|e| format!("Failed to open database {:?}: {}", db_path, e))?;
    let _ = conn.busy_timeout(Duration::from_millis(2000));

    let email_lower = account.email.trim().to_ascii_lowercase();
    let is_personal_domain = email_lower.ends_with("@gmail.com")
        || email_lower.ends_with("@outlook.com")
        || email_lower.ends_with("@hotmail.com")
        || email_lower.ends_with("@qq.com")
        || email_lower.ends_with("@163.com");
    let is_gcp_tos = !is_personal_domain && account.get_tier() == "ENTERPRISE";

    let existing_oauth_entry: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = ?",
            ["antigravityUnifiedStateSync.oauthToken"],
            |row| row.get(0),
        )
        .ok();
    let oauth_info = create_oauth_info(
        &account.access_token,
        &account.refresh_token,
        account.expiry_timestamp,
        is_gcp_tos,
    );
    let new_oauth_entry = create_unified_topic_entry(
        existing_oauth_entry.as_deref(),
        "oauthTokenInfoSentinelKey",
        &oauth_info,
    );
    conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)",
        ["antigravityUnifiedStateSync.oauthToken", &new_oauth_entry],
    )
    .map_err(|e| format!("Failed to write oauthToken to DB: {}", e))?;

    let existing_user_status: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = ?",
            ["antigravityUnifiedStateSync.userStatus"],
            |row| row.get(0),
        )
        .ok();
    let user_email_proto = [
        encode_string_field(3, &account.email),
        encode_string_field(7, &account.email),
    ]
    .concat();
    let new_user_status = create_unified_topic_entry(
        existing_user_status.as_deref(),
        "userStatusSentinelKey",
        &user_email_proto,
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)",
        ["antigravityUnifiedStateSync.userStatus", &new_user_status],
    );

    let existing_enterprise_prefs: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = ?",
            ["antigravityUnifiedStateSync.enterprisePreferences"],
            |row| row.get(0),
        )
        .ok();
    let normalized_project_id = account
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());

    match normalized_project_id {
        Some(pid) => {
            let project_proto = encode_string_field(3, pid);
            let new_enterprise_prefs = create_unified_topic_entry(
                existing_enterprise_prefs.as_deref(),
                "enterpriseGcpProjectId",
                &project_proto,
            );
            let _ = conn.execute(
                "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)",
                [
                    "antigravityUnifiedStateSync.enterprisePreferences",
                    &new_enterprise_prefs,
                ],
            );
        }
        None => {
            if let Some(updated) = remove_unified_topic_entry(
                existing_enterprise_prefs.as_deref(),
                "enterpriseGcpProjectId",
            ) {
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)",
                    [
                        "antigravityUnifiedStateSync.enterprisePreferences",
                        &updated,
                    ],
                );
            } else {
                let _ = conn.execute(
                    "DELETE FROM ItemTable WHERE key = ?",
                    ["antigravityUnifiedStateSync.enterprisePreferences"],
                );
            }
        }
    }

    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)",
        ["antigravityOnboarding", "true"],
    );
    let _ = conn.execute(
        "DELETE FROM ItemTable WHERE key = ?",
        ["jetskiStateSync.agentManagerInitState"],
    );

    info!(
        "Injected OAuth token into state.vscdb {:?} for {}",
        db_path, account.email
    );
    Ok(())
}

/// Write serviceMachineId into `state.vscdb` ItemTable
pub fn write_service_machine_id_to_db(db_path: &Path, service_machine_id: &str) -> Result<(), String> {
    if !db_path.exists() {
        return Ok(());
    }
    let conn = rusqlite::Connection::open(db_path)
        .map_err(|e| format!("Failed to open DB {:?}: {}", db_path, e))?;
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES ('storage.serviceMachineId', ?1)",
        rusqlite::params![service_machine_id],
    );
    Ok(())
}

/// Protobuf Varint reader
pub fn read_varint(data: &[u8], offset: usize) -> Result<(u64, usize), String> {
    let mut result = 0u64;
    let mut shift = 0;
    let mut pos = offset;

    loop {
        if pos >= data.len() {
            return Err("incomplete_data".to_string());
        }
        let byte = data[pos];
        result |= ((byte & 0x7F) as u64) << shift;
        pos += 1;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
    }

    Ok((result, pos))
}

/// Skip Protobuf Field
pub fn skip_field(data: &[u8], offset: usize, wire_type: u8) -> Result<usize, String> {
    match wire_type {
        0 => {
            let (_, new_offset) = read_varint(data, offset)?;
            Ok(new_offset)
        }
        1 => Ok(offset + 8),
        2 => {
            let (length, content_offset) = read_varint(data, offset)?;
            Ok(content_offset + length as usize)
        }
        5 => Ok(offset + 4),
        _ => Err(format!("unknown_wire_type: {}", wire_type)),
    }
}

/// Find first instance of specified Protobuf field content (Length-Delimited only)
pub fn find_field(data: &[u8], target_field: u32) -> Result<Option<Vec<u8>>, String> {
    let mut offset = 0;
    while offset < data.len() {
        let (tag, new_offset) = match read_varint(data, offset) {
            Ok(v) => v,
            Err(_) => break,
        };
        let wire_type = (tag & 7) as u8;
        let field_num = (tag >> 3) as u32;

        if field_num == target_field && wire_type == 2 {
            let (length, content_offset) = read_varint(data, new_offset)?;
            let length = length as usize;
            if content_offset + length <= data.len() {
                return Ok(Some(data[content_offset..content_offset + length].to_vec()));
            }
        }
        offset = skip_field(data, new_offset, wire_type)?;
    }
    Ok(None)
}

/// Find all instances of specified Protobuf field content (Length-Delimited only)
pub fn find_all_fields(data: &[u8], target_field: u32) -> Vec<Vec<u8>> {
    let mut results = Vec::new();
    let mut offset = 0;
    while offset < data.len() {
        let (tag, new_offset) = match read_varint(data, offset) {
            Ok(v) => v,
            Err(_) => break,
        };
        let wire_type = (tag & 7) as u8;
        let field_num = (tag >> 3) as u32;

        if field_num == target_field && wire_type == 2 {
            if let Ok((length, content_offset)) = read_varint(data, new_offset) {
                let length = length as usize;
                if content_offset + length <= data.len() {
                    results.push(data[content_offset..content_offset + length].to_vec());
                }
            }
        }
        if let Ok(next) = skip_field(data, new_offset, wire_type) {
            offset = next;
        } else {
            break;
        }
    }
    results
}

/// Find varint field
pub fn find_varint_field(data: &[u8], target_field: u32) -> Result<Option<u64>, String> {
    let mut offset = 0;
    while offset < data.len() {
        let (tag, new_offset) = read_varint(data, offset)?;
        let wire_type = (tag & 7) as u8;
        let field_num = (tag >> 3) as u32;

        if field_num == target_field && wire_type == 0 {
            let (value, _) = read_varint(data, new_offset)?;
            return Ok(Some(value));
        }
        offset = skip_field(data, new_offset, wire_type)?;
    }
    Ok(None)
}

/// Decode a unified state entry payload matching target sentinel key
pub fn decode_unified_state_payload(outer_b64: &str, target_sentinel_key: &str) -> Result<Vec<u8>, String> {
    use base64::{engine::general_purpose, Engine as _};

    let outer_blob = general_purpose::STANDARD
        .decode(outer_b64.trim())
        .map_err(|e| format!("Outer Base64 decoding failed: {}", e))?;

    // Check all data entries in Topic (Field 1)
    let data_entries = find_all_fields(&outer_blob, 1);
    for entry in data_entries {
        if let Ok(Some(key_bytes)) = find_field(&entry, 1) {
            if let Ok(key_str) = std::str::from_utf8(&key_bytes) {
                if key_str == target_sentinel_key {
                    if let Ok(Some(row_blob)) = find_field(&entry, 2) {
                        if let Ok(Some(encoded_payload)) = find_field(&row_blob, 1) {
                            if let Ok(encoded_str) = std::str::from_utf8(&encoded_payload) {
                                if let Ok(decoded) = general_purpose::STANDARD.decode(encoded_str.trim()) {
                                    return Ok(decoded);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Fallback: Legacy nested format (Outer F1 -> Inner F1 sentinel key, Inner F2 payload)
    if let Ok(Some(inner_blob)) = find_field(&outer_blob, 1) {
        if let Ok(Some(key_bytes)) = find_field(&inner_blob, 1) {
            if let Ok(key_str) = std::str::from_utf8(&key_bytes) {
                if key_str == target_sentinel_key {
                    if let Ok(Some(payload)) = find_field(&inner_blob, 2) {
                        if let Ok(decoded) = general_purpose::STANDARD.decode(&payload) {
                            return Ok(decoded);
                        }
                        return Ok(payload);
                    }
                }
            }
        }
    }

    Err(format!("Sentinel key '{}' not found in unified state entry", target_sentinel_key))
}

/// Extract enterprise GCP project ID from SQLite database connection if configured
pub fn extract_enterprise_project_id_from_conn(conn: &rusqlite::Connection) -> Result<Option<String>, String> {
    let entry_b64: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = ?",
            ["antigravityUnifiedStateSync.enterprisePreferences"],
            |row| row.get(0),
        )
        .ok();

    let Some(entry_b64) = entry_b64 else {
        return Ok(None);
    };

    let payload = match decode_unified_state_payload(&entry_b64, "enterpriseGcpProjectId") {
        Ok(p) => p,
        Err(_) => return Ok(None),
    };

    let Some(project_bytes) = find_field(&payload, 3).map_err(|e| e.to_string())? else {
        return Ok(None);
    };

    let project_id = String::from_utf8(project_bytes)
        .map_err(|_| "enterpriseGcpProjectId is not UTF-8 encoded".to_string())?;
    let trimmed = project_id.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_string()))
    }
}

/// Extract OAuth credentials and tokens from a SQLite state database (state.vscdb)
pub fn extract_oauth_state_from_file(db_path: &Path) -> Result<ImportedOAuthState, String> {
    use base64::{engine::general_purpose, Engine as _};

    if !db_path.exists() {
        return Err(format!("Database file not found: {:?}", db_path));
    }

    let conn = rusqlite::Connection::open(db_path)
        .map_err(|e| format!("Failed to open SQLite database {:?}: {}", db_path, e))?;

    // 1. Try new format (antigravityUnifiedStateSync.oauthToken)
    let new_format_data: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = ?",
            ["antigravityUnifiedStateSync.oauthToken"],
            |row| row.get(0),
        )
        .ok();

    if let Some(outer_b64) = new_format_data {
        if let Ok(oauth_info_blob) = decode_unified_state_payload(&outer_b64, "oauthTokenInfoSentinelKey") {
            let refresh_bytes = find_field(&oauth_info_blob, 3)?
                .ok_or_else(|| "Refresh Token not found in OAuthInfo (Field 3)".to_string())?;
            let refresh_token = String::from_utf8(refresh_bytes)
                .map_err(|_| "Refresh Token is not valid UTF-8".to_string())?;
            let is_gcp_tos = find_varint_field(&oauth_info_blob, 6)?.unwrap_or(1) != 0;
            let project_id = extract_enterprise_project_id_from_conn(&conn)?;

            return Ok(ImportedOAuthState {
                refresh_token,
                is_gcp_tos,
                project_id,
            });
        }
    }

    // 2. Try old format (jetskiStateSync.agentManagerInitState)
    let old_data: Option<String> = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = ?",
            ["jetskiStateSync.agentManagerInitState"],
            |row| row.get(0),
        )
        .ok();

    if let Some(current_data) = old_data {
        let blob = general_purpose::STANDARD
            .decode(&current_data)
            .map_err(|e| format!("Base64 decoding failed: {}", e))?;

        let oauth_data = find_field(&blob, 6)?
            .ok_or_else(|| "OAuth data not found in Field 6".to_string())?;

        let refresh_bytes = find_field(&oauth_data, 3)?
            .ok_or_else(|| "Refresh Token not found in Field 3".to_string())?;

        let refresh_token = String::from_utf8(refresh_bytes)
            .map_err(|_| "Refresh Token is not valid UTF-8".to_string())?;

        return Ok(ImportedOAuthState {
            refresh_token,
            is_gcp_tos: true,
            project_id: extract_enterprise_project_id_from_conn(&conn)?,
        });
    }

    Err("Login credentials not found in database".to_string())
}

/// Get all candidate state database paths for Antigravity IDE (`Some("ide")`),
/// Antigravity Classic (`Some("classic")`), or both (`None`).
pub fn get_all_candidate_db_paths(target_ide: Option<&str>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let folder_names: &[&str] = match target_ide {
        Some("ide") => &["Antigravity IDE", "antigravity-ide", "antigravity_ide"],
        Some("classic") | Some("code") => &["Antigravity"],
        _ => &["Antigravity IDE", "antigravity-ide", "antigravity_ide", "Antigravity"],
    };

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            for folder_name in folder_names {
                paths.push(
                    PathBuf::from(&appdata)
                        .join(folder_name)
                        .join("User")
                        .join("globalStorage")
                        .join("state.vscdb"),
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = crate::paths::home_dir() {
            for folder_name in folder_names {
                paths.push(home.join(format!(
                    "Library/Application Support/{}/User/globalStorage/state.vscdb",
                    folder_name
                )));
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(home) = crate::paths::home_dir() {
            for folder_name in folder_names {
                paths.push(home.join(format!(
                    ".config/{}/User/globalStorage/state.vscdb",
                    folder_name
                )));
            }
        }
    }

    paths
}

/// Extract refresh token from database file
pub fn extract_refresh_token_from_file(db_path: &Path) -> Result<String, String> {
    extract_oauth_state_from_file(db_path).map(|s| s.refresh_token)
}

/// Get active refresh token from candidate DBs for the given target (`Some("ide")`, `Some("classic")`, or `None`)
pub fn get_refresh_token_from_db(target_ide: Option<&str>) -> Result<String, String> {
    for db_path in get_all_candidate_db_paths(target_ide) {
        if db_path.exists() {
            if let Ok(token) = extract_refresh_token_from_file(&db_path) {
                if !token.is_empty() {
                    return Ok(token);
                }
            }
        }
    }
    Err("Login state data not found in any database path".to_string())
}

fn find_refresh_token_in_map(obj: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    for key in ["refresh_token", "refreshToken", "token", "rt"] {
        if let Some(v) = obj.get(key).and_then(|v| v.as_str()) {
            let t = v.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// Parse and extract refresh tokens from arbitrary text (supports JSON arrays, objects, or raw token streams)
pub fn extract_tokens_from_text(input: &str) -> Vec<String> {
    let mut trimmed = input.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    // Strip markdown code fences if wrapped in ```json ... ``` or ``` ... ```
    if trimmed.starts_with("```") {
        if let Some(pos) = trimmed.find('\n') {
            trimmed = &trimmed[pos + 1..];
        }
        if let Some(pos) = trimmed.rfind("```") {
            trimmed = &trimmed[..pos];
        }
        trimmed = trimmed.trim();
    }

    // 1. Try parsing JSON
    if (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('{') && trimmed.ends_with('}'))
    {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let mut tokens = Vec::new();

            if let Some(arr) = val.as_array() {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        let s = s.trim();
                        if s.starts_with("1//") {
                            tokens.push(s.to_string());
                        }
                    } else if let Some(obj) = item.as_object() {
                        if let Some(rt) = find_refresh_token_in_map(obj) {
                            if rt.starts_with("1//") {
                                tokens.push(rt);
                            }
                        }
                    }
                }
            } else if let Some(obj) = val.as_object() {
                if let Some(rt) = find_refresh_token_in_map(obj) {
                    if rt.starts_with("1//") {
                        tokens.push(rt);
                    }
                }
            }
            if !tokens.is_empty() {
                let mut unique = Vec::new();
                let mut set = std::collections::HashSet::new();
                for t in tokens {
                    if set.insert(t.clone()) {
                        unique.push(t);
                    }
                }
                return unique;
            }
        }
    }

    // 2. Regex / pattern scan for 1//[a-zA-Z0-9_\-]+
    let mut tokens = Vec::new();
    let mut set = std::collections::HashSet::new();
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        if &bytes[i..i + 3] == b"1//" {
            let start = i;
            let mut end = i + 3;
            while end < bytes.len() {
                let b = bytes[end];
                if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                    end += 1;
                } else {
                    break;
                }
            }
            if end - start >= 20 {
                if let Ok(token_str) = std::str::from_utf8(&bytes[start..end]) {
                    let s = token_str.to_string();
                    if set.insert(s.clone()) {
                        tokens.push(s);
                    }
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }

    tokens
}

/// Import account from custom database path
pub fn import_from_custom_db_path(path: &Path) -> Result<AntigravityAccount, String> {
    let oauth_state = extract_oauth_state_from_file(path)?;
    let mut account = build_account_from_refresh_token(
        &oauth_state.refresh_token,
        None,
        Some("自定义 DB 导入".to_string()),
    )?;
    if oauth_state.project_id.is_some() && account.project_id.is_none() {
        account.project_id = oauth_state.project_id;
    }
    Ok(account)
}

/// Import accounts from V1 / legacy backup directory (~/.antigravity-agent or ~/.antigravity)
pub fn import_from_v1_backup(home_dir: &Path) -> Result<Vec<AntigravityAccount>, String> {
    use base64::{engine::general_purpose, Engine as _};

    let mut imported = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let dirs_to_check = [
        home_dir.join(".antigravity-agent"),
        home_dir.join(".antigravity"),
    ];

    for base_dir in dirs_to_check {
        if !base_dir.exists() {
            continue;
        }

        for index_name in &["antigravity_accounts.json", "accounts.json"] {
            let index_path = base_dir.join(index_name);
            if !index_path.exists() {
                continue;
            }

            let Ok(content) = std::fs::read_to_string(&index_path) else { continue };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) else { continue };

            let accounts_map = if let Some(map) = val.as_object() {
                if let Some(accs) = map.get("accounts").and_then(|v| v.as_object()) {
                    accs
                } else {
                    map
                }
            } else {
                continue;
            };

            for (_id, acc_info) in accounts_map {
                if !acc_info.is_object() {
                    continue;
                }
                let target_file = acc_info.get("backup_file").or_else(|| acc_info.get("data_file")).and_then(|v| v.as_str());
                let Some(file_str) = target_file else { continue };
                let mut target_path = PathBuf::from(file_str);
                if !target_path.exists() {
                    target_path = base_dir.join(target_path.file_name().unwrap_or_default());
                }
                if !target_path.exists() {
                    target_path = base_dir.join("backups").join(target_path.file_name().unwrap_or_default());
                }
                if !target_path.exists() {
                    target_path = base_dir.join("accounts").join(target_path.file_name().unwrap_or_default());
                }
                if !target_path.exists() {
                    continue;
                }

                let Ok(file_content) = std::fs::read_to_string(&target_path) else { continue };
                let Ok(data_val) = serde_json::from_str::<serde_json::Value>(&file_content) else { continue };

                let mut rt_opt = None;
                if let Some(token_data) = data_val.get("token") {
                    if let Some(rt) = token_data.get("refresh_token").and_then(|v| v.as_str()) {
                        rt_opt = Some(rt.to_string());
                    }
                }
                if rt_opt.is_none() {
                    if let Some(state_b64) = data_val.get("jetskiStateSync.agentManagerInitState").and_then(|v| v.as_str()) {
                        if let Ok(blob) = general_purpose::STANDARD.decode(state_b64) {
                            if let Ok(Some(oauth_data)) = find_field(&blob, 6) {
                                if let Ok(Some(refresh_bytes)) = find_field(&oauth_data, 3) {
                                    if let Ok(rt) = String::from_utf8(refresh_bytes) {
                                        rt_opt = Some(rt);
                                    }
                                }
                            }
                        }
                    }
                }

                if let Some(rt) = rt_opt {
                    if !rt.is_empty() && seen.insert(rt.clone()) {
                        if let Ok(acc) = build_account_from_refresh_token(&rt, None, Some("旧版数据导入".to_string())) {
                            imported.push(acc);
                        }
                    }
                }
            }
        }
    }

    if imported.is_empty() {
        return Err("未找到旧版数据备份文件".to_string());
    }

    Ok(imported)
}

/// Scan all local sources (candidate IDE state databases, System Keyring, CLI directories, and legacy backups)
pub fn import_all_local_accounts(home_dir: &Path) -> Result<Vec<AntigravityAccount>, String> {
    let mut imported = Vec::new();
    let mut seen_tokens = std::collections::HashSet::new();

    // 1. Candidate DB paths (Antigravity IDE & Antigravity state.vscdb)
    for db_path in get_all_candidate_db_paths(None) {
        if db_path.exists() {
            if let Ok(oauth_state) = extract_oauth_state_from_file(&db_path) {
                let rt = oauth_state.refresh_token;
                if !rt.is_empty() && seen_tokens.insert(rt.clone()) {
                    let label = if db_path.to_string_lossy().contains("IDE")
                        || db_path.to_string_lossy().contains("-ide")
                    {
                        "Antigravity IDE"
                    } else {
                        "Antigravity APP"
                    };
                    if let Ok(mut acc) = build_account_from_refresh_token(&rt, None, Some(label.to_string())) {
                        if oauth_state.project_id.is_some() && acc.project_id.is_none() {
                            acc.project_id = oauth_state.project_id;
                        }
                        imported.push(acc);
                    }
                }
            }
        }
    }

    // 2. Antigravity CLI (~/.gemini/antigravity-cli/antigravity-oauth-token)
    if let Some(rt) = read_antigravity_cli_credentials(home_dir) {
        if !rt.is_empty() && seen_tokens.insert(rt.clone()) {
            if let Ok(acc) = build_account_from_refresh_token(&rt, None, Some("Antigravity CLI".to_string())) {
                imported.push(acc);
            }
        }
    }

    // 3. Keyring
    if let Ok(rt) = read_from_system_keyring() {
        if !rt.is_empty() && seen_tokens.insert(rt.clone()) {
            if let Ok(acc) = build_account_from_refresh_token(&rt, None, Some("系统凭据导入".to_string())) {
                imported.push(acc);
            }
        }
    }

    // 4. ~/.gemini/oauth_creds.json
    if let Ok(rt) = read_file_credentials(home_dir) {
        if !rt.is_empty() && seen_tokens.insert(rt.clone()) {
            if let Ok(acc) = build_account_from_refresh_token(&rt, None, Some("文件凭据导入".to_string())) {
                imported.push(acc);
            }
        }
    }

    // 5. Antigravity Manager directory (~/.antigravity_tools)
    if let Ok(mgr_accs) = import_from_antigravity_manager(home_dir) {
        for acc in mgr_accs {
            if seen_tokens.insert(acc.refresh_token.clone()) {
                imported.push(acc);
            }
        }
    }

    // 6. V1 backup (~/.antigravity-agent)
    if let Ok(v1_accs) = import_from_v1_backup(home_dir) {
        for acc in v1_accs {
            if seen_tokens.insert(acc.refresh_token.clone()) {
                imported.push(acc);
            }
        }
    }

    if imported.is_empty() {
        return Err("未在本地系统 Keyring、IDE 数据库或历史文件中找到已登录账号".to_string());
    }

    Ok(imported)
}

/// Import active account from local machine (Antigravity IDE state.vscdb, CLI token, Windows Credential Manager, or ~/.gemini/oauth_creds.json).
pub fn import_from_local_system(home_dir: &Path) -> Result<AntigravityAccount, String> {
    let refresh_token = get_refresh_token_from_db(None)
        .or_else(|_| read_antigravity_cli_credentials(home_dir).ok_or_else(|| "no cli token".to_string()))
        .or_else(|_| read_from_system_keyring())
        .or_else(|_| read_file_credentials(home_dir))?;

    let mut account = build_account_from_refresh_token(&refresh_token, None, Some("本机导入".to_string()))?;
    account.is_active = true;
    Ok(account)
}

/// Check if auto refresh is due based on last refresh time and configured interval (minutes).
pub fn is_auto_refresh_due(last_refresh_time: Option<&str>, interval_minutes: u32) -> bool {
    if interval_minutes == 0 {
        return false;
    }
    let Some(last_str) = last_refresh_time else {
        return true;
    };
    let Ok(last_dt) = chrono::DateTime::parse_from_rfc3339(last_str) else {
        return true;
    };
    let now = chrono::Utc::now();
    let elapsed = now.signed_duration_since(last_dt);
    elapsed.num_minutes() >= interval_minutes as i64
}

/// Refresh all account quotas concurrently, matching Antigravity-Manager v4.9.8 `refresh_all_quotas_logic`.
/// Always queries `loadCodeAssist` (`fetch_project_and_tier`) so subscription tier (`FREE` vs `PRO` vs `ULTRA`)
/// is always authoritative and self-heals any stale tier values.
/// Returns the count of successfully refreshed accounts.
pub fn refresh_all_quotas(store: &mut AntigravityStore) -> usize {
    if store.accounts.is_empty() {
        return 0;
    }
    let mut success_count = 0;
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for acc in &mut store.accounts {
            handles.push(s.spawn(move || {
                // Skip accounts that are already known to be forbidden due to TOS violation
                if let Some(quota) = &acc.quota {
                    if quota.is_forbidden {
                        if let Some(reason) = &quota.forbidden_reason {
                            if reason.contains("TOS_VIOLATION") || reason.contains("violation of Terms of Service") {
                                return false;
                            }
                        }
                    }
                }
                if let Ok(()) = ensure_fresh_token(acc) {
                    // Always query loadCodeAssist for authoritative project_id & subscription tier
                    let (pid, tier, raw_tier) = fetch_project_and_tier_with_raw(&acc.access_token);
                    if pid.is_some() {
                        acc.project_id = pid;
                    }
                    if tier.is_some() {
                        acc.tier = tier.clone();
                    }
                    if let Ok(mut q) = fetch_quota(&acc.access_token, acc.project_id.as_deref(), acc.quota.as_ref()) {
                        if let Some(ref t) = acc.tier {
                            q.subscription_tier = Some(t.clone());
                        }
                        if raw_tier.is_some() {
                            q.raw_tier = raw_tier;
                        }
                        acc.quota = Some(q);
                        acc.ensure_subscription_tier();
                        return true;
                    }
                }
                false
            }));
        }
        for handle in handles {
            if let Ok(true) = handle.join() {
                success_count += 1;
            }
        }
    });
    success_count
}

fn find_account_id_by_refresh_token(store: &AntigravityStore, rt: &str) -> Option<String> {
    let trimmed = rt.trim();
    if trimmed.is_empty() {
        return None;
    }
    store
        .accounts
        .iter()
        .find(|a| a.refresh_token.trim() == trimmed)
        .map(|a| a.id.clone())
}

fn find_account_id_by_credential(store: &AntigravityStore, cred: &KeyringCredential) -> Option<String> {
    if let Some(id) = find_account_id_by_refresh_token(store, &cred.refresh_token) {
        return Some(id);
    }
    if let Some(email) = cred.id_token_email.as_deref() {
        let email_trimmed = email.trim();
        if !email_trimmed.is_empty() {
            if let Some(acc) = store
                .accounts
                .iter()
                .find(|a| a.email.eq_ignore_ascii_case(email_trimmed))
            {
                return Some(acc.id.clone());
            }
        }
    }
    None
}

fn read_antigravity_manager_active_ids(
    home_dir: &Path,
    store: &AntigravityStore,
) -> (Option<String>, Option<String>, Option<String>) {
    let index_file = home_dir.join(".antigravity_tools").join("accounts.json");
    let Ok(content) = std::fs::read_to_string(&index_file) else {
        return (None, None, None);
    };
    let Ok(index) = serde_json::from_str::<serde_json::Value>(&content) else {
        return (None, None, None);
    };

    let resolve_id = |key: &str| -> Option<String> {
        let id = index.get(key).and_then(|v| v.as_str())?;
        if store.accounts.iter().any(|a| a.id == id) {
            return Some(id.to_string());
        }
        // Fallback: read detail file in ~/.antigravity_tools/accounts/{id}.json and match by email or refresh_token
        let detail_path = home_dir
            .join(".antigravity_tools")
            .join("accounts")
            .join(format!("{}.json", id));
        let detail_str = std::fs::read_to_string(&detail_path).ok()?;
        let detail: serde_json::Value = serde_json::from_str(&detail_str).ok()?;
        if let Some(rt) = detail
            .get("token")
            .and_then(|t| t.get("refresh_token"))
            .and_then(|v| v.as_str())
        {
            if let Some(matched) = find_account_id_by_refresh_token(store, rt) {
                return Some(matched);
            }
        }
        if let Some(email) = detail.get("email").and_then(|v| v.as_str()) {
            if let Some(acc) = store
                .accounts
                .iter()
                .find(|a| a.email.eq_ignore_ascii_case(email))
            {
                return Some(acc.id.clone());
            }
        }
        None
    };

    let classic = resolve_id("current_classic_account_id").or_else(|| resolve_id("current_account_id"));
    let ide = resolve_id("current_ide_account_id");
    let agy = resolve_id("current_agy_account_id");
    (classic, ide, agy)
}

/// Detect active account IDs across all 3 Antigravity clients (`APP`, `IDE`, `CLI`),
/// using the actual OS Keyring (`gemini:antigravity`) and live non-backup files as truth sources
/// so the `CLI` indicator matches what `agy` will actually authenticate with.
pub fn detect_active_clients_status(home_dir: &Path, store: &AntigravityStore) -> ActiveClientsStatus {
    let keyring_cred = read_from_system_keyring_only_detail().ok();
    detect_active_clients_status_with_keyring(home_dir, store, keyring_cred.as_ref())
}

/// Core detection helper accepting an explicit keyring snapshot for deterministic unit tests.
pub fn detect_active_clients_status_with_keyring(
    home_dir: &Path,
    store: &AntigravityStore,
    keyring_cred: Option<&KeyringCredential>,
) -> ActiveClientsStatus {
    // 1. Live detection from IDE state.vscdb (`%APPDATA%\Antigravity IDE\...`)
    let live_ide_id = get_refresh_token_from_db(Some("ide"))
        .ok()
        .and_then(|rt| find_account_id_by_refresh_token(store, &rt));

    // 2. Live detection from System Keyring (`gemini:antigravity` - primary truth source for `agy` CLI & Classic 2.0+)
    let live_keyring_id = keyring_cred.and_then(|cred| find_account_id_by_credential(store, cred));

    // 3. Live detection from CLI active files ONLY (`jetski-standalone-oauth-token` / `antigravity-oauth-token`)
    //    Never fall back to `.bak` backups here so stale backups cannot hijack the active CLI badge.
    let live_agy_file_id = read_live_agy_file_credentials(home_dir)
        .and_then(|cred| find_account_id_by_credential(store, &cred));

    // 4. Live detection from Classic DB (`%APPDATA%\Antigravity\...` < 2.0.0) or `oauth_creds.json`
    let live_classic_db_id = get_refresh_token_from_db(Some("classic"))
        .ok()
        .and_then(|rt| find_account_id_by_refresh_token(store, &rt));
    let live_oauth_file_id = read_file_credentials(home_dir)
        .ok()
        .and_then(|rt| find_account_id_by_refresh_token(store, &rt));

    // 5. Fallback to Antigravity-Manager's accounts.json if present
    let (mgr_classic, mgr_ide, mgr_agy) = read_antigravity_manager_active_ids(home_dir, store);

    let valid_store_id = |opt: &Option<String>| -> Option<String> {
        opt.as_ref()
            .filter(|id| store.accounts.iter().any(|a| &a.id == *id))
            .cloned()
    };

    let ide_account_id = live_ide_id
        .or_else(|| valid_store_id(&store.current_ide_account_id))
        .or(mgr_ide);

    // `agy` CLI always reads OS Keyring (`gemini:antigravity`) first, and only falls back to live
    // file credentials when Keyring is unavailable. Never hide live Keyring changes behind a stale
    // `current_agy_account_id` even if APP/IDE/background `agy` overwrote Keyring.
    let agy_account_id = live_keyring_id
        .clone()
        .or(live_agy_file_id)
        .or_else(|| valid_store_id(&store.current_agy_account_id))
        .or(mgr_agy);

    // Classic `< 2.0` uses its own `state.vscdb`; Classic `>= 2.0` shares `gemini:antigravity` Keyring.
    let keyring_belongs_to_classic = store.current_target_ide.as_deref() != Some("agy")
        || store.current_classic_account_id == live_keyring_id;
    let classic_account_id = live_classic_db_id
        .or_else(|| {
            if keyring_belongs_to_classic {
                live_keyring_id.clone()
            } else {
                None
            }
        })
        .or_else(|| valid_store_id(&store.current_classic_account_id))
        .or(mgr_classic)
        .or(live_keyring_id)
        .or(live_oauth_file_id)
        .or_else(|| valid_store_id(&store.active_account_id));

    ActiveClientsStatus {
        classic_account_id,
        ide_account_id,
        agy_account_id,
    }
}

/// Sync `store.current_classic_account_id`, `store.current_ide_account_id`, `store.current_agy_account_id`,
/// and each account's `is_active` flag (`true` if active in any of `APP`, `IDE`, or `CLI`).
pub fn sync_store_active_flags(home_dir: &Path, store: &mut AntigravityStore) -> ActiveClientsStatus {
    let status = detect_active_clients_status(home_dir, store);
    store.current_classic_account_id = status.classic_account_id.clone();
    store.current_ide_account_id = status.ide_account_id.clone();
    store.current_agy_account_id = status.agy_account_id.clone();
    if status.classic_account_id.is_some() {
        store.active_account_id = status.classic_account_id.clone();
    } else if status.ide_account_id.is_some() {
        store.active_account_id = status.ide_account_id.clone();
    } else if status.agy_account_id.is_some() {
        store.active_account_id = status.agy_account_id.clone();
    }
    for acc in &mut store.accounts {
        acc.is_active = status.is_any_active(&acc.id);
    }
    status
}

/// Check whether a live keyring credential matches the target account's refresh token.
pub fn is_keyring_matching_account(
    cred: Option<&KeyringCredential>,
    account: &AntigravityAccount,
) -> bool {
    cred.map(|c| {
        let live_rt = c.refresh_token.trim();
        !live_rt.is_empty() && live_rt == account.refresh_token.trim()
    })
    .unwrap_or(false)
}

fn enforce_locked_cli_keyring_with_io<R, W>(
    store: &AntigravityStore,
    locked_account_id: &str,
    read_keyring: R,
    write_keyring: W,
) -> Result<bool, String>
where
    R: FnOnce() -> Option<KeyringCredential>,
    W: FnOnce(&AntigravityAccount) -> Result<(), String>,
{
    let Some(account) = store.get_account(locked_account_id) else {
        return Ok(false);
    };
    if account.disabled {
        return Ok(false);
    }
    let live = read_keyring();
    if is_keyring_matching_account(live.as_ref(), account) {
        return Ok(false);
    }
    write_keyring(account)?;
    Ok(true)
}

/// Guard the OS Keyring (`gemini:antigravity`) against background write-backs from older `agy` sessions.
/// Reads Keyring only; writes only if the live refresh token drifted away from `locked_account_id` (zero network requests).
pub fn enforce_locked_cli_keyring(
    home_dir: &Path,
    store: &AntigravityStore,
    locked_account_id: &str,
) -> Result<bool, String> {
    let restored = enforce_locked_cli_keyring_with_io(
        store,
        locked_account_id,
        || read_from_system_keyring_only_detail().ok(),
        |acc| {
            write_to_system_keyring(acc)?;
            sync_existing_standalone_fallback(home_dir, acc);
            clear_desktop_user_scope();
            Ok(())
        },
    )?;
    if restored {
        if let Some(acc) = store.get_account(locked_account_id) {
            tracing::info!(
                "CLI lock guard restored OS Keyring to locked account: {}",
                acc.email
            );
        }
    }
    Ok(restored)
}

/// Auto-sync current active accounts from local machine (APP, IDE, CLI).
/// Imports any newly logged-in local account if not yet in the store, and updates multi-client active flags.
/// Returns true if the active accounts or store changed.
pub fn auto_sync_active_account(home_dir: &Path, store: &mut AntigravityStore) -> bool {
    let prev_classic = store.current_classic_account_id.clone();
    let prev_ide = store.current_ide_account_id.clone();
    let prev_agy = store.current_agy_account_id.clone();
    let prev_active_vec: Vec<bool> = store.accounts.iter().map(|a| a.is_active).collect();
    let mut added_new = false;

    // Collect candidate credentials currently active on this machine (NEVER `.bak` backups).
    let mut local_creds: Vec<(KeyringCredential, &'static str)> = Vec::new();
    if let Ok(rt) = get_refresh_token_from_db(Some("ide")) {
        if !rt.trim().is_empty() {
            local_creds.push((
                KeyringCredential {
                    refresh_token: rt,
                    id_token_email: None,
                },
                "Antigravity IDE",
            ));
        }
    }
    if let Some(cred) = read_live_agy_file_credentials(home_dir) {
        if !cred.refresh_token.trim().is_empty() {
            local_creds.push((cred, "Antigravity CLI"));
        }
    }
    if let Ok(rt) = get_refresh_token_from_db(Some("classic")) {
        if !rt.trim().is_empty() {
            local_creds.push((
                KeyringCredential {
                    refresh_token: rt,
                    id_token_email: None,
                },
                "Antigravity APP",
            ));
        }
    }
    if let Ok(cred) = read_from_system_keyring_only_detail() {
        if !cred.refresh_token.trim().is_empty() {
            local_creds.push((cred, "本机导入"));
        }
    }

    for (cred, label) in local_creds {
        let rt = cred.refresh_token.trim();
        if find_account_id_by_refresh_token(store, rt).is_some() {
            continue;
        }
        // If `id_token_email` matches an existing account whose refresh token rotated (e.g. external `agy` re-login),
        // update the stored refresh token immediately even offline.
        if let Some(email) = cred.id_token_email.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(acc) = store
                .accounts
                .iter_mut()
                .find(|a| a.email.eq_ignore_ascii_case(email))
            {
                if acc.refresh_token.trim() != rt {
                    acc.refresh_token = rt.to_string();
                    added_new = true;
                }
                continue;
            }
        }
        if let Ok(new_acc) = build_account_from_refresh_token(rt, None, Some(label.to_string())) {
            if let Some(pos) = store
                .accounts
                .iter()
                .position(|a| a.email.eq_ignore_ascii_case(&new_acc.email))
            {
                store.accounts[pos].refresh_token = new_acc.refresh_token;
                store.accounts[pos].access_token = new_acc.access_token;
                store.accounts[pos].expiry_timestamp = new_acc.expiry_timestamp;
                if new_acc.tier.is_some() {
                    store.accounts[pos].tier = new_acc.tier;
                }
                if new_acc.quota.is_some() {
                    store.accounts[pos].quota = new_acc.quota;
                }
                store.accounts[pos].ensure_subscription_tier();
                added_new = true;
            } else {
                store.accounts.push(new_acc);
                added_new = true;
            }
        }
    }

    sync_store_active_flags(home_dir, store);
    let new_active_vec: Vec<bool> = store.accounts.iter().map(|a| a.is_active).collect();

    added_new
        || prev_classic != store.current_classic_account_id
        || prev_ide != store.current_ide_account_id
        || prev_agy != store.current_agy_account_id
        || prev_active_vec != new_active_vec
}

/// Import all accounts from Antigravity Manager (~/.antigravity_tools).
pub fn import_from_antigravity_manager(home_dir: &Path) -> Result<Vec<AntigravityAccount>, String> {
    let base = home_dir.join(".antigravity_tools");
    let index_file = base.join("accounts.json");
    if !index_file.exists() {
        return Err("未找到 Antigravity Manager 数据目录 (~/.antigravity_tools/accounts.json)".into());
    }
    let content = std::fs::read_to_string(&index_file).map_err(|e| e.to_string())?;
    let index: serde_json::Value = serde_json::from_str(&content).map_err(|e| e.to_string())?;
    let current_id = index.get("current_account_id").and_then(|v| v.as_str());
    let current_classic_id = index.get("current_classic_account_id").and_then(|v| v.as_str());
    let current_ide_id = index.get("current_ide_account_id").and_then(|v| v.as_str());
    let current_agy_id = index.get("current_agy_account_id").and_then(|v| v.as_str());

    let mut accounts = Vec::new();
    let accounts_arr = index.get("accounts").and_then(|v| v.as_array()).ok_or("accounts 列表格式错误")?;
    for a in accounts_arr {
        let Some(acc_id) = a.get("id").and_then(|v| v.as_str()) else { continue };
        let detail_path = base.join("accounts").join(format!("{acc_id}.json"));
        if !detail_path.exists() { continue; }
        let detail_raw = match std::fs::read_to_string(&detail_path) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let detail: serde_json::Value = match serde_json::from_str(&detail_raw) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let email = detail.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if email.is_empty() { continue; }
        let name = detail.get("name").and_then(|v| v.as_str()).map(String::from);
        let token_obj = detail.get("token");
        let access_token = token_obj.and_then(|t| t.get("access_token")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let refresh_token = token_obj.and_then(|t| t.get("refresh_token")).and_then(|v| v.as_str()).unwrap_or("").to_string();
        if refresh_token.is_empty() { continue; }
        let expiry = token_obj.and_then(|t| t.get("expiry_timestamp")).and_then(|v| v.as_i64()).unwrap_or_else(|| Utc::now().timestamp() + 3600);
        let project_id = token_obj.and_then(|t| t.get("project_id")).and_then(|v| v.as_str()).map(String::from);

        let mut acc = AntigravityAccount::new(
            acc_id.to_string(),
            email,
            access_token,
            refresh_token,
            expiry,
        );
        acc.name = name;
        acc.project_id = project_id;
        if let Some(ca) = detail
            .get("created_at")
            .and_then(|v| v.as_i64())
            .or_else(|| a.get("created_at").and_then(|v| v.as_i64()))
        {
            acc.created_at = ca;
        }
        if let Some(lu) = detail
            .get("last_used")
            .and_then(|v| v.as_i64())
            .or_else(|| a.get("last_used").and_then(|v| v.as_i64()))
        {
            acc.last_used = lu;
        }
        acc.is_active = current_id == Some(acc_id)
            || current_classic_id == Some(acc_id)
            || current_ide_id == Some(acc_id)
            || current_agy_id == Some(acc_id);
        acc.custom_label = detail.get("custom_label").and_then(|v| v.as_str()).map(String::from);

        // Resolve subscription tier from detail.tier or detail.quota.subscription_tier
        let raw_tier = detail.get("tier").and_then(|v| v.as_str())
            .or_else(|| detail.get("quota").and_then(|q| q.get("subscription_tier")).and_then(|v| v.as_str()));
        if let Some(t) = raw_tier {
            acc.tier = Some(normalize_subscription_tier(t));
        }

        // Parse quota if present
        if let Some(quota_val) = detail.get("quota") {
            let mut quota = AntigravityQuota::default();
            quota.is_forbidden = quota_val.get("is_forbidden").and_then(|v| v.as_bool()).unwrap_or(false);
            quota.forbidden_reason = quota_val.get("forbidden_reason").and_then(|v| v.as_str()).map(String::from);
            if let Some(lu) = quota_val.get("last_updated").and_then(|v| v.as_i64()) {
                quota.last_updated = lu;
            }
            if let Some(st) = quota_val.get("subscription_tier").and_then(|v| v.as_str()) {
                let norm = normalize_subscription_tier(st);
                quota.subscription_tier = Some(norm.clone());
                if acc.tier.is_none() {
                    acc.tier = Some(norm);
                }
            }
            if let Some(rt) = quota_val.get("raw_tier").and_then(|v| v.as_str()) {
                quota.raw_tier = Some(rt.to_string());
            }
            if let Some(dms) = quota_val.get("disabled_models").and_then(|v| v.as_array()) {
                for dm in dms {
                    if let Some(s) = dm.as_str() {
                        quota.disabled_models.push(s.to_string());
                    }
                }
            }
            if let Some(models) = quota_val.get("models").and_then(|v| v.as_array()) {
                for m in models {
                    if let Some(name) = m.get("name").and_then(|v| v.as_str()) {
                        let pct = m.get("percentage").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                        let display_name = m.get("display_name").and_then(|v| v.as_str()).map(String::from);
                        let reset_time = m.get("reset_time").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let supports_thinking = m.get("supports_thinking").and_then(|v| v.as_bool()).unwrap_or(false);
                        let recommended = m.get("recommended").and_then(|v| v.as_bool()).unwrap_or(false);
                        quota.models.push(ModelQuotaInfo {
                            name: name.to_string(),
                            display_name,
                            percentage: pct,
                            reset_time,
                            supports_thinking,
                            recommended,
                        });
                    }
                }
            }
            if let Some(w5) = quota_val.get("window_5h").and_then(|v| v.as_f64()) {
                quota.window_5h = Some(w5);
            }
            if let Some(ww) = quota_val.get("window_weekly").and_then(|v| v.as_f64()) {
                quota.window_weekly = Some(ww);
            }
            if let Some(groups) = quota_val.get("quota_groups").and_then(|v| v.as_array()) {
                for g in groups {
                    let g_name = g.get("display_name").and_then(|v| v.as_str()).unwrap_or("General").to_string();
                    if let Some(buckets) = g.get("buckets").and_then(|v| v.as_array()) {
                        for b in buckets {
                            let window = b.get("window").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let fraction = b.get("remaining_fraction").and_then(|v| v.as_f64()).unwrap_or(1.0);
                            let reset_time = b.get("reset_time").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let bucket_id = b.get("bucket_id").or_else(|| b.get("bucketId")).and_then(|v| v.as_str()).map(|s| s.to_string());
                            let display_name = g_name.clone();
                            quota.quota_groups.push(QuotaGroupInfo {
                                display_name,
                                window,
                                remaining_fraction: fraction,
                                reset_time,
                                bucket_id,
                            });
                        }
                    } else if let Some(window) = g.get("window").and_then(|v| v.as_str()) {
                        let fraction = g.get("remaining_fraction").and_then(|v| v.as_f64()).unwrap_or(1.0);
                        let reset_time = g.get("reset_time").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let bucket_id = g.get("bucket_id").or_else(|| g.get("bucketId")).and_then(|v| v.as_str()).map(|s| s.to_string());
                        quota.quota_groups.push(QuotaGroupInfo {
                            display_name: g_name,
                            window: window.to_string(),
                            remaining_fraction: fraction,
                            reset_time,
                            bucket_id,
                        });
                    }
                }
            }
            acc.quota = Some(quota);
        }

        acc.ensure_subscription_tier();
        accounts.push(acc);
    }
    Ok(accounts)
}

/// Toggle account disabled status.
pub fn toggle_account_disabled(
    app_data: &Path,
    store: &mut AntigravityStore,
    account_id: &str,
) -> Result<bool, String> {
    let account = store.get_account_mut(account_id)
        .ok_or_else(|| format!("Account {} not found", account_id))?;
    account.disabled = !account.disabled;
    let new_state = account.disabled;
    save_store(app_data, store)?;
    Ok(new_state)
}

/// Update custom label for an account.
pub fn update_account_label(
    app_data: &Path,
    store: &mut AntigravityStore,
    account_id: &str,
    label: Option<String>,
) -> Result<(), String> {
    let account = store.get_account_mut(account_id)
        .ok_or_else(|| format!("Account {} not found", account_id))?;
    account.custom_label = label;
    save_store(app_data, store)?;
    Ok(())
}

/// Update device profile for an account.
pub fn update_account_device_profile(
    app_data: &Path,
    store: &mut AntigravityStore,
    account_id: &str,
    profile: DeviceProfile,
) -> Result<(), String> {
    let account = store.get_account_mut(account_id)
        .ok_or_else(|| format!("Account {} not found", account_id))?;
    account.device_profile = Some(profile);
    save_store(app_data, store)?;
    Ok(())
}

/// Check if a path or string belongs to `Antigravity IDE` (matching Antigravity-Manager `is_antigravity_ide_str`).
fn is_antigravity_ide_str(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("antigravity ide")
        || lower.contains("antigravity-ide")
        || lower.contains("antigravity_ide")
}

/// Sanitize restart arguments (matching Antigravity-Manager `sanitize_restart_args`).
fn sanitize_restart_args(args: &[String]) -> Vec<String> {
    args.iter()
        .filter(|arg| {
            let lower = arg.trim().to_ascii_lowercase();
            !lower.is_empty()
                && !lower.starts_with("--standalone")
                && !lower.starts_with("--override_ide_name")
                && !lower.starts_with("--subclient_type")
                && !lower.contains("language_server")
        })
        .cloned()
        .collect()
}

/// Snapshot running Antigravity (`classic` or `ide`) main process executable path, arguments, and PIDs.
/// Strictly isolates `Antigravity IDE` from `Antigravity` Classic and never matches `aitoolplus` or `antigravity-manager`.
fn find_running_client_processes(target: Option<&str>) -> (Vec<u32>, Option<PathBuf>, Vec<String>) {
    let want_ide = target == Some("ide");

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let current_pid = std::process::id();
        let ps_script = r#"Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'antigravity' -or $_.ExecutablePath -match 'antigravity' } | Select-Object ProcessId, Name, ExecutablePath, CommandLine | ConvertTo-Json -Compress"#;
        let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return (Vec::new(), None, Vec::new());
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let trimmed = stdout.trim();
        if trimmed.is_empty() {
            return (Vec::new(), None, Vec::new());
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return (Vec::new(), None, Vec::new());
        };
        let items: Vec<&serde_json::Value> = match &val {
            serde_json::Value::Array(arr) => arr.iter().collect(),
            obj @ serde_json::Value::Object(_) => vec![obj],
            _ => Vec::new(),
        };

        let mut pids = Vec::new();
        let mut main_exe: Option<PathBuf> = None;
        let mut main_args: Vec<String> = Vec::new();

        for item in items {
            let pid = item.get("ProcessId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            if pid == 0 || pid == current_pid {
                continue;
            }
            let name = item.get("Name").and_then(|v| v.as_str()).unwrap_or("");
            let exe = item.get("ExecutablePath").and_then(|v| v.as_str()).unwrap_or("");
            let cmd = item.get("CommandLine").and_then(|v| v.as_str()).unwrap_or("");
            let name_lower = name.to_ascii_lowercase();
            let exe_lower = exe.to_ascii_lowercase();
            let cmd_lower = cmd.to_ascii_lowercase();

            // Never touch manager/tools/cli processes
            if name_lower.contains("tool")
                || name_lower.contains("manager")
                || exe_lower.contains("aitoolplus")
                || exe_lower.contains("antigravity-manager")
                || exe_lower.contains("antigravity_tools")
                || name_lower == "agy.exe"
                || name_lower == "agy"
            {
                continue;
            }

            let is_ide = is_antigravity_ide_str(&exe_lower)
                || is_antigravity_ide_str(&name_lower)
                || is_antigravity_ide_str(&cmd_lower);
            if want_ide != is_ide {
                continue;
            }

            let is_helper = cmd_lower.contains("--type=")
                || cmd_lower.contains("node-ipc")
                || cmd_lower.contains("--standalone")
                || cmd_lower.contains("--subclient_type")
                || cmd_lower.contains("--override_ide_name")
                || name_lower.contains("language_server")
                || exe_lower.contains("language_server")
                || name_lower.contains("crashpad")
                || name_lower.contains("helper");

            if !is_helper {
                pids.push(pid);
                if main_exe.is_none() && !exe.is_empty() {
                    let p = PathBuf::from(exe);
                    if p.exists() {
                        main_exe = Some(p);
                        main_args = sanitize_restart_args(&[]);
                    }
                }
            }
        }
        (pids, main_exe, main_args)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = want_ide;
        (Vec::new(), None, Vec::new())
    }
}

/// Terminate `language_server` child processes belonging to the target Antigravity client (`classic` or `ide`),
/// without killing the other client's language_server (matching Antigravity-Manager `kill_language_server_subprocesses`).
/// Returns the number of terminated `language_server` processes.
fn kill_target_language_server_processes(target: Option<&str>) -> usize {
    let want_ide = target == Some("ide");

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ps_script = r#"Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'language_server' -or $_.ExecutablePath -match 'language_server' } | Select-Object ProcessId, Name, ExecutablePath, CommandLine | ConvertTo-Json -Compress"#;
        let Ok(out) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return 0;
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let trimmed = stdout.trim();
        if trimmed.is_empty() {
            return 0;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return 0;
        };
        let items: Vec<&serde_json::Value> = match &val {
            serde_json::Value::Array(arr) => arr.iter().collect(),
            obj @ serde_json::Value::Object(_) => vec![obj],
            _ => Vec::new(),
        };

        let mut killed = 0usize;
        for item in items {
            let pid = item.get("ProcessId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            if pid == 0 {
                continue;
            }
            let exe = item.get("ExecutablePath").and_then(|v| v.as_str()).unwrap_or("");
            let cmd = item.get("CommandLine").and_then(|v| v.as_str()).unwrap_or("");
            let exe_lower = exe.to_ascii_lowercase();
            let cmd_lower = cmd.to_ascii_lowercase();

            if !exe_lower.contains("antigravity") && !cmd_lower.contains("antigravity") {
                continue;
            }
            let is_ide = is_antigravity_ide_str(&exe_lower) || is_antigravity_ide_str(&cmd_lower);
            if want_ide != is_ide {
                continue;
            }

            if let Ok(res) = std::process::Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if res.status.success() {
                    killed += 1;
                }
            }
        }
        killed
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = want_ide;
        let out = std::process::Command::new("pkill")
            .args(["-f", "language_server"])
            .output();
        if out.map(|o| o.status.success()).unwrap_or(false) {
            1
        } else {
            0
        }
    }
}

/// Close running Antigravity client processes (`classic` or `ide`) and wait up to 3s for exit
/// (matching Antigravity-Manager `close_antigravity`).
fn close_antigravity_client(target: Option<&str>) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let (pids, _, _) = find_running_client_processes(target);
        if pids.is_empty() {
            return;
        }
        for pid in &pids {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
        if target != Some("ide") {
            let _ = kill_target_language_server_processes(Some("classic"));
        }
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            let (remaining, _, _) = find_running_client_processes(target);
            if remaining.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let proc_pattern = if target == Some("ide") {
            "Antigravity IDE"
        } else {
            "Antigravity"
        };
        let _ = std::process::Command::new("pkill")
            .args(["-f", proc_pattern])
            .output();
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Restart Antigravity client (`classic` or `ide`) using snapshot executable path or standard locations
/// (matching Antigravity-Manager `start_antigravity_with_fallback_path`).
fn start_antigravity_client(target: Option<&str>, snapshot_exe: Option<&Path>, snapshot_args: &[String]) {
    let candidate_exe = snapshot_exe
        .filter(|p| p.exists())
        .map(Path::to_path_buf)
        .or_else(|| find_standard_antigravity_exe(target));

    if let Some(exe_path) = candidate_exe {
        let mut cmd = std::process::Command::new(&exe_path);
        if let Some(parent) = exe_path.parent() {
            cmd.current_dir(parent);
        }
        for arg in sanitize_restart_args(snapshot_args) {
            cmd.arg(arg);
        }
        let _ = cmd.spawn();
    }
}

/// Locate standard Antigravity (`classic` or `ide`) executable path on disk.
fn find_standard_antigravity_exe(target: Option<&str>) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let folder_names: &[&str] = if target == Some("ide") {
            &["Antigravity IDE", "antigravity-ide", "antigravity_ide"]
        } else {
            &["Antigravity"]
        };
        let exe_names: &[&str] = if target == Some("ide") {
            &[
                "Antigravity IDE.exe",
                "antigravity-ide.exe",
                "antigravity_ide.exe",
                "Antigravity.exe",
            ]
        } else {
            &["Antigravity.exe", "antigravity.exe"]
        };

        let local_appdata = std::env::var("LOCALAPPDATA").ok();
        let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let program_files_x86 =
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());

        for folder in folder_names {
            for exe in exe_names {
                if let Some(ref local) = local_appdata {
                    let p1 = PathBuf::from(local).join("Programs").join(folder).join(exe);
                    if p1.exists() {
                        return Some(p1);
                    }
                    let p2 = PathBuf::from(local).join(folder).join(exe);
                    if p2.exists() {
                        return Some(p2);
                    }
                }
                let p3 = PathBuf::from(&program_files).join(folder).join(exe);
                if p3.exists() {
                    return Some(p3);
                }
                let p4 = PathBuf::from(&program_files_x86).join(folder).join(exe);
                if p4.exists() {
                    return Some(p4);
                }
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        None
    }
}

/// Switch active account (defaults to Classic / APP target).
pub fn switch_account(
    home_dir: &Path,
    app_data: &Path,
    store: &mut AntigravityStore,
    account_id: &str,
) -> Result<(), String> {
    switch_account_target(home_dir, app_data, store, account_id, Some("classic"))
}

/// Helper to apply Classic credentials (Keyring + non-CLI file credentials + storage.json + state.vscdb).
/// Matches Antigravity-Manager `[FIX #3728]`: does NOT overwrite `~/.gemini/antigravity-cli/antigravity-oauth-token`.
fn apply_classic_credentials(home_dir: &Path, account: &AntigravityAccount) -> Result<(), String> {
    write_to_system_keyring(account)?;
    let _ = write_file_credentials_for_target(home_dir, account, false);
    if let Some(ref profile) = account.device_profile {
        let _ = write_device_profile_to_storage(Some("classic"), profile);
    }
    for db_path in get_all_candidate_db_paths(Some("classic")) {
        if db_path.exists() {
            let backup_path = db_path.with_extension("vscdb.backup");
            let _ = std::fs::copy(&db_path, &backup_path);
            if let Some(ref profile) = account.device_profile {
                let _ = write_service_machine_id_to_db(&db_path, &profile.dev_device_id);
            }
            let _ = inject_token_to_db(&db_path, account);
        }
    }
    Ok(())
}

/// Switch active account targeting `classic` (APP), `ide` (IDE), or `agy` (CLI),
/// matching Antigravity-Manager v5.0.0 / v4.9.8 multi-client switching semantics.
pub fn switch_account_target(
    home_dir: &Path,
    app_data: &Path,
    store: &mut AntigravityStore,
    account_id: &str,
    target: Option<&str>,
) -> Result<(), String> {
    let target_mode = match target {
        Some("ide") => "ide",
        Some("agy") | Some("cli") => "agy",
        _ => "classic",
    };

    let account_clone = {
        let account = store
            .get_account_mut(account_id)
            .ok_or_else(|| format!("Account {} not found", account_id))?;

        if account.disabled {
            return Err("无法切换到已禁用的账号".to_string());
        }

        // Ensure valid token before switching
        ensure_fresh_token(account)?;
        if account.device_profile.is_none() {
            account.device_profile = Some(DeviceProfile::generate_random());
        }
        account.last_used = Utc::now().timestamp();
        account.clone()
    };

    match target_mode {
        "ide" => {
            // Matching Antigravity-Manager (`integration.rs:299-365`):
            // IDE heavily relies on Extension Host in-memory state & SQLite single-writer lock.
            // If IDE is running, snapshot its executable path/args, close it BEFORE injecting SQLite
            // (so its shutdown hook cannot overwrite state.vscdb with the old account), inject, and restart it.
            let (running_pids, snapshot_exe, snapshot_args) = find_running_client_processes(Some("ide"));
            let was_running = !running_pids.is_empty();
            if was_running {
                close_antigravity_client(Some("ide"));
            }

            // 1. Apply device profile to Antigravity IDE storage.json + state.vscdb
            if let Some(ref profile) = account_clone.device_profile {
                let _ = write_device_profile_to_storage(Some("ide"), profile);
            }
            // 2. Inject OAuth token and user status into Antigravity IDE's state.vscdb
            let ide_db_paths = get_all_candidate_db_paths(Some("ide"));
            let mut injected_any = false;
            let mut last_err = None;
            for db_path in &ide_db_paths {
                if db_path.exists() {
                    let backup_path = db_path.with_extension("vscdb.backup");
                    let _ = std::fs::copy(db_path, &backup_path);
                    if let Some(ref profile) = account_clone.device_profile {
                        let _ = write_service_machine_id_to_db(db_path, &profile.dev_device_id);
                    }
                    match inject_token_to_db(db_path, &account_clone) {
                        Ok(()) => injected_any = true,
                        Err(e) => last_err = Some(e),
                    }
                }
            }
            if !injected_any {
                if let Some(err) = last_err {
                    return Err(format!("写入 Antigravity IDE 数据库失败: {}", err));
                }
                return Err("未检测到 Antigravity IDE 数据库 (state.vscdb)，请先启动一次 Antigravity IDE".to_string());
            }

            // 3. Sync System Keyring (`gemini:antigravity`) + file fallbacks for IDE 2.6.0+ embedded agy
            //    language server (matching Antigravity-Manager `#3762/#3770/#3778`, with `sync_agy_cli = false`).
            if let Err(e) = write_to_system_keyring(&account_clone) {
                tracing::warn!("Failed to sync system keyring for IDE: {}", e);
            }
            let _ = write_file_credentials_for_target(home_dir, &account_clone, false);

            if was_running {
                start_antigravity_client(Some("ide"), snapshot_exe.as_deref(), &snapshot_args);
            }

            store.current_ide_account_id = Some(account_id.to_string());
            store.current_target_ide = Some("ide".to_string());
        }
        "agy" => {
            // 1. Write to system keyring (`gemini:antigravity` - primary credential store for agy CLI)
            write_to_system_keyring(&account_clone)?;
            // 2. Write `~/.gemini/jetski-standalone-oauth-token`, `~/.gemini/antigravity-cli/antigravity-oauth-token`,
            //    `oauth_creds.json`, and `google_accounts.json` (`sync_agy_cli = true`).
            write_file_credentials_for_target(home_dir, &account_clone, true)?;
            // 3. Read-back verification strictly from system keyring (matching Antigravity-Manager `verify_agy_credentials`)
            verify_agy_credentials(&account_clone.refresh_token)?;
            // 4. Clear stale desktop scope cache (CC-Switch parity)
            clear_desktop_user_scope();
            // 5. Sync device profile if storage.json exists (matching Antigravity-Manager `integration.rs:327-331`)
            if let Some(ref profile) = account_clone.device_profile {
                let _ = write_device_profile_to_storage(Some("classic"), profile);
            }
            store.current_agy_account_id = Some(account_id.to_string());
            store.current_target_ide = Some("agy".to_string());
        }
        _ => {
            // Classic / APP mode (matching Antigravity-Manager `integration.rs:308-414`):
            // 1. Check if Classic client is currently running
            let (running_pids, snapshot_exe, snapshot_args) = find_running_client_processes(Some("classic"));
            let was_running = !running_pids.is_empty();

            // 2. Write credentials first (pre-kill write for hot switch)
            apply_classic_credentials(home_dir, &account_clone)?;
            clear_desktop_user_scope();

            if was_running {
                // 3. Attempt hot-switch by killing only Classic's `language_server` child processes
                let killed_ls = kill_target_language_server_processes(Some("classic"));
                if killed_ls > 0 {
                    // Post-kill re-assert so dying language_server cannot overwrite keyring/DB with stale token
                    std::thread::sleep(Duration::from_millis(120));
                    let _ = apply_classic_credentials(home_dir, &account_clone);
                } else {
                    // Fallback to full restart if Classic was running without a separate language_server subprocess
                    close_antigravity_client(Some("classic"));
                    let _ = apply_classic_credentials(home_dir, &account_clone);
                    start_antigravity_client(Some("classic"), snapshot_exe.as_deref(), &snapshot_args);
                }
            }

            store.current_classic_account_id = Some(account_id.to_string());
            store.active_account_id = Some(account_id.to_string());
            store.current_target_ide = Some("classic".to_string());
        }
    }

    sync_store_active_flags(home_dir, store);
    save_store(app_data, store)?;
    info!(
        "Successfully switched Antigravity account to {} (target: {})",
        account_id, target_mode
    );
    Ok(())
}

/// Resolve candidate `storage.json` paths for `classic` or `ide` across Windows, macOS, and Linux
/// (matching Antigravity-Manager `device::get_storage_path`).
fn get_candidate_storage_paths(target: Option<&str>) -> Vec<PathBuf> {
    let folder_names: &[&str] = if target == Some("ide") {
        &["Antigravity IDE", "antigravity-ide", "AntigravityIDE"]
    } else {
        &["Antigravity", "antigravity"]
    };

    let mut paths = Vec::new();

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            for folder_name in folder_names {
                let app_dir = PathBuf::from(&appdata).join(folder_name);
                let storage = app_dir.join("User").join("globalStorage").join("storage.json");
                if storage.exists() || app_dir.exists() {
                    paths.push(storage);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let home_path = PathBuf::from(home);
            for folder_name in folder_names {
                let app_dir = home_path.join("Library/Application Support").join(folder_name);
                let storage = app_dir.join("User/globalStorage/storage.json");
                if storage.exists() || app_dir.exists() {
                    paths.push(storage);
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let home_path = PathBuf::from(home);
            for folder_name in folder_names {
                let app_dir = home_path.join(".config").join(folder_name);
                let storage = app_dir.join("User/globalStorage/storage.json");
                if storage.exists() || app_dir.exists() {
                    paths.push(storage);
                }
            }
        }
    }

    paths
}

/// Write device profile to VS Code / Antigravity `storage.json` and sync `storage.serviceMachineId` to `state.vscdb`
/// (matching Antigravity-Manager `device::write_profile` with both nested `telemetry` object and flat `telemetry.*` keys).
pub fn write_device_profile_to_storage(target: Option<&str>, profile: &DeviceProfile) -> Result<(), String> {
    for storage_path in get_candidate_storage_paths(target) {
        let mut json: serde_json::Value = if storage_path.exists() {
            let content = std::fs::read_to_string(&storage_path).unwrap_or_default();
            serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            if let Some(parent) = storage_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            serde_json::json!({})
        };

        if !json.get("telemetry").is_some_and(|v| v.is_object()) {
            if let Some(map) = json.as_object_mut() {
                map.insert("telemetry".to_string(), serde_json::json!({}));
            }
        }

        if let Some(telemetry) = json.get_mut("telemetry").and_then(|v| v.as_object_mut()) {
            telemetry.insert("machineId".to_string(), serde_json::Value::String(profile.machine_id.clone()));
            telemetry.insert("macMachineId".to_string(), serde_json::Value::String(profile.mac_machine_id.clone()));
            telemetry.insert("devDeviceId".to_string(), serde_json::Value::String(profile.dev_device_id.clone()));
            telemetry.insert("sqmId".to_string(), serde_json::Value::String(profile.sqm_id.clone()));
        }

        if let Some(map) = json.as_object_mut() {
            map.insert("telemetry.machineId".to_string(), serde_json::Value::String(profile.machine_id.clone()));
            map.insert("telemetry.macMachineId".to_string(), serde_json::Value::String(profile.mac_machine_id.clone()));
            map.insert("telemetry.devDeviceId".to_string(), serde_json::Value::String(profile.dev_device_id.clone()));
            map.insert("telemetry.sqmId".to_string(), serde_json::Value::String(profile.sqm_id.clone()));
            map.insert("storage.serviceMachineId".to_string(), serde_json::Value::String(profile.dev_device_id.clone()));
        }

        if let Ok(pretty) = serde_json::to_string_pretty(&json) {
            let _ = std::fs::write(&storage_path, pretty);
        }

        if let Some(parent) = storage_path.parent() {
            let db_path = parent.join("state.vscdb");
            let _ = write_service_machine_id_to_db(&db_path, &profile.dev_device_id);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Ephemeral OAuth Loopback Server
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Ephemeral OAuth Loopback Server
// ---------------------------------------------------------------------------

pub struct OAuthServerSession {
    pub auth_url: String,
    pub state: String,
    pub port: u16,
    pub redirect_uri: String,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    listener_v4: Option<std::net::TcpListener>,
    listener_v6: Option<std::net::TcpListener>,
}

impl OAuthServerSession {
    pub fn start() -> Result<Self, String> {
        let mut ipv4_listener = None;
        let mut ipv6_listener = None;
        let port: u16;

        // Try dual-stack binding on the same port, matching Antigravity-Manager
        match std::net::TcpListener::bind("[::1]:0") {
            Ok(l6) => {
                let p = l6.local_addr().map_err(|e| e.to_string())?.port();
                port = p;
                ipv6_listener = Some(l6);
                if let Ok(l4) = std::net::TcpListener::bind(format!("127.0.0.1:{}", p)) {
                    ipv4_listener = Some(l4);
                }
            }
            Err(_) => {
                let l4 = std::net::TcpListener::bind("127.0.0.1:0")
                    .map_err(|e| format!("Failed to bind local loopback server: {}", e))?;
                let p = l4.local_addr().map_err(|e| e.to_string())?.port();
                port = p;
                ipv4_listener = Some(l4);
                if let Ok(l6) = std::net::TcpListener::bind(format!("[::1]:{}", p)) {
                    ipv6_listener = Some(l6);
                }
            }
        }

        let has_ipv4 = ipv4_listener.is_some();
        let has_ipv6 = ipv6_listener.is_some();

        let redirect_uri = if has_ipv4 && has_ipv6 {
            format!("http://localhost:{}/oauth-callback", port)
        } else if has_ipv4 {
            format!("http://127.0.0.1:{}/oauth-callback", port)
        } else {
            format!("http://[::1]:{}/oauth-callback", port)
        };

        let state = uuid::Uuid::new_v4().to_string();

        let scopes = [
            "openid",
            "https://www.googleapis.com/auth/cloud-platform",
            "https://www.googleapis.com/auth/userinfo.email",
            "https://www.googleapis.com/auth/userinfo.profile",
            "https://www.googleapis.com/auth/cclog",
            "https://www.googleapis.com/auth/experimentsandconfigs",
            "https://www.googleapis.com/auth/aicode",
        ].join(" ");

        let params = [
            ("client_id", CLIENT_ID),
            ("redirect_uri", &redirect_uri),
            ("response_type", "code"),
            ("scope", &scopes),
            ("access_type", "offline"),
            ("prompt", "select_account consent"),
            ("include_granted_scopes", "true"),
            ("state", &state),
        ];

        let auth_url = url::Url::parse_with_params(AUTH_URL, &params)
            .map_err(|e| format!("Failed to build auth URL: {}", e))?
            .to_string();

        Ok(Self {
            auth_url,
            state,
            port,
            redirect_uri,
            cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            listener_v4: ipv4_listener,
            listener_v6: ipv6_listener,
        })
    }

    /// Signal cancellation to stop waiting and release listeners
    pub fn cancel(&self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Check if cancelled
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Wait synchronously for the browser callback (with a timeout).
    /// Robust against empty browser preconnects, favicon requests, and query errors.
    pub fn wait_for_code(&self, timeout: Duration) -> Result<String, String> {
        use std::io::{Read, Write};

        let start = std::time::Instant::now();
        if let Some(ref l) = self.listener_v4 {
            let _ = l.set_nonblocking(true);
        }
        if let Some(ref l) = self.listener_v6 {
            let _ = l.set_nonblocking(true);
        }

        let success_html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
            <html>\
            <body style='font-family: -apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif; text-align: center; padding: 60px; background: #0f172a; color: #f8fafc;'>\
            <h1 style='color: #10b981;'>授权成功！</h1>\
            <p style='font-size: 16px; color: #94a3b8;'>Google 账号已成功授权，你可以关闭本页面返回 AI ToolPlus。</p>\
            <script>setTimeout(function() { window.close(); }, 3000);</script>\
            </body>\
            </html>";

        let fail_html = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
            <html>\
            <body style='font-family: -apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif; text-align: center; padding: 60px; background: #0f172a; color: #f8fafc;'>\
            <h1 style='color: #ef4444;'>授权失败</h1>\
            <p style='font-size: 16px; color: #94a3b8;'>状态校验不匹配或未获取到授权码，请返回重试。</p>\
            </body>\
            </html>";

        loop {
            if self.is_cancelled() {
                return Err("OAuth authorization cancelled.".to_string());
            }
            if start.elapsed() > timeout {
                return Err("OAuth authorization timed out. Please try again.".to_string());
            }

            let mut accepted_stream = None;

            if let Some(ref l4) = self.listener_v4 {
                match l4.accept() {
                    Ok((stream, _)) => accepted_stream = Some(stream),
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => warn!("IPv4 accept error: {}", e),
                }
            }

            if accepted_stream.is_none() {
                if let Some(ref l6) = self.listener_v6 {
                    match l6.accept() {
                        Ok((stream, _)) => accepted_stream = Some(stream),
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(e) => warn!("IPv6 accept error: {}", e),
                    }
                }
            }

            let mut stream = match accepted_stream {
                Some(s) => s,
                None => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
            };

            // Set a short read timeout so reading from connected socket does not block forever
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let mut buffer = [0u8; 4096];
            let bytes_read = stream.read(&mut buffer).unwrap_or(0);

            // Ignore TCP handshake / preconnect with 0 bytes
            if bytes_read == 0 {
                continue;
            }

            let request = String::from_utf8_lossy(&buffer[..bytes_read]);

            // Handle favicon requests or other static probes
            if request.contains("/favicon.ico") {
                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.flush();
                continue;
            }

            let query_params = request
                .lines()
                .next()
                .and_then(|line| {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 { Some(parts[1]) } else { None }
                })
                .and_then(|path| {
                    url::Url::parse(&format!("http://localhost{}", path)).ok()
                })
                .map(|url| {
                    let mut code = None;
                    let mut state = None;
                    let mut error = None;
                    let mut error_desc = None;
                    for (k, v) in url.query_pairs() {
                        if k == "code" {
                            code = Some(v.to_string());
                        } else if k == "state" {
                            state = Some(v.to_string());
                        } else if k == "error" {
                            error = Some(v.to_string());
                        } else if k == "error_description" {
                            error_desc = Some(v.to_string());
                        }
                    }
                    (code, state, error, error_desc)
                });

            let (code, rec_state, error, error_desc) = match query_params {
                Some((c, s, e, ed)) => (c, s, e, ed),
                None => (None, None, None, None),
            };

            // If Google returned an OAuth error directly (e.g. user cancelled)
            if let Some(err) = error {
                let _ = stream.write_all(fail_html.as_bytes());
                let _ = stream.flush();
                let desc = error_desc.unwrap_or(err);
                return Err(format!("Google 授权错误: {}", desc));
            }

            if let Some(code) = code {
                if rec_state.as_deref() == Some(&self.state) {
                    let _ = stream.write_all(success_html.as_bytes());
                    let _ = stream.flush();
                    return Ok(code);
                } else {
                    let _ = stream.write_all(fail_html.as_bytes());
                    let _ = stream.flush();
                    return Err("State mismatch (CSRF protection)".to_string());
                }
            }

            // Connection without code or error (e.g. OPTIONS / preflight): respond and continue listening
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n");
            let _ = stream.flush();
        }
    }
}

/// Extract OAuth authorization code from manual input (can be raw code or full callback URL)
pub fn extract_oauth_code(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if let Ok(parsed) = url::Url::parse(trimmed) {
            for (k, v) in parsed.query_pairs() {
                if k == "code" {
                    return v.to_string();
                }
            }
        }
    }
    trimmed.to_string()
}

/// Open an URL in the default web browser.
pub fn open_browser(url: &str) {
    if let Err(e) = opener::open(url) {
        tracing::error!("Failed to open browser with opener: {}", e);
    }
}

// ---------------------------------------------------------------------------
// Antigravity Session Management (CLI + IDE/App)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntigravitySessionMeta {
    pub session_id: String,
    pub source: String, // "cli" or "app"
    pub title: String,
    pub preview: String,
    pub project_dir: Option<String>,
    pub last_active_at: Option<i64>,
    pub step_count: usize,
    pub source_path: String,
    pub resume_command: Option<String>,
}

impl From<AntigravitySessionMeta> for crate::session::SessionMeta {
    fn from(s: AntigravitySessionMeta) -> Self {
        Self {
            provider_id: format!("antigravity:{}", s.source),
            session_id: s.session_id,
            title: Some(s.title),
            summary: Some(s.preview),
            project_dir: s.project_dir,
            created_at: s.last_active_at,
            last_active_at: s.last_active_at,
            source_path: s.source_path,
            resume_command: s.resume_command,
        }
    }
}

/// Strip formatting and tags from Antigravity user input / prompts.
pub fn clean_antigravity_snippet(raw: &str) -> String {
    let mut text = raw.trim();
    if let Some(start) = text.find("<USER_REQUEST>") {
        if let Some(end) = text[start..].find("</USER_REQUEST>") {
            text = text[start + "<USER_REQUEST>".len()..start + end].trim();
        }
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('<'))
        .collect();
    if lines.is_empty() {
        text.chars().take(100).collect()
    } else {
        lines.join(" ").chars().take(100).collect()
    }
}

/// Scan Antigravity sessions from ~/.gemini/antigravity-cli, ~/.gemini/antigravity, and ~/.gemini/antigravity-ide.
pub fn scan_antigravity_sessions(home: &Path, limit: usize) -> Vec<AntigravitySessionMeta> {
    let mut sessions = vec![];
    let gemini_dir = home.join(".gemini");
    if !gemini_dir.is_dir() {
        return sessions;
    }

    // 1. Scan Antigravity CLI sessions
    let cli_dir = gemini_dir.join("antigravity-cli");
    if cli_dir.is_dir() {
        scan_cli_sessions(&cli_dir, limit, &mut sessions);
    }

    // 2. Scan Antigravity App (~/.gemini/antigravity) and legacy IDE (~/.gemini/antigravity-ide) sessions
    let app_dir = gemini_dir.join("antigravity");
    if app_dir.is_dir() {
        scan_ide_sessions(&app_dir, &mut sessions);
    }
    let ide_dir = gemini_dir.join("antigravity-ide");
    if ide_dir.is_dir() {
        scan_ide_sessions(&ide_dir, &mut sessions);
    }

    // Deduplicate across roots, preferring entries whose source_path points to a readable transcript.
    let mut deduped: Vec<AntigravitySessionMeta> = Vec::with_capacity(sessions.len());
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for meta in sessions {
        let key = format!("{}:{}", meta.source, meta.session_id);
        match seen.get(&key).copied() {
            None => {
                seen.insert(key, deduped.len());
                deduped.push(meta);
            }
            Some(idx) => {
                if has_transcript_file(&meta.source_path)
                    && !has_transcript_file(&deduped[idx].source_path)
                {
                    deduped[idx] = meta;
                }
            }
        }
    }

    // Sort descending by last_active_at. `usize::MAX` keeps every session.
    deduped.sort_by_key(|s| std::cmp::Reverse(s.last_active_at));
    if limit != usize::MAX {
        deduped.truncate(limit);
    }
    deduped
}

fn has_transcript_file(source_path: &str) -> bool {
    let p = Path::new(source_path);
    matches!(
        p.file_name().and_then(|n| n.to_str()),
        Some("transcript_full.jsonl" | "transcript.jsonl")
    ) && p.is_file()
}

fn resolve_brain_source_path(brain_session: &Path) -> Option<PathBuf> {
    let logs = brain_session.join(".system_generated").join("logs");
    for name in ["transcript_full.jsonl", "transcript.jsonl", "overview.txt"] {
        let candidate = logs.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn valid_antigravity_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, Clone)]
struct AntigravitySummaryRow {
    title: String,
    preview: String,
    project_dir: Option<String>,
    last_active_at: Option<i64>,
}

fn parse_antigravity_timestamp_str(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%.f") {
        return Some(dt.and_utc().timestamp_millis());
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Some(dt.and_utc().timestamp_millis());
    }
    None
}

fn read_antigravity_summaries(root_dir: &Path) -> std::collections::HashMap<String, AntigravitySummaryRow> {
    let mut map = std::collections::HashMap::new();
    let db_path = root_dir.join("conversation_summaries.db");
    if !db_path.is_file() {
        return map;
    }
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return map;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT conversation_id, title, workspace_uris, preview, last_modified_time FROM conversation_summaries",
    ) else {
        return map;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0).unwrap_or_default(),
            r.get::<_, String>(1).unwrap_or_default(),
            r.get::<_, String>(2).unwrap_or_default(),
            r.get::<_, String>(3).unwrap_or_default(),
            r.get::<_, String>(4).unwrap_or_default(),
        ))
    }) else {
        return map;
    };
    for (id, title, uris, preview, modified) in rows.flatten() {
        if !valid_antigravity_session_id(&id) {
            continue;
        }
        let project_dir = serde_json::from_str::<Vec<String>>(&uris)
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|uri| url::Url::parse(&uri).ok()?.to_file_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let last_active_at = parse_antigravity_timestamp_str(&modified);
        map.insert(
            id,
            AntigravitySummaryRow {
                title: title.trim().to_string(),
                preview: preview.trim().chars().take(160).collect(),
                project_dir,
                last_active_at,
            },
        );
    }
    map
}

fn first_user_snippet_from_log(path: &Path) -> (String, Option<i64>, Option<String>) {
    let mut title = String::new();
    let mut ts = None;
    let mut ws = None;
    let Ok(file) = std::fs::File::open(path) else {
        return (title, ts, ws);
    };
    use std::io::{BufRead, Read};
    let reader = std::io::BufReader::new(file.take(65_536));
    for (idx, line) in reader.lines().map_while(Result::ok).enumerate() {
        if idx >= 40 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.len() > 32_768 {
            continue;
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        if ts.is_none() {
            if let Some(created_at) = val.get("created_at").and_then(|c| c.as_str()) {
                ts = parse_antigravity_timestamp_str(created_at);
            }
        }
        let rec_type = val.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if let Some(content) = val.get("content").and_then(|c| c.as_str()) {
            if ws.is_none() {
                if let Some(pos) = content.find("Active Document:") {
                    let doc_line = content[pos + 16..].lines().next().unwrap_or("").trim();
                    if let Some(dir) = std::path::Path::new(doc_line).parent() {
                        ws = Some(dir.to_string_lossy().to_string());
                    }
                }
            }
            if title.is_empty() && (idx == 0 || rec_type == "USER_INPUT") {
                title = clean_antigravity_snippet(content);
            }
        }
        if !title.is_empty() && ts.is_some() {
            break;
        }
    }
    (title, ts, ws)
}

fn scan_cli_sessions(cli_dir: &Path, limit: usize, out: &mut Vec<AntigravitySessionMeta>) {
    use std::collections::HashMap;
    use std::io::BufRead;

    // A map from conversationId -> (timestamp, workspace, display_prompt)
    let mut history_map: HashMap<String, (Option<i64>, Option<String>, String)> = HashMap::new();
    let history_file = cli_dir.join("history.jsonl");
    if let Ok(file) = std::fs::File::open(&history_file) {
        let reader = std::io::BufReader::new(file);
        for line in reader.lines().map_while(Result::ok) {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            let cid = val.get("conversationId").and_then(|v| v.as_str()).unwrap_or("").trim();
            if cid.is_empty() {
                continue;
            }
            let ts = val.get("timestamp").and_then(|v| v.as_i64());
            let ws = val.get("workspace").and_then(|v| v.as_str()).map(String::from);
            let display = val.get("display").and_then(|v| v.as_str()).unwrap_or("").trim();
            if let Some(entry) = history_map.get_mut(cid) {
                if ts.is_some() && (entry.0.is_none() || ts > entry.0) {
                    entry.0 = ts;
                }
                if ws.is_some() {
                    entry.1 = ws;
                }
                if !display.is_empty() {
                    entry.2 = display.to_string();
                }
            } else {
                history_map.insert(cid.to_string(), (ts, ws, display.to_string()));
            }
        }
    }

    let mut summaries = read_antigravity_summaries(cli_dir);
    let mut seen_cids: std::collections::HashSet<String> = std::collections::HashSet::new();

    // Pass 1: collect cheap metadata only and keep top-K newest brain dirs.
    let brain_dir = cli_dir.join("brain");
    let mut candidates: Vec<(i64, String, PathBuf, Option<i64>, Option<String>, String, Option<AntigravitySummaryRow>)> =
        Vec::new();
    if let Ok(entries) = std::fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let cid = entry.file_name().to_string_lossy().to_string();
            if !valid_antigravity_session_id(&cid) {
                continue;
            }
            seen_cids.insert(cid.clone());
            let (mut ts, mut ws, prompt) = history_map
                .remove(&cid)
                .unwrap_or_else(|| (None, None, String::new()));
            let summary_row = summaries.remove(&cid);
            if let Some(row) = &summary_row {
                if ws.is_none() {
                    ws = row.project_dir.clone();
                }
                if row.last_active_at.is_some() && ts.is_none() {
                    ts = row.last_active_at;
                }
            }
            let ts_hint = ts.unwrap_or_else(|| {
                entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0)
            });
            candidates.push((ts_hint, cid, path, ts, ws, prompt, summary_row));
        }
    }

    candidates.sort_unstable_by_key(|c| std::cmp::Reverse(c.0));
    if limit != usize::MAX {
        candidates.truncate(limit.saturating_add(32));
    }

    // Pass 2: resolve transcript source path & read headers only for top-K candidates.
    for (ts_hint, cid, path, mut ts, mut ws, prompt, summary_row) in candidates {
        let source_path = resolve_brain_source_path(&path).unwrap_or_else(|| path.clone());

        let mut title = summary_row
            .as_ref()
            .map(|r| r.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                if !prompt.is_empty() {
                    clean_antigravity_snippet(&prompt)
                } else {
                    String::new()
                }
            });
        let mut preview = summary_row
            .as_ref()
            .map(|r| r.preview.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_default();

        // If title/ts missing, inspect bounded transcript log header.
        if (title.is_empty() || ts.is_none()) && source_path.is_file() {
            let (log_title, log_ts, log_ws) = first_user_snippet_from_log(&source_path);
            if title.is_empty() {
                title = log_title;
            }
            if ts.is_none() {
                ts = log_ts;
            }
            if ws.is_none() {
                ws = log_ws;
            }
        }

        if ts.is_none() && ts_hint > 0 {
            ts = Some(ts_hint);
        }

        if title.is_empty() {
            title = format!("CLI Session {}", if cid.len() >= 8 { &cid[..8] } else { &cid });
        }
        if preview.is_empty() {
            preview = title.clone();
        }

        out.push(AntigravitySessionMeta {
            session_id: cid.clone(),
            source: "cli".into(),
            title,
            preview,
            project_dir: ws,
            last_active_at: ts,
            step_count: 0,
            source_path: source_path.to_string_lossy().to_string(),
            resume_command: Some(format!("agy --conversation={cid}")),
        });
    }

    // Any remaining items in history_map without brain folder
    let conv_dir = cli_dir.join("conversations");
    for (cid, (ts, ws, display)) in history_map {
        seen_cids.insert(cid.clone());
        let summary_row = summaries.remove(&cid);
        let title = summary_row
            .as_ref()
            .map(|r| r.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                if !display.is_empty() {
                    clean_antigravity_snippet(&display)
                } else {
                    format!("CLI Session {}", if cid.len() >= 8 { &cid[..8] } else { &cid })
                }
            });
        let preview = summary_row
            .as_ref()
            .map(|r| r.preview.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| title.clone());
        let pb_path = conv_dir.join(format!("{cid}.pb"));
        let source_path = if pb_path.is_file() {
            pb_path
        } else {
            conv_dir.join(format!("{cid}.db"))
        };
        out.push(AntigravitySessionMeta {
            session_id: cid.clone(),
            source: "cli".into(),
            title,
            preview,
            project_dir: ws.or_else(|| summary_row.and_then(|r| r.project_dir)),
            last_active_at: ts,
            step_count: 0,
            source_path: source_path.to_string_lossy().to_string(),
            resume_command: Some(format!("agy --conversation={cid}")),
        });
    }

    // Orphan CLI conversation files (.pb preferred over .db) without brain folder or history entry
    if let Ok(entries) = std::fs::read_dir(&conv_dir) {
        let mut orphans: std::collections::BTreeMap<String, PathBuf> =
            std::collections::BTreeMap::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str());
            if !matches!(ext, Some("pb" | "db")) {
                continue;
            }
            let Some(cid) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !valid_antigravity_session_id(cid) || seen_cids.contains(cid) {
                continue;
            }
            let is_pb = ext == Some("pb");
            match orphans.get(cid) {
                None => {
                    orphans.insert(cid.to_string(), path);
                }
                Some(existing)
                    if is_pb && existing.extension().and_then(|e| e.to_str()) != Some("pb") =>
                {
                    orphans.insert(cid.to_string(), path);
                }
                _ => {}
            }
        }
        for (cid, path) in orphans {
            seen_cids.insert(cid.clone());
            let summary_row = summaries.remove(&cid);
            let mut ts = summary_row.as_ref().and_then(|r| r.last_active_at);
            if ts.is_none() {
                ts = path
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64);
            }
            let title = summary_row
                .as_ref()
                .map(|r| r.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| {
                    format!("CLI Session {}", if cid.len() >= 8 { &cid[..8] } else { &cid })
                });
            let preview = summary_row
                .as_ref()
                .map(|r| r.preview.clone())
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| title.clone());
            let project_dir = summary_row.and_then(|r| r.project_dir);
            out.push(AntigravitySessionMeta {
                session_id: cid.clone(),
                source: "cli".into(),
                title,
                preview,
                project_dir,
                last_active_at: ts,
                step_count: 0,
                source_path: path.to_string_lossy().to_string(),
                resume_command: Some(format!("agy --conversation={cid}")),
            });
        }
    }
}

fn scan_ide_sessions(ide_dir: &Path, out: &mut Vec<AntigravitySessionMeta>) {
    use std::collections::BTreeSet;

    let conv_dir = ide_dir.join("conversations");
    let brain_dir = ide_dir.join("brain");
    let mut summaries = read_antigravity_summaries(ide_dir);

    let mut cids = BTreeSet::new();
    if let Ok(entries) = std::fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let cid = entry.file_name().to_string_lossy().to_string();
                if valid_antigravity_session_id(&cid) {
                    cids.insert(cid);
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(&conv_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("pb") {
                if let Some(cid) = path.file_stem().and_then(|s| s.to_str()) {
                    if valid_antigravity_session_id(cid) {
                        cids.insert(cid.to_string());
                    }
                }
            }
        }
    }
    for cid in summaries.keys() {
        cids.insert(cid.clone());
    }

    for cid in cids {
        let pb_path = conv_dir.join(format!("{cid}.pb"));
        let brain_session = brain_dir.join(&cid);
        let summary_row = summaries.remove(&cid);

        let mut ts = summary_row.as_ref().and_then(|r| r.last_active_at);
        if ts.is_none() {
            if let Ok(meta) = pb_path.metadata().or_else(|_| brain_session.metadata()) {
                if let Ok(mtime) = meta.modified() {
                    let duration = mtime
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default();
                    ts = Some(duration.as_millis() as i64);
                }
            }
        }

        let source_path = resolve_brain_source_path(&brain_session).unwrap_or_else(|| {
            if pb_path.is_file() {
                pb_path.clone()
            } else {
                brain_session.clone()
            }
        });

        let mut title = summary_row
            .as_ref()
            .map(|r| r.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_default();
        let mut preview = summary_row
            .as_ref()
            .map(|r| r.preview.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_default();
        let mut ws = summary_row.and_then(|r| r.project_dir);

        if source_path.is_file() && source_path != pb_path {
            let (log_title, log_ts, log_ws) = first_user_snippet_from_log(&source_path);
            if title.is_empty() {
                title = log_title;
            }
            if ts.is_none() {
                ts = log_ts;
            }
            if ws.is_none() {
                ws = log_ws;
            }
        }

        if title.is_empty() {
            for fallback in ["task.md", "implementation_plan.md"] {
                let fp = brain_session.join(fallback);
                if fp.is_file() {
                    if let Ok(content) = std::fs::read_to_string(&fp) {
                        title = content
                            .lines()
                            .map(str::trim)
                            .find(|l| !l.is_empty() && !l.starts_with("<!--"))
                            .map(|l| l.trim_start_matches('#').trim().to_string())
                            .unwrap_or_default();
                        if !title.is_empty() {
                            break;
                        }
                    }
                }
            }
        }

        if title.is_empty() {
            title = format!("App Session {}", if cid.len() >= 8 { &cid[..8] } else { &cid });
        }
        if preview.is_empty() {
            preview = title.clone();
        }

        out.push(AntigravitySessionMeta {
            session_id: cid,
            source: "app".into(),
            title,
            preview,
            project_dir: ws,
            last_active_at: ts,
            step_count: 0,
            source_path: source_path.to_string_lossy().to_string(),
            resume_command: None,
        });
    }
}

pub fn delete_antigravity_session(home: &Path, session: &AntigravitySessionMeta) -> Result<(), String> {
    let gemini_dir = home.join(".gemini");
    if session.source == "cli" {
        let cli_dir = gemini_dir.join("antigravity-cli");
        let brain_path = cli_dir.join("brain").join(&session.session_id);
        if brain_path.exists() {
            let _ = std::fs::remove_dir_all(&brain_path);
        }
        let conv_dir = cli_dir.join("conversations");
        for ext in ["db", "db-wal", "db-shm", "pb"] {
            let conv_path = conv_dir.join(format!("{}.{ext}", session.session_id));
            if conv_path.exists() {
                let _ = std::fs::remove_file(&conv_path);
            }
        }
        let annot_path = cli_dir
            .join("annotations")
            .join(format!("{}.pbtxt", session.session_id));
        if annot_path.exists() {
            let _ = std::fs::remove_file(&annot_path);
        }
        Ok(())
    } else {
        for dir_name in ["antigravity", "antigravity-ide"] {
            let ide_dir = gemini_dir.join(dir_name);
            let brain_path = ide_dir.join("brain").join(&session.session_id);
            if brain_path.exists() {
                let _ = std::fs::remove_dir_all(&brain_path);
            }
            let conv_path = ide_dir.join("conversations").join(format!("{}.pb", session.session_id));
            if conv_path.exists() {
                let _ = std::fs::remove_file(&conv_path);
            }
            let annot_path = ide_dir.join("annotations").join(format!("{}.pbtxt", session.session_id));
            if annot_path.exists() {
                let _ = std::fs::remove_file(&annot_path);
            }
        }
        Ok(())
    }
}

/// Filter Antigravity sessions whose `last_active_at` is older than
/// `older_than_days` relative to `now_ms`.
pub fn filter_stale_antigravity_sessions(
    sessions: &[AntigravitySessionMeta],
    older_than_days: u32,
    now_ms: i64,
) -> Vec<AntigravitySessionMeta> {
    let cutoff_ms = now_ms - (older_than_days as i64).saturating_mul(86_400_000);
    sessions
        .iter()
        .filter(|s| s.last_active_at.is_some_and(|ts| ts < cutoff_ms))
        .cloned()
        .collect()
}

/// Delete multiple Antigravity sessions in a batch.
///
/// Returns `(deleted_count, failed_count)`.
pub fn delete_antigravity_sessions_batch(
    home: &Path,
    sessions: &[AntigravitySessionMeta],
) -> (usize, usize) {
    let mut deleted = 0usize;
    let mut failed = 0usize;
    for s in sessions {
        match delete_antigravity_session(home, s) {
            Ok(()) => deleted += 1,
            Err(_) => failed += 1,
        }
    }
    (deleted, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tier_normalization() {
        assert_eq!(normalize_subscription_tier("free-tier"), "FREE");
        assert_eq!(normalize_subscription_tier("Antigravity Starter Quota"), "FREE");
        assert_eq!(normalize_subscription_tier("g1-plus-tier"), "PLUS");
        assert_eq!(normalize_subscription_tier("Google AI Plus"), "PLUS");
        assert_eq!(normalize_subscription_tier("g1-pro-tier"), "PRO");
        assert_eq!(normalize_subscription_tier("Google AI Pro"), "PRO");
        assert_eq!(normalize_subscription_tier("g1-ultra-tier"), "ULTRA");
        assert_eq!(normalize_subscription_tier("Google AI Ultra"), "ULTRA");
        assert_eq!(normalize_subscription_tier("helium"), "ULTRA");
        assert_eq!(normalize_subscription_tier("enterprise-tier"), "ENTERPRISE");
    }

    #[test]
    fn test_account_is_token_expiring() {
        let now = Utc::now().timestamp();
        let mut acc = AntigravityAccount::new(
            "1".into(),
            "test@example.com".into(),
            "token".into(),
            "refresh".into(),
            now + 100, // Expires in 100s (< 300s)
        );
        assert!(acc.is_token_expiring());

        acc.expiry_timestamp = now + 3600; // Expires in 1 hour (> 300s)
        assert!(!acc.is_token_expiring());
    }

    #[test]
    fn test_store_serialization_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = AntigravityStore::default();
        let acc = AntigravityAccount::new(
            "acc-1".into(),
            "alice@example.com".into(),
            "access".into(),
            "refresh".into(),
            Utc::now().timestamp() + 3600,
        );
        store.accounts.push(acc);
        store.active_account_id = Some("acc-1".into());

        save_store(temp.path(), &store).unwrap();
        let loaded = load_store(temp.path());
        assert_eq!(loaded.accounts.len(), 1);
        assert_eq!(loaded.accounts[0].email, "alice@example.com");
        assert_eq!(loaded.active_account_id.as_deref(), Some("acc-1"));
    }

    #[test]
    fn test_extract_refresh_token_from_payload() {
        let payload1 = r#"{"token":{"access_token":"at","refresh_token":"rt-123","token_type":"Bearer","expiry":"2026-09-19T20:00:00Z"},"auth_method":"consumer"}"#;
        assert_eq!(extract_refresh_token_from_payload(payload1).unwrap(), "rt-123");

        let payload2 = r#"{"refresh_token":"rt-456"}"#;
        assert_eq!(extract_refresh_token_from_payload(payload2).unwrap(), "rt-456");

        let payload3 = r#"{"other":"none"}"#;
        assert!(extract_refresh_token_from_payload(payload3).is_err());
    }

    #[test]
    fn test_file_credentials_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let acc = AntigravityAccount::new(
            "acc-1".into(),
            "bob@example.com".into(),
            "access-123".into(),
            "refresh-xyz".into(),
            Utc::now().timestamp() + 3600,
        );

        write_file_credentials(temp.path(), &acc).unwrap();
        let read_rt = read_file_credentials(temp.path()).unwrap();
        assert_eq!(read_rt, "refresh-xyz");

        // Verify google_accounts.json was also written
        let accounts_json_path = temp.path().join(".gemini").join("google_accounts.json");
        assert!(accounts_json_path.exists());
        let content = std::fs::read_to_string(accounts_json_path).unwrap();
        assert!(content.contains("bob@example.com"));
    }

    #[test]
    fn test_store_account_management() {
        let mut store = AntigravityStore::default();
        let acc1 = AntigravityAccount::new("id-1".into(), "user1@gmail.com".into(), "a1".into(), "r1".into(), 1000);
        let mut acc2 = AntigravityAccount::new("id-2".into(), "user2@gmail.com".into(), "a2".into(), "r2".into(), 1000);
        acc2.is_active = true;

        store.accounts.push(acc1);
        store.accounts.push(acc2);
        store.active_account_id = Some("id-2".into());

        assert_eq!(store.get_active_account().unwrap().id, "id-2");
        assert_eq!(store.get_account("id-1").unwrap().email, "user1@gmail.com");

        assert!(store.remove_account("id-2"));
        assert_eq!(store.accounts.len(), 1);
        assert_eq!(store.active_account_id.as_deref(), Some("id-1"));
    }

    #[test]
    fn test_import_from_antigravity_manager_preserves_quota() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join(".antigravity_tools");
        std::fs::create_dir_all(base.join("accounts")).unwrap();

        let accounts_index = serde_json::json!({
            "version": "2.0",
            "current_account_id": "acc-1",
            "accounts": [
                { "id": "acc-1", "email": "pro@example.com" }
            ]
        });
        std::fs::write(base.join("accounts.json"), accounts_index.to_string()).unwrap();

        let detail = serde_json::json!({
            "email": "pro@example.com",
            "token": {
                "access_token": "at",
                "refresh_token": "rt",
                "expiry_timestamp": 1800000000,
                "project_id": "p-1"
            },
            "quota": {
                "is_forbidden": false,
                "subscription_tier": "PRO",
                "models": [
                    {
                        "name": "gemini-3.8-flash",
                        "percentage": 95,
                        "reset_time": "2026-09-21T07:23:40Z"
                    }
                ],
                "quota_groups": [
                    {
                        "display_name": "Gemini Models",
                        "buckets": [
                            {
                                "window": "5h",
                                "remaining_fraction": 0.95,
                                "reset_time": "2026-09-21T07:23:40Z"
                            }
                        ]
                    }
                ]
            }
        });
        std::fs::write(base.join("accounts").join("acc-1.json"), detail.to_string()).unwrap();

        let imported = import_from_antigravity_manager(temp.path()).unwrap();
        assert_eq!(imported.len(), 1);
        let acc = &imported[0];
        assert_eq!(acc.email, "pro@example.com");
        // Fixture declares PRO with only gemini-3.8-flash (no Argon/Neon), so it reclassifies as PLUS
        assert_eq!(acc.tier.as_deref(), Some("PLUS"));
        let q = acc.quota.as_ref().unwrap();
        assert!(!q.is_forbidden);
        assert_eq!(q.models.len(), 1);
        assert_eq!(q.models[0].percentage, 95);
        assert_eq!(q.models[0].reset_time, "2026-09-21T07:23:40Z");
        assert_eq!(q.quota_groups.len(), 1);
        assert_eq!(q.quota_groups[0].window, "5h");
        assert_eq!(q.quota_groups[0].reset_time, "2026-09-21T07:23:40Z");
    }

    #[test]
    fn test_scan_antigravity_sessions_mock() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let cli_dir = home.join(".gemini").join("antigravity-cli");
        let ide_dir = home.join(".gemini").join("antigravity-ide");
        std::fs::create_dir_all(cli_dir.join("brain").join("cli-sess-1").join(".system_generated").join("logs")).unwrap();
        std::fs::create_dir_all(ide_dir.join("conversations")).unwrap();

        // Write history.jsonl
        let history_line = r#"{"conversationId":"cli-sess-1","display":"CLI prompt test","timestamp":1700000000000,"workspace":"/test/project"}"#;
        std::fs::write(cli_dir.join("history.jsonl"), format!("{history_line}\n")).unwrap();

        // Write transcript.jsonl
        let transcript = r#"{"type":"USER_INPUT","content":"<USER_REQUEST>\nCLI prompt test\n</USER_REQUEST>"}"#;
        std::fs::write(
            cli_dir.join("brain").join("cli-sess-1").join(".system_generated").join("logs").join("transcript.jsonl"),
            transcript,
        ).unwrap();

        // Write IDE .pb
        std::fs::write(ide_dir.join("conversations").join("ide-sess-1.pb"), b"mock").unwrap();

        let sessions = scan_antigravity_sessions(home, 10);
        assert_eq!(sessions.len(), 2);
        let cli_sess = sessions.iter().find(|s| s.source == "cli").unwrap();
        assert_eq!(cli_sess.session_id, "cli-sess-1");
        assert_eq!(cli_sess.title, "CLI prompt test");
        assert_eq!(cli_sess.project_dir.as_deref(), Some("/test/project"));
        assert_eq!(cli_sess.resume_command.as_deref(), Some("agy --conversation=cli-sess-1"));

        let ide_sess = sessions.iter().find(|s| s.source == "app").unwrap();
        assert_eq!(ide_sess.session_id, "ide-sess-1");
        assert!(ide_sess.title.contains("ide-sess"));
    }

    #[test]
    fn test_scan_antigravity_main_app_dir_and_summaries_db() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let app_dir = home.join(".gemini").join("antigravity");
        let logs = app_dir
            .join("brain")
            .join("app-conv-42")
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("transcript.jsonl"), r#"{"step_index":0,"type":"USER_INPUT","content":"truncated"}"#).unwrap();
        std::fs::write(logs.join("transcript_full.jsonl"), r#"{"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nfull prompt\n</USER_REQUEST>"}"#).unwrap();

        let project = home.join("my_project");
        let workspace_uris = serde_json::to_string(&[
            url::Url::from_file_path(&project).unwrap().to_string(),
        ])
        .unwrap();
        let db = rusqlite::Connection::open(app_dir.join("conversation_summaries.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE conversation_summaries(conversation_id TEXT, title TEXT, workspace_uris TEXT, preview TEXT, last_modified_time TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO conversation_summaries VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                "app-conv-42",
                "Summary Title",
                workspace_uris,
                "Detailed preview text",
                "2026-10-13T17:26:12Z"
            ],
        )
        .unwrap();

        let sessions = scan_antigravity_sessions(home, usize::MAX);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].source, "app");
        assert_eq!(sessions[0].title, "Summary Title");
        assert_eq!(sessions[0].preview, "Detailed preview text");
        assert_eq!(
            sessions[0].project_dir.as_deref(),
            Some(project.to_string_lossy().as_ref())
        );
        assert!(sessions[0].source_path.ends_with("transcript_full.jsonl"));
    }

    #[test]
    fn test_is_auto_refresh_due() {
        assert!(is_auto_refresh_due(None, 15));
        assert!(!is_auto_refresh_due(None, 0));

        let now = chrono::Utc::now();
        let recent = (now - chrono::Duration::minutes(5)).to_rfc3339();
        assert!(!is_auto_refresh_due(Some(&recent), 15));
        assert!(is_auto_refresh_due(Some(&recent), 5));

        let old = (now - chrono::Duration::minutes(20)).to_rfc3339();
        assert!(is_auto_refresh_due(Some(&old), 15));
    }

    #[test]
    fn test_extract_tokens_from_text() {
        // Single token
        let t1 = "1//04abcdefghijklmnopqrstuvwxyz_1234567890";
        assert_eq!(extract_tokens_from_text(t1), vec![t1]);

        // JSON array of strings
        let json_arr = r#"["1//04abcdefghijklmnopqrstuvwxyz_1234567890", "1//04secondtoken1234567890abcdefghijklm"]"#;
        assert_eq!(
            extract_tokens_from_text(json_arr),
            vec!["1//04abcdefghijklmnopqrstuvwxyz_1234567890", "1//04secondtoken1234567890abcdefghijklm"]
        );

        // JSON array of objects with refresh_token
        let json_objs = r#"[{"refresh_token": "1//04abcdefghijklmnopqrstuvwxyz_1234567890"}, {"refresh_token": "1//04secondtoken1234567890abcdefghijklm"}]"#;
        assert_eq!(
            extract_tokens_from_text(json_objs),
            vec!["1//04abcdefghijklmnopqrstuvwxyz_1234567890", "1//04secondtoken1234567890abcdefghijklm"]
        );

        // Single RT JSON object (matching article schema)
        let rt_json = r#"{
            "access_token": "ya29.a0AdMD6Etest",
            "refresh_token": "1//04abcdefghijklmnopqrstuvwxyz_1234567890",
            "email": "your-account@gmail.com",
            "project_id": "artful-wave-xxxxx",
            "type": "antigravity"
        }"#;
        assert_eq!(
            extract_tokens_from_text(rt_json),
            vec!["1//04abcdefghijklmnopqrstuvwxyz_1234567890"]
        );

        // Markdown code fence wrapped JSON
        let markdown_json = r#"```json
{
  "refreshToken": "1//04abcdefghijklmnopqrstuvwxyz_1234567890"
}
```"#;
        assert_eq!(
            extract_tokens_from_text(markdown_json),
            vec!["1//04abcdefghijklmnopqrstuvwxyz_1234567890"]
        );

        // Mixed text with duplicates
        let mixed = "Here is token: 1//04abcdefghijklmnopqrstuvwxyz_1234567890 and again 1//04abcdefghijklmnopqrstuvwxyz_1234567890 and another 1//04secondtoken1234567890abcdefghijklm end";
        assert_eq!(
            extract_tokens_from_text(mixed),
            vec!["1//04abcdefghijklmnopqrstuvwxyz_1234567890", "1//04secondtoken1234567890abcdefghijklm"]
        );
    }

    #[test]
    fn test_extract_oauth_state_from_real_db_if_present() {
        for db_path in get_all_candidate_db_paths(None) {
            if db_path.exists() {
                if let Ok(_state) = extract_oauth_state_from_file(&db_path) {
                    return;
                }
            }
        }
    }

    #[test]
    fn test_print_auth_url() {
        let session = OAuthServerSession::start().unwrap();
        println!("AUTH_URL: {}", session.auth_url);
        assert!(
            session.auth_url.contains("https%3A%2F%2Fwww.googleapis.com%2Fauth%2Faicode"),
            "OAuth URL must include https://www.googleapis.com/auth/aicode scope"
        );

        let temp = tempfile::tempdir().unwrap();
        let acc = AntigravityAccount::new(
            "id-scope".into(),
            "scope@example.com".into(),
            "at-scope".into(),
            "1//04rt_scope_account_1234567890".into(),
            1800000000,
        );
        write_file_credentials(temp.path(), &acc).unwrap();
        let creds_content = std::fs::read_to_string(temp.path().join(".gemini").join("oauth_creds.json")).unwrap();
        assert!(
            creds_content.contains("https://www.googleapis.com/auth/aicode"),
            "oauth_creds.json must include https://www.googleapis.com/auth/aicode scope"
        );
    }

    #[test]
    fn test_import_from_antigravity_manager_live() {
        if let Ok(home_str) = std::env::var("USERPROFILE") {
            let home = PathBuf::from(home_str);
            if let Ok(accs) = import_from_antigravity_manager(&home) {
                println!("Successfully imported {} accounts from Antigravity Manager!", accs.len());
                for a in &accs {
                    println!("  Account: {} (tier: {:?}, active: {})", a.email, a.tier, a.is_active);
                }
                assert!(!accs.is_empty());
            }

            if let Ok(all_accs) = import_all_local_accounts(&home) {
                println!("Successfully imported {} total local accounts!", all_accs.len());
                assert!(!all_accs.is_empty());
            }
        }
    }

    #[test]
    fn test_tier_detection_free_not_misidentified_as_pro() {
        assert_eq!(normalize_subscription_tier("free-tier"), "FREE");
        assert_eq!(normalize_subscription_tier("FREE"), "FREE");
        assert_eq!(normalize_subscription_tier("standard-tier"), "FREE");
        assert_eq!(normalize_subscription_tier("pro"), "PRO");
        assert_eq!(normalize_subscription_tier("gemini-code-assist-pro"), "PRO");
        assert_eq!(normalize_subscription_tier("google-one-ai-ultra"), "ULTRA");

        let free_load_resp: LoadProjectResponse = serde_json::from_str(
            r#"{
                "cloudaicompanionProject": "proj-free-123",
                "currentTier": { "id": "free-tier", "name": "Free Tier" },
                "allowedTiers": [
                    { "id": "free-tier", "isDefault": true },
                    { "id": "pro-tier", "isDefault": false }
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(extract_tier_from_load_project(&free_load_resp), "FREE");

        let pro_load_resp: LoadProjectResponse = serde_json::from_str(
            r#"{
                "cloudaicompanionProject": "proj-pro-123",
                "paidTier": { "id": "gemini-pro-tier", "name": "Pro" },
                "currentTier": { "id": "free-tier" }
            }"#,
        )
        .unwrap();
        assert_eq!(extract_tier_from_load_project(&pro_load_resp), "PRO");
    }

    #[test]
    fn test_db_inject_and_extract_oauth_state_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.vscdb");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)",
            [],
        )
        .unwrap();
        drop(conn);

        let mut acc = AntigravityAccount::new(
            "acc-ide-1".into(),
            "ide_user@example.com".into(),
            "ya29.access_token_xyz".into(),
            "1//04refresh_token_ide_roundtrip_123456".into(),
            1800000000,
        );
        acc.project_id = Some("enterprise-proj-99".into());

        inject_token_to_db(&db_path, &acc).unwrap();

        let extracted = extract_oauth_state_from_file(&db_path).unwrap();
        assert_eq!(
            extracted.refresh_token,
            "1//04refresh_token_ide_roundtrip_123456"
        );
        assert!(extracted.is_gcp_tos);
        assert_eq!(
            extracted.project_id.as_deref(),
            Some("enterprise-proj-99")
        );
    }

    #[test]
    fn test_multi_client_active_detection() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();

        let acc_app = AntigravityAccount::new(
            "id-app".into(),
            "app@example.com".into(),
            "at-app".into(),
            "1//04rt_app_account_1234567890".into(),
            1800000000,
        );
        let acc_ide = AntigravityAccount::new(
            "id-ide".into(),
            "ide@example.com".into(),
            "at-ide".into(),
            "1//04rt_ide_account_1234567890".into(),
            1800000000,
        );
        let acc_cli = AntigravityAccount::new(
            "id-cli".into(),
            "cli@example.com".into(),
            "at-cli".into(),
            "1//04rt_cli_account_1234567890".into(),
            1800000000,
        );

        // Write CLI credentials for acc_cli
        write_agy_cli_credentials(home, &acc_cli).unwrap();
        assert_eq!(
            read_antigravity_cli_credentials(home).as_deref(),
            Some("1//04rt_cli_account_1234567890")
        );

        let mut store = AntigravityStore {
            accounts: vec![acc_app, acc_ide, acc_cli],
            active_account_id: Some("id-app".into()),
            current_target_ide: Some("classic".into()),
            current_classic_account_id: Some("id-app".into()),
            current_ide_account_id: Some("id-ide".into()),
            current_agy_account_id: Some("id-cli".into()),
        };

        let status = sync_store_active_flags(home, &mut store);
        assert_eq!(status.agy_account_id.as_deref(), Some("id-cli"));
        assert!(status.is_agy("id-cli"));
        assert!(store.get_account("id-cli").unwrap().is_active);
    }

    #[test]
    fn test_cli_active_detection_ignores_stale_bak_and_honors_keyring_truth() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();

        let acc_old = AntigravityAccount::new(
            "id-old".into(),
            "old@example.com".into(),
            "at-old".into(),
            "1//04rt_old_bak_account".into(),
            1800000000,
        );
        let acc_real = AntigravityAccount::new(
            "id-real".into(),
            "real@example.com".into(),
            "at-real".into(),
            "1//04rt_real_account".into(),
            1800000000,
        );
        let acc_app = AntigravityAccount::new(
            "id-app".into(),
            "app@example.com".into(),
            "at-app".into(),
            "1//04rt_app_account".into(),
            1800000000,
        );

        // Create ONLY stale `.bak` files pointing to `acc_old`, without live `antigravity-oauth-token`
        // or `jetski-standalone-oauth-token`.
        let cli_dir = home.join(".gemini").join("antigravity-cli");
        std::fs::create_dir_all(&cli_dir).unwrap();
        let stale_payload = serde_json::json!({
            "token": { "refresh_token": acc_old.refresh_token },
            "id_token_email": acc_old.email
        })
        .to_string();
        std::fs::write(cli_dir.join("antigravity-oauth-token.bak"), &stale_payload).unwrap();
        std::fs::write(cli_dir.join("antigravity-oauth-token.antigravity.bak"), &stale_payload).unwrap();

        assert!(
            read_live_agy_file_credentials(home).is_none(),
            "Live CLI detection must ignore stale .bak backup files"
        );
        // Import discovery still finds `.bak`
        assert_eq!(
            read_antigravity_cli_credentials(home).as_deref(),
            Some("1//04rt_old_bak_account")
        );

        let store = AntigravityStore {
            accounts: vec![acc_old.clone(), acc_real.clone(), acc_app.clone()],
            active_account_id: Some("id-app".into()),
            current_target_ide: Some("classic".into()),
            current_classic_account_id: Some("id-app".into()),
            current_ide_account_id: None,
            current_agy_account_id: Some("id-real".into()),
        };

        // 1. When live keyring holds `acc_app` (e.g. Classic or running `agy` wrote to Keyring),
        //    even though `current_target_ide == "classic"` and `current_agy_account_id == "id-real"`,
        //    CLI badge must truthfully reflect `id-app` (what `agy` will actually use).
        let keyring_app = KeyringCredential {
            refresh_token: acc_app.refresh_token.clone(),
            id_token_email: Some(acc_app.email.clone()),
        };
        let status = detect_active_clients_status_with_keyring(home, &store, Some(&keyring_app));
        assert_eq!(status.agy_account_id.as_deref(), Some("id-app"));
        assert_eq!(status.classic_account_id.as_deref(), Some("id-app"));

        // 2. When keyring refresh_token rotated (unknown RT) but `id_token_email` matches `acc_real`,
        //    it must still resolve to `id-real` and NOT fall back to `.bak` (`id-old`).
        let rotated_keyring = KeyringCredential {
            refresh_token: "1//04rotated_refresh_token_new".into(),
            id_token_email: Some("REAL@EXAMPLE.COM".into()),
        };
        let status_rotated =
            detect_active_clients_status_with_keyring(home, &store, Some(&rotated_keyring));
        assert_eq!(status_rotated.agy_account_id.as_deref(), Some("id-real"));

        // 3. When Keyring is unavailable and only `.bak` exists (no live file), fallback must NOT select `.bak`.
        let status_no_keyring = detect_active_clients_status_with_keyring(home, &store, None);
        assert_eq!(status_no_keyring.agy_account_id.as_deref(), Some("id-real"));

        // 4. Switching non-agy (`sync_agy_cli = false`) writes `jetski-standalone-oauth-token`
        //    without creating or overwriting `antigravity-oauth-token` ([FIX #3728]).
        write_file_credentials_for_target(home, &acc_app, false).unwrap();
        assert!(home.join(".gemini").join("jetski-standalone-oauth-token").exists());
        assert!(!cli_dir.join("antigravity-oauth-token").exists());

        // Switching `agy` (`sync_agy_cli = true`) writes `antigravity-oauth-token` too.
        write_file_credentials_for_target(home, &acc_real, true).unwrap();
        assert!(cli_dir.join("antigravity-oauth-token").exists());
    }

    #[test]
    fn filter_stale_antigravity_sessions_respects_cutoff() {
        let now_ms = 1_700_000_000_000_i64;
        let day_ms = 86_400_000_i64;
        let mk = |id: &str, last_active_at: Option<i64>| AntigravitySessionMeta {
            session_id: id.into(),
            source: "cli".into(),
            title: id.into(),
            preview: String::new(),
            project_dir: None,
            last_active_at,
            step_count: 1,
            source_path: format!("/tmp/{id}"),
            resume_command: None,
        };
        let list = vec![
            mk("old", Some(now_ms - 15 * day_ms)),
            mk("recent", Some(now_ms - 5 * day_ms)),
            mk("none", None),
        ];
        let stale = filter_stale_antigravity_sessions(&list, 14, now_ms);
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].session_id, "old");
    }

    #[test]
    fn test_extract_gemini4_codename_and_group_detection() {
        assert_eq!(extract_gemini4_codename("gemini-4-neon-high"), Some("neon".to_string()));
        assert_eq!(extract_gemini4_codename("gemini-4-argon-high"), Some("argon".to_string()));
        assert_eq!(extract_gemini4_codename("gemini-pro-orchestrator-g1-pro"), Some("neon".to_string()));
        assert_eq!(extract_gemini4_codename("gemini-4-1-flash"), None);
        assert_eq!(extract_gemini4_codename("gemini-4-pro-preview"), None);
        assert_eq!(extract_gemini4_codename("gemini-4-hydrogen-sonar"), None);
        assert_eq!(extract_gemini4_codename("gemini-4-argon-disabled"), None);

        let known = vec!["neon".to_string(), "argon".to_string()];
        // General Gemini/3P pools must not be misclassified as dedicated G4 groups
        assert_eq!(
            extract_group_g4_codename_with_known("gemini models", "gemini-weekly", &known),
            None
        );
        assert_eq!(
            extract_group_g4_codename_with_known("claude and gpt models", "3p-weekly", &known),
            None
        );
        // Dedicated G4 groups are extracted cleanly
        assert_eq!(
            extract_group_g4_codename_with_known("gemini 4 neon", "neon-weekly", &known),
            Some("neon".to_string())
        );
        assert_eq!(
            extract_group_g4_codename_with_known("gemini 4 argon", "gemini-argon-wtu-weekly", &known),
            Some("argon".to_string())
        );
    }

    #[test]
    fn test_model_baseline_compliance_and_proto3_zero_percentage() {
        assert!(!is_model_compliant_with_baseline("gemini-2.5-pro"));
        assert!(!is_model_compliant_with_baseline("gemini-3-flash"));
        assert!(!is_model_compliant_with_baseline("gemini-4-argon-disabled"));
        assert!(!is_model_compliant_with_baseline("gemini-4-hydrogen-sonar"));
        assert!(is_model_compliant_with_baseline("gemini-4-neon-high"));
        assert!(is_model_compliant_with_baseline("gemini-4-argon-high"));
        assert!(is_model_compliant_with_baseline("gemini-3.8-flash-high"));
        assert!(is_model_compliant_with_baseline("claude-opus-5-5-high"));
        assert!(is_model_compliant_with_baseline("claude-sonnet-4-6"));
        assert!(is_model_compliant_with_baseline("gpt-oss-120b-medium"));

        let omitted_exhausted = QuotaInfoJson {
            remaining_fraction: None,
            reset_time: Some("2026-11-24T12:00:00Z".into()),
        };
        assert_eq!(model_quota_percentage(Some(&omitted_exhausted)), Some(0));

        let partial = QuotaInfoJson {
            remaining_fraction: Some(0.42),
            reset_time: Some("2026-11-24T12:00:00Z".into()),
        };
        assert_eq!(model_quota_percentage(Some(&partial)), Some(42));

        let empty = QuotaInfoJson {
            remaining_fraction: None,
            reset_time: None,
        };
        assert_eq!(model_quota_percentage(Some(&empty)), None);
    }

    #[test]
    fn test_ai_plus_detection_and_model_capabilities() {
        let mk_model = |name: &str| ModelQuotaInfo {
            name: name.into(),
            display_name: None,
            percentage: 100,
            reset_time: String::new(),
            supports_thinking: true,
            recommended: true,
        };

        // 1a. True PRO with Neon (no Argon): stays PRO
        let mut neon_pro = AntigravityAccount::new(
            "pro-neon".into(),
            "neon@example.com".into(),
            "at".into(),
            "rt".into(),
            1800000000,
        );
        neon_pro.tier = Some("PRO".into());
        neon_pro.quota = Some(AntigravityQuota {
            models: vec![
                mk_model("gemini-4-neon-high"),
                mk_model("claude-opus-5-5-high"),
                mk_model("gpt-oss-120b-medium"),
            ],
            ..Default::default()
        });
        assert!(neon_pro.has_argon_or_neon());
        assert!(!neon_pro.is_ai_plus());
        assert_eq!(neon_pro.get_effective_tier(), "PRO");
        neon_pro.ensure_subscription_tier();
        assert_eq!(neon_pro.tier.as_deref(), Some("PRO"));
        let pro_caps = neon_pro.model_capabilities();
        assert!(pro_caps.has_flagship);
        assert_eq!(pro_caps.flagship_label.as_deref(), Some("Neon"));
        assert!(pro_caps.has_claude_55);
        assert!(pro_caps.has_gpt);

        // 1b. True PRO with Argon only: stays PRO
        let mut argon_pro = AntigravityAccount::new(
            "pro-argon".into(),
            "argon@example.com".into(),
            "at".into(),
            "rt".into(),
            1800000000,
        );
        argon_pro.tier = Some("PRO".into());
        argon_pro.quota = Some(AntigravityQuota {
            models: vec![mk_model("gemini-4-argon-high")],
            ..Default::default()
        });
        assert!(argon_pro.has_argon_or_neon());
        assert!(!argon_pro.is_ai_plus());
        assert_eq!(argon_pro.get_effective_tier(), "PRO");

        // 2. Fake PRO (AI Plus): paidTier is PRO, but lacks Argon & Neon
        //    Even if cached/other models like Claude 5.5 or Carbon exist, missing Argon/Neon -> PLUS
        let mut ai_plus = AntigravityAccount::new(
            "plus-1".into(),
            "plus@example.com".into(),
            "at".into(),
            "rt".into(),
            1800000000,
        );
        ai_plus.tier = Some("PRO".into());
        ai_plus.quota = Some(AntigravityQuota {
            models: vec![
                mk_model("gemini-3.8-flash-high"),
                mk_model("gemini-4-hydrogen-sonar"),
                mk_model("gemini-4-carbon-high"),
                mk_model("claude-opus-5-5-high"),
                mk_model("claude-sonnet-4-6"),
                mk_model("gpt-oss-120b-medium"),
            ],
            disabled_models: vec!["gemini-4-neon-disabled".into(), "gemini-4-argon-disabled".into()],
            ..Default::default()
        });
        assert!(!ai_plus.has_argon_or_neon());
        assert!(ai_plus.is_ai_plus());
        assert_eq!(ai_plus.get_effective_tier(), "PLUS");
        ai_plus.ensure_subscription_tier();
        assert_eq!(ai_plus.tier.as_deref(), Some("PLUS"));
        assert_eq!(
            ai_plus.quota.as_ref().and_then(|q| q.subscription_tier.as_deref()),
            Some("PLUS")
        );

        // 3. PRO account with empty models & empty disabled_models must NOT be downgraded before quota fetch
        let mut empty_pro = AntigravityAccount::new(
            "pro-empty".into(),
            "empty@example.com".into(),
            "at".into(),
            "rt".into(),
            1800000000,
        );
        empty_pro.tier = Some("PRO".into());
        empty_pro.quota = Some(AntigravityQuota::default());
        assert!(!empty_pro.is_ai_plus());
        assert_eq!(empty_pro.get_effective_tier(), "PRO");

        // 4. ULTRA and FREE must never become PLUS even if models lack Argon/Neon
        let mut hydrogen_only = AntigravityAccount::new(
            "hydrogen-only".into(),
            "h@example.com".into(),
            "at".into(),
            "rt".into(),
            1800000000,
        );
        hydrogen_only.tier = Some("FREE".into());
        hydrogen_only.quota = Some(AntigravityQuota {
            models: vec![mk_model("gemini-4-hydrogen-high")],
            ..Default::default()
        });
        let h_caps = hydrogen_only.model_capabilities();
        assert!(!h_caps.has_flagship);
        assert_eq!(h_caps.flagship_label, None);

        let mut ultra = AntigravityAccount::new(
            "ultra-1".into(),
            "ultra@example.com".into(),
            "at".into(),
            "rt".into(),
            1800000000,
        );
        ultra.tier = Some("ULTRA".into());
        ultra.quota = Some(AntigravityQuota {
            models: vec![mk_model("gemini-3.8-flash-high")],
            ..Default::default()
        });
        assert!(!ultra.is_ai_plus());
        assert_eq!(ultra.get_effective_tier(), "ULTRA");
    }

    #[test]
    fn test_cli_lock_guard_restores_only_on_drift_and_skips_disabled_or_missing() {
        let mut locked = AntigravityAccount::new(
            "id-locked".into(),
            "locked@example.com".into(),
            "at-locked".into(),
            "1//04locked_rt_token".into(),
            1800000000,
        );
        let mut other = AntigravityAccount::new(
            "id-other".into(),
            "other@example.com".into(),
            "at-other".into(),
            "1//04other_rt_token".into(),
            1800000000,
        );
        other.disabled = true;

        let store = AntigravityStore {
            accounts: vec![locked.clone(), other],
            ..Default::default()
        };

        // 1. Keyring already matches locked account -> no write
        let mut writes = 0usize;
        let matching = KeyringCredential {
            refresh_token: "1//04locked_rt_token".into(),
            id_token_email: Some("locked@example.com".into()),
        };
        let res = enforce_locked_cli_keyring_with_io(
            &store,
            "id-locked",
            || Some(matching),
            |_| {
                writes += 1;
                Ok(())
            },
        )
        .unwrap();
        assert!(!res);
        assert_eq!(writes, 0);

        // 2. Old agy session overwrote keyring -> restores locked account once
        let drifted = KeyringCredential {
            refresh_token: "1//04old_session_hijack_token".into(),
            id_token_email: Some("other@example.com".into()),
        };
        let mut written_id = None;
        let res = enforce_locked_cli_keyring_with_io(
            &store,
            "id-locked",
            || Some(drifted),
            |acc| {
                writes += 1;
                written_id = Some(acc.id.clone());
                Ok(())
            },
        )
        .unwrap();
        assert!(res);
        assert_eq!(writes, 1);
        assert_eq!(written_id.as_deref(), Some("id-locked"));

        // 3. Disabled or unknown account -> never writes
        locked.disabled = true;
        let disabled_store = AntigravityStore {
            accounts: vec![locked],
            ..Default::default()
        };
        assert!(!enforce_locked_cli_keyring_with_io(
            &disabled_store,
            "id-locked",
            || None,
            |_| panic!("disabled account must not write keyring"),
        )
        .unwrap());
        assert!(!enforce_locked_cli_keyring_with_io(
            &disabled_store,
            "missing-id",
            || None,
            |_| panic!("missing account must not write keyring"),
        )
        .unwrap());
    }

    #[test]
    fn cli_scan_discovers_orphan_pb_and_delete_cleans_all_artifacts() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let cli_dir = home.join(".gemini").join("antigravity-cli");
        let brain_root = cli_dir.join("brain");
        let conv_dir = cli_dir.join("conversations");
        let annot_dir = cli_dir.join("annotations");
        std::fs::create_dir_all(&conv_dir).unwrap();
        std::fs::create_dir_all(&annot_dir).unwrap();

        let full_id = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
        let full_brain = brain_root.join(full_id);
        std::fs::create_dir_all(&full_brain).unwrap();
        let full_db = conv_dir.join(format!("{full_id}.db"));
        let full_db_wal = conv_dir.join(format!("{full_id}.db-wal"));
        let full_db_shm = conv_dir.join(format!("{full_id}.db-shm"));
        let full_pb = conv_dir.join(format!("{full_id}.pb"));
        let full_annot = annot_dir.join(format!("{full_id}.pbtxt"));
        std::fs::write(&full_db, b"db").unwrap();
        std::fs::write(&full_db_wal, b"wal").unwrap();
        std::fs::write(&full_db_shm, b"shm").unwrap();
        std::fs::write(&full_pb, b"pb").unwrap();
        std::fs::write(&full_annot, b"pbtxt").unwrap();

        let orphan_id = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
        let orphan_pb = conv_dir.join(format!("{orphan_id}.pb"));
        std::fs::write(&orphan_pb, b"orphan-pb").unwrap();

        let scanned = scan_antigravity_sessions(home, usize::MAX);
        let full_meta = scanned
            .iter()
            .find(|s| s.session_id == full_id)
            .expect("full CLI session discovered");
        let orphan_meta = scanned
            .iter()
            .find(|s| s.session_id == orphan_id)
            .expect("orphan CLI .pb session discovered");
        assert_eq!(orphan_meta.source, "cli");
        assert!(orphan_meta.source_path.ends_with(".pb"));

        delete_antigravity_session(home, full_meta).unwrap();
        assert!(!full_brain.exists(), "CLI brain dir must be removed");
        assert!(!full_db.exists(), "CLI .db must be removed");
        assert!(!full_db_wal.exists(), "CLI .db-wal must be removed");
        assert!(!full_db_shm.exists(), "CLI .db-shm must be removed");
        assert!(!full_pb.exists(), "CLI .pb must be removed");
        assert!(!full_annot.exists(), "CLI .pbtxt must be removed");

        delete_antigravity_session(home, orphan_meta).unwrap();
        assert!(!orphan_pb.exists(), "orphan CLI .pb must be removed");
    }

    #[test]
    fn scan_antigravity_sessions_unbounded_includes_old_sessions_beyond_300() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let conv_dir = home
            .join(".gemini")
            .join("antigravity-cli")
            .join("conversations");
        std::fs::create_dir_all(&conv_dir).unwrap();

        let now_sec = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let old_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(now_sec - 45 * 86_400);

        for i in 0..305 {
            let p = conv_dir.join(format!("00000000-0000-0000-0000-{i:012}.pb"));
            std::fs::write(&p, b"recent").unwrap();
        }
        let old_ids = [
            "99999999-9999-9999-9999-000000000001",
            "99999999-9999-9999-9999-000000000002",
        ];
        for id in old_ids {
            let p = conv_dir.join(format!("{id}.pb"));
            std::fs::write(&p, b"old").unwrap();
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(old_time)
                .unwrap();
        }

        let capped = scan_antigravity_sessions(home, 300);
        assert_eq!(capped.len(), 300);
        for id in old_ids {
            assert!(
                !capped.iter().any(|s| s.session_id == id),
                "old session {id} must be outside top-300 cap"
            );
        }

        let all = scan_antigravity_sessions(home, usize::MAX);
        assert_eq!(all.len(), 307);
        for id in old_ids {
            assert!(
                all.iter().any(|s| s.session_id == id),
                "old session {id} must be included in unbounded scan"
            );
        }
    }
}

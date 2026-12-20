//! Feature pages: tool pages (providers/common/prompts), MCP, Skills,
//! Settings.

pub mod antigravity_page;
pub mod gateway_page;
pub mod local_env_page;
pub mod mcp_page;
pub mod session_detail;
pub mod settings_page;
pub mod skills_page;
pub mod tool_page;
pub mod usage_page;

use aitoolplus_core::tools::ToolId;
use gpui::{AnimationExt as _, ClickEvent, Context, IntoElement, MouseButton, Window, div, prelude::*, px};

use crate::components::{ButtonVariant, button_l, button_loading_l, toggle};
use crate::text_area::TextArea;
use crate::text_input::TextInput;
use crate::theme::Theme;
use crate::workspace::Workspace;

/// Which top-level page is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Tool(ToolId),
    Mcp,
    Skills,
    Usage,
    Antigravity,
    Gateway,
    Apps,
    Settings,
}

impl Page {
    pub fn key(self) -> &'static str {
        match self {
            Page::Tool(t) => t.key(),
            Page::Mcp => "mcp",
            Page::Skills => "skills",
            Page::Usage => "usage",
            Page::Antigravity => "antigravity",
            Page::Gateway => "gateway",
            Page::Apps => "apps",
            Page::Settings => "settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GatewayTab {
    #[default]
    Overview,
    Failover,
    Requests,
    Settings,
}

/// Tabs within a tool page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTab {
    Providers,
    Common,
    Prompts,
    Runtime,
    /// Pi extension management (packages + local .ts).
    Extensions,
    /// Claude Code/Codex/Grok plugin management.
    Plugins,
    /// Claude Code/Codex/Grok marketplace discovery.
    Marketplace,
    /// OpenCode companion profiles (OpenAgent / Slim).
    Addons,
    /// Agent session management.
    Sessions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PiDropdownField {
    Provider,
    Model,
    Thinking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenCodeDropdownField {
    Model,
    SmallModel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenClawDropdownField {
    Primary,
    Fallback,
}

/// Active drag-and-drop item reorder state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragReorderState {
    Provider {
        tool: ToolId,
        from_index: usize,
        hover_index: Option<usize>,
    },
    GatewayFailover {
        cli: aitoolplus_core::gateway::GatewayCliKey,
        from_pos: usize,
        hover_pos: Option<usize>,
    },
    AntigravityAccount {
        from_index: usize,
        hover_index: Option<usize>,
    },
}

/// Renders a modern drop insertion indicator line between list items.
pub fn render_drop_indicator_line(t: &Theme) -> impl IntoElement {
    div()
        .w_full()
        .py(px(2.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .size(px(6.0))
                .rounded_full()
                .bg(t.accent)
                .shadow_sm(),
        )
        .child(
            div()
                .h(px(3.0))
                .flex_1()
                .bg(t.accent)
                .rounded(px(1.5))
                .shadow_sm(),
        )
}

#[derive(Clone)]
pub struct SkillMultiSelectItem {
    pub key: String,
    pub name: String,
    pub subtitle: String,
    pub description: Option<String>,
    pub badge: Option<String>,
}

#[derive(Clone)]
pub enum SkillMultiSelectMode {
    InstallFromGit {
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
    },
    BatchDelete,
}

#[derive(Clone)]
pub struct SkillMultiSelectModalState {
    pub title: String,
    pub subtitle: String,
    pub mode: SkillMultiSelectMode,
    pub items: Vec<SkillMultiSelectItem>,
    pub selected_keys: std::collections::HashSet<String>,
    pub search_input: gpui::Entity<TextInput>,
    pub busy: bool,
}

/// All transient UI state owned by the workspace.
pub struct WorkspaceState {
    pub drag_reorder: Option<DragReorderState>,
    pub tool_tab: ToolTab,
    /// JSON text buffers for the common-config editor, per tool.
    pub common_editors: std::collections::BTreeMap<String, gpui::Entity<TextArea>>,
    pub common_dirty: bool,
    /// Provider edit dialog state.
    pub provider_dialog: Option<ProviderDialogState>,
    /// Prompt edit dialog state.
    pub prompt_dialog: Option<PromptDialogState>,
    /// Which session is expanded (tool key + session id).
    pub open_session: Option<(ToolId, String)>,
    /// MCP editor dialog.
    pub mcp_dialog: Option<McpDialogState>,
    /// Delete confirmations (title, message, action id).
    pub confirm: Option<ConfirmState>,
    /// Codex session history unification confirm dialog.
    pub codex_unify_dialog: Option<CodexUnifyDialogState>,
    /// Settings page: import/export feedback.
    pub settings_tab: SettingsTab,
    pub skills_tool_filter: Option<ToolId>,
    /// Sticky status message.
    pub toast: Option<Toast>,
    /// Whether MCP discovery has already run this session.
    pub mcp_discovered: bool,
    /// Whether the skills central repo has been scanned this session.
    pub skills_discovered: bool,
    /// Session rename dialog: (meta, title input).
    pub rename_dialog: Option<(
        aitoolplus_core::session::SessionMeta,
        gpui::Entity<TextInput>,
    )>,
    /// Batch cleanup dialog for inactive sessions.
    pub session_cleanup_dialog: Option<SessionCleanupDialogState>,
    /// Backup file rename dialog: (file_path, new_name_input).
    pub backup_rename_dialog: Option<(
        std::path::PathBuf,
        gpui::Entity<TextInput>,
    )>,
    /// Pi Model Settings transient selections (None = use on-disk value).
    pub pi_ms_provider: Option<String>,
    pub pi_ms_model: Option<String>,
    pub pi_ms_thinking: Option<String>,
    pub pi_ms_transport: Option<String>,
    pub pi_ms_cache_warming: Option<String>,
    /// OpenCode top-level default model settings (`model` / `small_model`).
    pub opencode_ms_initialized: bool,
    pub opencode_ms_model: Option<String>,
    pub opencode_ms_small_model: Option<String>,
    pub opencode_dropdown_open: Option<OpenCodeDropdownField>,
    pub opencode_dropdown_search: gpui::Entity<TextInput>,
    pub opencode_dropdown_active_index: Option<usize>,
    pub opencode_dropdown_pressed_while_open: bool,
    /// OpenClaw default model settings (`agents.defaults.model`).
    pub openclaw_ms_initialized: bool,
    pub openclaw_ms_primary: Option<String>,
    pub openclaw_ms_fallbacks: Vec<String>,
    pub openclaw_dropdown_open: Option<OpenClawDropdownField>,
    pub openclaw_dropdown_search: gpui::Entity<TextInput>,
    pub openclaw_dropdown_active_index: Option<usize>,
    pub openclaw_dropdown_pressed_while_open: bool,
    pub webdav_inputs: Option<WebDavInputs>,
    pub s3_inputs: Option<S3Inputs>,
    pub restore_conflict_strategy: aitoolplus_core::backup::ConflictStrategy,
    pub restore_allow_custom_absolute: bool,
    pub downloaded_update_asset_path: Option<std::path::PathBuf>,
    pub update_install_confirm_dialog: Option<std::path::PathBuf>,
    pub provider_test_results:
        std::collections::BTreeMap<String, aitoolplus_core::api_hub::ConnectivityResult>,
    pub update_info: Option<aitoolplus_core::updater::UpdateInfo>,
    pub update_checking: bool,
    pub update_downloading: bool,
    pub update_download_progress: f32,
    pub update_download_speed: u64,
    pub update_downloaded_bytes: u64,
    pub update_total_bytes: u64,
    pub update_error: Option<String>,
    pub custom_mirror_input: gpui::Entity<TextInput>,
    pub custom_api_input: gpui::Entity<TextInput>,
    pub remote_backups: Vec<aitoolplus_core::webdav::RemoteBackup>,
    pub backup_custom_inputs: Option<BackupCustomInputs>,
    pub tool_root_inputs: std::collections::BTreeMap<String, gpui::Entity<TextInput>>,
    pub addon_editors: std::collections::BTreeMap<String, gpui::Entity<TextArea>>,
    pub skill_git_url: gpui::Entity<TextInput>,
    pub proxy_url_input: gpui::Entity<TextInput>,
    pub proxy_protocol_dropdown_open: bool,
    pub proxy_host_input: gpui::Entity<TextInput>,
    pub proxy_port_input: gpui::Entity<TextInput>,
    pub is_testing_proxy: bool,
    pub proxy_test_result: Option<Result<u128, String>>,
    pub cli_path_inputs: std::collections::BTreeMap<String, gpui::Entity<TextInput>>,
    pub pi_extensions:
        Option<Result<aitoolplus_core::pi_extensions::PiExtensionListResult, String>>,
    pub pi_extensions_loading: bool,
    pub pi_extension_input: gpui::Entity<TextInput>,
    pub grok_plugins: Option<
        Result<
            (
                Vec<aitoolplus_core::grok_plugins::GrokPlugin>,
                Vec<aitoolplus_core::grok_plugins::GrokPlugin>,
            ),
            String,
        >,
    >,
    pub grok_plugins_loading: bool,
    pub claude_marketplaces_input: gpui::Entity<TextInput>,
    pub claude_installed_search: gpui::Entity<TextInput>,
    pub claude_market_search: gpui::Entity<TextInput>,
    pub claude_market_page: usize,
    pub claude_market_page_size: usize,
    pub claude_market_scroll_handle: gpui::UniformListScrollHandle,
    pub claude_marketplaces_expanded: bool,
    pub claude_plugins_tab: ClaudePluginsTab,
    pub claude_plugins:
        Option<Result<aitoolplus_core::claude_plugins::ClaudePluginsData, String>>,
    pub claude_plugins_loading: bool,
    pub pi_other_editor: Option<gpui::Entity<TextArea>>,
    pub runtime_files_cache: Option<(ToolId, Vec<(String, std::path::PathBuf, bool, String)>)>,
    pub runtime_edit_dialog: Option<(std::path::PathBuf, gpui::Entity<TextArea>)>,
    pub prompt_search: gpui::Entity<TextInput>,
    pub mcp_search: gpui::Entity<TextInput>,
    pub selected_mcp_id: Option<String>,
    pub mcp_import_json_modal: Option<gpui::Entity<TextArea>>,
    pub mcp_import_existing_modal: bool,
    pub mcp_editing_metadata: Option<(String, gpui::Entity<TextInput>, gpui::Entity<TextInput>)>,
    pub mcp_adding_tag: Option<(String, gpui::Entity<TextInput>)>,
    pub skill_search: gpui::Entity<TextInput>,
    pub skills_page_tab: SkillsPageTab,
    pub skill_store_search: gpui::Entity<TextInput>,
    pub skill_store_source: SkillStoreSource,
    pub skill_store_repo_filter: String,
    pub skill_store_repo_dropdown_open: bool,
    pub skill_store_status_filter: String,
    pub skill_store_status_dropdown_open: bool,
    pub update_mirror_dropdown_open: bool,
    pub skill_store_repos_search: gpui::Entity<TextInput>,
    pub skill_store_repo_manager_open: bool,
    pub skill_store_new_repo_url: gpui::Entity<TextInput>,
    pub skill_store_new_repo_branch: gpui::Entity<TextInput>,
    pub skill_store_results: Vec<aitoolplus_core::skills::StoreSkillItem>,
    pub skill_store_scroll_handle: gpui::UniformListScrollHandle,
    pub skill_store_loading: bool,
    pub skill_store_error: Option<String>,
    pub skill_store_query: String,
    pub skill_store_installing: Option<String>,
    pub skill_detail_dialog: Option<SkillDetailState>,
    pub selected_skill_id: Option<String>,
    pub skill_detail_active_doc: Option<String>,
    pub skill_editing_metadata: Option<(String, gpui::Entity<TextInput>, gpui::Entity<TextInput>)>,
    pub skill_adding_tag: Option<(String, gpui::Entity<TextInput>)>,
    pub skill_git_modal: Option<gpui::Entity<TextInput>>,
    pub skill_multi_select_modal: Option<SkillMultiSelectModalState>,
    pub expanded_prompts: std::collections::HashSet<String>,
    pub pi_ms_initialized: bool,
    pub pi_ms_provider_input: gpui::Entity<TextInput>,
    pub pi_ms_model_input: gpui::Entity<TextInput>,
    pub pi_ms_thinking_input: gpui::Entity<TextInput>,
    pub pi_dropdown_open: Option<PiDropdownField>,
    pub pi_dropdown_typing: bool,
    pub pi_dropdown_search: gpui::Entity<TextInput>,
    pub pi_dropdown_active_index: Option<usize>,
    pub pi_dropdown_pressed_while_open: bool,
    pub pi_dropdown_just_closed: Option<(PiDropdownField, std::time::Instant)>,
    pub codex_plugins: Option<
        Result<
            aitoolplus_core::codex_plugins::CodexPluginData,
            String,
        >,
    >,
    pub codex_plugins_loading: bool,
    pub codex_installed_search: gpui::Entity<TextInput>,
    pub codex_market_search: gpui::Entity<TextInput>,
    pub grok_installed_search: gpui::Entity<TextInput>,
    pub grok_market_search: gpui::Entity<TextInput>,
    pub agent_session_search: gpui::Entity<TextInput>,
    pub agent_sessions: Option<(ToolId, Vec<aitoolplus_core::session::SessionMeta>)>,
    pub agent_sessions_loading: bool,
    /// Bumped when a new session scan starts, so a slower older scan stops appending.
    pub agent_session_scan: u64,
    pub agent_session_scroll: gpui::UniformListScrollHandle,
    pub agent_session_content_hits:
        std::collections::HashMap<String, aitoolplus_core::session_search::ContentHit>,
    pub agent_session_content_query: String,
    pub agent_session_search_seq: u64,
    pub agent_session_indexing: Option<(ToolId, usize, usize)>,
    pub antigravity_store: Option<aitoolplus_core::antigravity::AntigravityStore>,
    pub antigravity_loading: bool,
    pub antigravity_dialog: Option<antigravity_page::AntigravityDialogState>,
    pub antigravity_details_account: Option<aitoolplus_core::antigravity::AntigravityAccount>,
    pub antigravity_device_account: Option<(aitoolplus_core::antigravity::AntigravityAccount, aitoolplus_core::antigravity::DeviceProfile)>,
    pub antigravity_editing_label: Option<(String, gpui::Entity<TextInput>)>,
    pub antigravity_refreshing_all: bool,
    pub antigravity_manager_importing: bool,
    pub local_env_tools: Vec<aitoolplus_core::local_env::ToolStatus>,
    pub local_env_loading: bool,
    pub local_env_loaded: bool,
    /// Tool id currently installing/updating, or "*" for update-all.
    pub local_env_busy: Option<String>,
    pub local_env_last_checked: Option<chrono::DateTime<chrono::Local>>,
    pub antigravity_refreshing_ids: std::collections::HashSet<String>,
    pub antigravity_search: gpui::Entity<TextInput>,
    pub antigravity_quota_window: AntigravityQuotaWindow,
    pub antigravity_tier_filter: AntigravityTierFilter,
    pub antigravity_tab: AntigravityPageTab,
    pub antigravity_session_filter: AntigravitySessionFilter,
    pub antigravity_session_search: gpui::Entity<TextInput>,
    pub antigravity_sessions: Option<Vec<aitoolplus_core::antigravity::AntigravitySessionMeta>>,
    pub antigravity_sessions_loading: bool,
    pub antigravity_open_session: Option<aitoolplus_core::antigravity::AntigravitySessionMeta>,
    pub antigravity_session_scroll_handle: gpui::UniformListScrollHandle,
    pub antigravity_session_content_hits:
        std::collections::HashMap<String, aitoolplus_core::session_search::ContentHit>,
    pub antigravity_session_content_query: String,
    pub antigravity_session_search_seq: u64,
    pub antigravity_session_indexing: Option<(usize, usize)>,
    pub session_messages_cache: Option<(Option<ToolId>, String, std::sync::Arc<Vec<aitoolplus_core::session::SessionMessage>>)>,
    pub session_messages_loading: Option<(Option<ToolId>, String)>,
    pub session_actions_menu_open: bool,
    pub session_expanded_blocks: std::collections::HashSet<String>,
    pub session_expanded_thinkings: std::collections::HashSet<String>,
    pub session_expanded_outputs: std::collections::HashSet<String>,
    pub session_message_limit: usize,
    pub session_list_state: Option<(Option<ToolId>, String, (bool, bool, bool, bool, bool, bool), gpui::ListState)>,
    pub skills_more_actions_open: bool,
    pub cc_switch_custom_db_path: Option<std::path::PathBuf>,
    pub cc_switch_importing: bool,
    pub usage_db: Option<aitoolplus_core::usage::UsageDb>,
    pub usage_range: UsageRangePreset,
    pub usage_app_filter: Option<String>,
    pub usage_provider_filter: Option<String>,
    pub usage_model_filter: Option<String>,
    pub usage_subtab: UsageSubTab,
    pub usage_chart_metric: UsageChartMetric,
    pub usage_chart_type: UsageChartType,
    pub usage_hovered_bucket: Option<usize>,
    pub usage_provider_menu_open: bool,
    pub usage_model_menu_open: bool,
    pub usage_date_menu_open: bool,
    pub usage_status_menu_open: bool,
    pub usage_refresh_menu_open: bool,
    pub usage_page: u32,
    pub usage_status_filter: Option<u16>,
    pub usage_refresh_interval: u32,
    pub usage_syncing: bool,
    /// Backup, restore, or cloud sync is running. Buttons show a spinner and ignore clicks.
    pub backup_busy: bool,
    /// Skill sync, update, or zip install is running.
    pub skills_busy: bool,
    /// CC-Switch provider or usage import is running.
    pub cc_switch_busy: bool,
    /// A usage-dashboard query is running off the UI thread.
    pub usage_refreshing: bool,
    /// First dashboard read failed. Render must not immediately start another one.
    pub usage_load_failed: bool,
    /// A newer filter/page click arrived while a query was already running.
    pub usage_refresh_pending: bool,
    /// Bumped on every refresh so a slow query cannot overwrite a newer one.
    pub usage_refresh_gen: u64,
    /// True when new session usage arrived while Usage page was hidden/inactive.
    pub usage_data_dirty: bool,
    pub usage_last_sync_at: Option<std::time::Instant>,
    pub usage_last_refresh_at: Option<std::time::Instant>,
    pub usage_auto_sync: bool,
    pub usage_has_auto_scanned: bool,
    pub antigravity_last_sync_at: Option<std::time::Instant>,
    pub usage_summary: Option<aitoolplus_core::usage::UsageSummary>,
    pub usage_trends: Vec<aitoolplus_core::usage::DailyStats>,
    pub usage_provider_stats: Vec<aitoolplus_core::usage::ProviderStats>,
    /// Every source in the current app and date range. The filter must not shrink this list.
    pub usage_provider_options: Vec<aitoolplus_core::usage::ProviderStats>,
    pub usage_model_stats: Vec<aitoolplus_core::usage::ModelStats>,
    /// Every model for the current source. Selecting one model must not hide the others.
    pub usage_model_options: Vec<aitoolplus_core::usage::ModelStats>,
    pub usage_logs: aitoolplus_core::usage::PaginatedLogs,
    pub usage_pricing: Vec<aitoolplus_core::usage::ModelPricingInfo>,
    pub usage_pricing_search: Option<gpui::Entity<TextInput>>,
    pub usage_editing_pricing: Option<UsagePricingDialogState>,
    pub usage_models_dev_syncing: bool,
    pub usage_unpriced_models: Vec<String>,
    pub usage_app_pricing_configs: Vec<aitoolplus_core::usage::AppPricingConfig>,
    pub usage_app_pricing_inputs: std::collections::BTreeMap<String, gpui::Entity<TextInput>>,
    pub usage_app_pricing_sources: std::collections::BTreeMap<String, String>,
    pub gateway_tab: GatewayTab,
    pub gateway_status: Option<aitoolplus_core::gateway::GatewayStatus>,
    pub gateway_takeovers: Vec<aitoolplus_core::gateway::GatewayCliTakeoverStatus>,
    pub gateway_requests: Vec<aitoolplus_core::gateway::GatewayRequestLogSummary>,
    pub gateway_selected_request: Option<aitoolplus_core::gateway::GatewayRequestLogDetail>,
    pub gateway_settings: aitoolplus_core::gateway::GatewaySettings,
    pub gateway_busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageChartType {
    #[default]
    Area,
    Bar,
}

impl UsageChartType {
    pub fn label(self, i18n: &crate::i18n::I18n) -> gpui::SharedString {
        match self {
            Self::Area => i18n.t("pages.area"),
            Self::Bar => i18n.t("pages.bar"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageChartMetric {
    #[default]
    Tokens,
    Requests,
    Cost,
}

impl UsageChartMetric {
    pub fn label(self, i18n: &crate::i18n::I18n) -> gpui::SharedString {
        match self {
            Self::Tokens => i18n.t("pages.tokens"),
            Self::Requests => i18n.t("pages.requests"),
            Self::Cost => i18n.t("pages.cost"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityPageTab {
    #[default]
    Accounts,
    Sessions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravitySessionFilter {
    #[default]
    All,
    Cli,
    App,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityQuotaWindow {
    #[default]
    FiveHours,
    Weekly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityTierFilter {
    #[default]
    All,
    Pro,
    Plus,
    Ultra,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClaudePluginsTab {
    #[default]
    Installed,
    Marketplaces,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkillsPageTab {
    #[default]
    Installed,
    Store,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkillStoreSource {
    Repos,
    #[default]
    SkillsSh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    DataImport,
    Usage,
    Backup,
    Advanced,
    LocalEnv,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageRangePreset {
    #[default]
    Today,
    Days7,
    Days30,
    Months6,
}

impl UsageRangePreset {
    pub fn label(self, i18n: &crate::i18n::I18n) -> gpui::SharedString {
        match self {
            Self::Today => i18n.t("pages.today"),
            Self::Days7 => i18n.t("pages.k_7_days"),
            Self::Days30 => i18n.t("pages.k_30_days"),
            Self::Months6 => i18n.t("pages.k_6_months"),
        }
    }

    pub fn timestamps(self) -> (Option<i64>, Option<i64>) {
        let now = chrono::Local::now();
        let end_ts = now.timestamp();
        match self {
            Self::Today => {
                let start = now.date_naive().and_hms_opt(0, 0, 0)
                    .and_then(|naive| chrono::TimeZone::from_local_datetime(&chrono::Local, &naive).single())
                    .map(|dt| dt.timestamp())
                    .unwrap_or(end_ts - 86400);
                (Some(start), Some(end_ts))
            }
            Self::Days7 => (Some(end_ts - 7 * 86400), Some(end_ts)),
            Self::Days30 => (Some(end_ts - 30 * 86400), Some(end_ts)),
            Self::Months6 => {
                let start_date = now.date_naive() - chrono::Duration::days(26 * 7 - 1);
                let start = start_date
                    .and_hms_opt(0, 0, 0)
                    .and_then(|naive| chrono::TimeZone::from_local_datetime(&chrono::Local, &naive).single())
                    .map(|dt| dt.timestamp())
                    .unwrap_or(end_ts - 182 * 86400);
                (Some(start), Some(end_ts))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageSubTab {
    #[default]
    Logs,
    Providers,
    Models,
    Pricing,
}

impl UsageSubTab {
    pub fn label(self, i18n: &crate::i18n::I18n) -> gpui::SharedString {
        match self {
            Self::Logs => i18n.t("pages.request_logs"),
            Self::Providers => i18n.t("pages.provider_stats"),
            Self::Models => i18n.t("pages.model_stats"),
            Self::Pricing => i18n.t("pages.model_pricing"),
        }
    }
}

static TOAST_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub error: bool,
    pub created_at: std::time::Instant,
}

pub struct BackupCustomInputs {
    pub source: gpui::Entity<TextInput>,
    pub restore: gpui::Entity<TextInput>,
}

pub struct WebDavInputs {
    pub url: gpui::Entity<TextInput>,
    pub username: gpui::Entity<TextInput>,
    pub password: gpui::Entity<TextInput>,
    pub remote_directory: gpui::Entity<TextInput>,
}

pub struct S3Inputs {
    pub endpoint: gpui::Entity<TextInput>,
    pub region: gpui::Entity<TextInput>,
    pub bucket: gpui::Entity<TextInput>,
    pub access_key_id: gpui::Entity<TextInput>,
    pub secret_access_key: gpui::Entity<TextInput>,
    pub prefix: gpui::Entity<TextInput>,
}

#[derive(Clone)]
pub struct PiModelDraft {
    pub key: String,
    pub id: gpui::Entity<TextInput>,
    pub name: gpui::Entity<TextInput>,
    pub reasoning: bool,
    pub image_input: bool,
    pub force_adaptive_thinking: bool,
    pub raw_compat: Option<serde_json::Map<String, serde_json::Value>>,
    pub raw_thinking_level_map: Option<serde_json::Map<String, serde_json::Value>>,
    pub thinking_level_inputs: Vec<(String, gpui::Entity<TextInput>)>,
    pub is_thinking_map_expanded: bool,
    pub context_window: gpui::Entity<TextInput>,
    pub max_tokens: gpui::Entity<TextInput>,
    pub is_expanded: bool,
}

#[derive(Clone)]
pub struct CodexCatalogModelDraft {
    pub key: String,
    pub display_name: gpui::Entity<TextInput>,
    pub model: gpui::Entity<TextInput>,
    pub context_window: gpui::Entity<TextInput>,
    pub reasoning_levels: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProviderDialogTab {
    #[default]
    Connection,
    Advanced,
}

#[derive(Clone)]
pub struct CustomHeaderDraft {
    pub key: gpui::Entity<TextInput>,
    pub value: gpui::Entity<TextInput>,
}

#[derive(Clone)]
pub struct ModelRewriteDraft {
    pub from: gpui::Entity<TextInput>,
    pub to: gpui::Entity<TextInput>,
}

#[derive(Clone)]
pub struct ProviderDialogState {
    /// None = create mode.
    pub editing_id: Option<String>,
    pub tool: ToolId,
    pub active_tab: ProviderDialogTab,
    pub name: gpui::Entity<TextInput>,
    pub category: String,

    // Core Connection
    pub base_url: gpui::Entity<TextInput>,
    pub api_key: gpui::Entity<TextInput>,
    pub show_api_key: bool,
    pub api_format: String,

    // Model configuration
    pub model: gpui::Entity<TextInput>,
    pub sonnet_model: gpui::Entity<TextInput>,
    pub sonnet_name: gpui::Entity<TextInput>,
    pub opus_model: gpui::Entity<TextInput>,
    pub opus_name: gpui::Entity<TextInput>,
    pub haiku_model: gpui::Entity<TextInput>,
    pub haiku_name: gpui::Entity<TextInput>,
    pub fable_model: gpui::Entity<TextInput>,
    pub fable_name: gpui::Entity<TextInput>,
    pub subagent_model: gpui::Entity<TextInput>,
    pub sonnet_1m: bool,
    pub opus_1m: bool,
    pub haiku_1m: bool,
    pub fable_1m: bool,
    pub subagent_1m: bool,

    // Pi specific
    pub pi_provider_key: gpui::Entity<TextInput>,
    pub pi_api_format: String,
    pub pi_auth_header: bool,
    pub pi_models: Vec<PiModelDraft>,

    // OpenCode specific
    pub opencode_timeout: gpui::Entity<TextInput>,

    // Codex specific
    pub codex_wire_api: String,
    pub codex_reasoning_effort: String,
    pub codex_catalog_models: Vec<CodexCatalogModelDraft>,

    // Meta & Advanced
    pub notes: gpui::Entity<TextInput>,
    pub website: gpui::Entity<TextInput>,
    pub preset_index: Option<usize>,
    pub advanced_expanded: bool,
    pub custom_user_agent: gpui::Entity<TextInput>,
    pub custom_headers_list: Vec<CustomHeaderDraft>,
    pub billing_enabled: bool,
    pub cost_multiplier: gpui::Entity<TextInput>,
    pub pricing_model_source: String,
    pub model_rewrites: Vec<ModelRewriteDraft>,
    pub custom_headers: gpui::Entity<TextInput>,
    pub settings: gpui::Entity<TextArea>,

    // Upstream Model Discovery
    pub fetched_models: Vec<aitoolplus_core::api_hub::FetchedModel>,
    pub is_fetching_models: bool,
    pub fetch_error: Option<String>,
    pub active_model_dropdown: Option<String>,
    pub model_dropdown_active_index: Option<usize>,
    pub model_dropdown_pressed_while_open: bool,
    pub model_search: gpui::Entity<TextInput>,
    pub model_bounds: std::collections::BTreeMap<String, gpui::Bounds<gpui::Pixels>>,
}

#[derive(Clone)]
pub struct PromptDialogState {
    pub editing_id: Option<String>,
    pub tool: ToolId,
    pub name: gpui::Entity<TextInput>,
    pub content: gpui::Entity<TextArea>,
}

#[derive(Clone)]
pub struct McpDialogState {
    pub editing_id: Option<String>,
    pub name: gpui::Entity<TextInput>,
    pub server_type: aitoolplus_core::mcp::McpServerType,
    pub command: gpui::Entity<TextInput>,
    pub args: gpui::Entity<TextInput>,
    pub environment: gpui::Entity<TextInput>,
    pub url: gpui::Entity<TextInput>,
    pub headers: gpui::Entity<TextInput>,
    pub timeout_seconds: gpui::Entity<TextInput>,
    pub group: gpui::Entity<TextInput>,
    pub enabled_tools: Vec<ToolId>,
}

#[derive(Clone)]
pub struct ConfirmState {
    pub title: String,
    pub message: String,
    pub action: ConfirmAction,
}

#[derive(Clone)]
pub struct SkillDetailState {
    pub skill_id: String,
    pub name: String,
    pub path: std::path::PathBuf,
    pub skill_md: String,
    pub tools: Vec<ToolId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexUnifyDialogState {
    Enable {
        migrate_existing: bool,
        busy: bool,
    },
    Disable {
        has_backup: bool,
        restore_backup: bool,
        busy: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SessionCleanupPeriod {
    Days14,
    Days30,
    Days90,
    Days180,
}

impl SessionCleanupPeriod {
    pub fn days(self) -> u32 {
        match self {
            Self::Days14 => 14,
            Self::Days30 => 30,
            Self::Days90 => 90,
            Self::Days180 => 180,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SessionCleanupTarget {
    Tool(ToolId),
    Antigravity,
}

#[derive(Clone, Debug)]
pub struct SessionCleanupDialogState {
    pub target: SessionCleanupTarget,
    pub period: SessionCleanupPeriod,
    pub deleting: bool,
}

#[derive(Clone)]
pub struct UsagePricingDialogState {
    pub is_new: bool,
    pub model_id: gpui::Entity<TextInput>,
    pub display_name: gpui::Entity<TextInput>,
    pub input_cost: gpui::Entity<TextInput>,
    pub output_cost: gpui::Entity<TextInput>,
    pub cache_read_cost: gpui::Entity<TextInput>,
    pub cache_write_cost: gpui::Entity<TextInput>,
}

#[derive(Clone)]
pub enum ConfirmAction {
    DeleteProvider { tool: ToolId, id: String },
    DeletePrompt { tool: ToolId, id: String },
    DeleteSession { tool: ToolId, id: String },
    DeleteMcp { id: String },
    DeleteSkill { id: String },
    BatchDeleteSkills { ids: Vec<String> },
    OverwriteGitSkills {
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
        selected_subpaths: Vec<String>,
    },
    OverwriteStoreSkill {
        item: aitoolplus_core::skills::StoreSkillItem,
    },
    OverwriteImportSkillDir {
        path: std::path::PathBuf,
    },
    OverwriteInstallSkillZip {
        zip_path: std::path::PathBuf,
    },
    DeleteAntigravityAccount { id: String },
    DeleteAntigravitySession { session: aitoolplus_core::antigravity::AntigravitySessionMeta },
    DeleteModelPricing { model_id: String, display_name: String },
    RestoreSkillsToPlain,
}

impl WorkspaceState {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let skill_git_url = cx.new(|cx| TextInput::new("https://github.com/owner/skill.git", cx));
        let proxy_url_input = cx.new(|cx| TextInput::new("http://127.0.0.1:7890", cx));
        let custom_mirror_input = cx.new(|cx| TextInput::new("https://ghproxy.net/", cx));
        let custom_api_input = cx.new(|cx| TextInput::new(aitoolplus_core::updater::DEFAULT_RELEASES_API, cx));
        let pi_extension_input =
            cx.new(|cx| TextInput::new("来源，如 npm:pi-mcp-adapter", cx));
        let claude_marketplaces_input =
            cx.new(|cx| TextInput::new("来源，如 anthropics/claude-code", cx));
        let claude_installed_search = cx.new(|cx| TextInput::new("搜索已安装插件…", cx));
        let claude_market_search = cx.new(|cx| TextInput::new("搜索市场插件…", cx));
        let prompt_search = cx.new(|cx| TextInput::new("搜索全局提示词…", cx));
        let mcp_search = cx.new(|cx| TextInput::new("搜索 MCP 服务器…", cx));
        let skill_search = cx.new(|cx| TextInput::new("搜索已安装 Skill…", cx));
        let skill_store_search = cx.new(|cx| TextInput::new("搜索 skills.sh 技能库（支持关键词、owner/repo 或 GitHub 链接）", cx));
        cx.subscribe(&skill_store_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Enter => {
                    let query = this.ui.skill_store_search.read(cx).text().trim().to_string();
                    crate::pages::skills_page::trigger_store_search(this, query, cx);
                }
                crate::text_input::TextInputEvent::Change(text) => {
                    if text.trim().is_empty() && !this.ui.skill_store_query.is_empty() {
                        this.ui.skill_store_query.clear();
                        this.ui.skill_store_loading = false;
                        this.ui.skill_store_error = None;
                        this.ui.skill_store_results = aitoolplus_core::skills::curated_skills();
                        this.ui.skill_store_scroll_handle.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    }
                }
                _ => {}
            }
        }).detach();
        let skill_store_repos_search = cx.new(|cx| TextInput::new("搜索仓库中的技能（例如：notion, git, rust, comic...）", cx));
        let skill_store_new_repo_url = cx.new(|cx| TextInput::new("https://github.com/owner/repo", cx));
        let skill_store_new_repo_branch = cx.new(|cx| TextInput::new("main", cx));
        let pi_dropdown_search = cx.new(|cx| {
            let mut inp = TextInput::new("输入搜索…", cx);
            inp.set_borderless(true);
            inp
        });
        cx.subscribe(&pi_dropdown_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(_) => {
                    this.ui.pi_dropdown_active_index = Some(0);
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Up => {
                    this.step_pi_dropdown(-1, cx);
                }
                crate::text_input::TextInputEvent::Down => {
                    this.step_pi_dropdown(1, cx);
                }
                crate::text_input::TextInputEvent::Enter => {
                    this.confirm_pi_dropdown(cx);
                }
                crate::text_input::TextInputEvent::Escape => {
                    this.ui.pi_dropdown_open = None;
                    this.ui.pi_dropdown_active_index = None;
                    cx.notify();
                }
            }
        }).detach();
        let opencode_dropdown_search = cx.new(|cx| {
            let mut inp = TextInput::new("搜索或输入 <provider>/<model>…", cx);
            inp.set_borderless(true);
            inp
        });
        cx.subscribe(&opencode_dropdown_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(_) => {
                    this.ui.opencode_dropdown_active_index = Some(0);
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Up => {
                    this.step_opencode_dropdown(-1, cx);
                }
                crate::text_input::TextInputEvent::Down => {
                    this.step_opencode_dropdown(1, cx);
                }
                crate::text_input::TextInputEvent::Enter => {
                    this.confirm_opencode_dropdown(cx);
                }
                crate::text_input::TextInputEvent::Escape => {
                    this.ui.opencode_dropdown_open = None;
                    this.ui.opencode_dropdown_active_index = None;
                    cx.notify();
                }
            }
        }).detach();
        let openclaw_dropdown_search = cx.new(|cx| {
            let mut inp = TextInput::new("搜索或输入 <provider>/<model>…", cx);
            inp.set_borderless(true);
            inp
        });
        cx.subscribe(&openclaw_dropdown_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(_) => {
                    this.ui.openclaw_dropdown_active_index = Some(0);
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Up => {
                    this.step_openclaw_dropdown(-1, cx);
                }
                crate::text_input::TextInputEvent::Down => {
                    this.step_openclaw_dropdown(1, cx);
                }
                crate::text_input::TextInputEvent::Enter => {
                    this.confirm_openclaw_dropdown(cx);
                }
                crate::text_input::TextInputEvent::Escape => {
                    this.ui.openclaw_dropdown_open = None;
                    this.ui.openclaw_dropdown_active_index = None;
                    cx.notify();
                }
            }
        }).detach();
        let pi_ms_provider_input = cx.new(|cx| {
            let mut inp = TextInput::new("请选择或输入默认供应商…", cx);
            inp.set_borderless(true);
            inp
        });
        let pi_ms_model_input = cx.new(|cx| {
            let mut inp = TextInput::new("请选择或输入默认模型…", cx);
            inp.set_borderless(true);
            inp
        });
        let pi_ms_thinking_input = cx.new(|cx| {
            let mut inp = TextInput::new("请选择思考等级…", cx);
            inp.set_borderless(true);
            inp
        });

        cx.subscribe(&pi_ms_provider_input, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(text) => {
                    this.ui.pi_dropdown_open = Some(PiDropdownField::Provider);
                    this.ui.pi_dropdown_typing = true;
                    this.ui.pi_ms_provider = if text.trim().is_empty() { None } else { Some(text.trim().to_string()) };
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Escape | crate::text_input::TextInputEvent::Enter => {
                    this.ui.pi_dropdown_open = None;
                    this.ui.pi_dropdown_typing = false;
                    cx.notify();
                }
                _ => {}
            }
        }).detach();

        cx.subscribe(&pi_ms_model_input, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(text) => {
                    this.ui.pi_dropdown_open = Some(PiDropdownField::Model);
                    this.ui.pi_dropdown_typing = true;
                    this.ui.pi_ms_model = if text.trim().is_empty() { None } else { Some(text.trim().to_string()) };
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Escape | crate::text_input::TextInputEvent::Enter => {
                    this.ui.pi_dropdown_open = None;
                    this.ui.pi_dropdown_typing = false;
                    cx.notify();
                }
                _ => {}
            }
        }).detach();

        cx.subscribe(&pi_ms_thinking_input, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(text) => {
                    this.ui.pi_dropdown_open = Some(PiDropdownField::Thinking);
                    this.ui.pi_dropdown_typing = true;
                    this.ui.pi_ms_thinking = if text.trim().is_empty() { None } else { Some(text.trim().to_string()) };
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Escape | crate::text_input::TextInputEvent::Enter => {
                    this.ui.pi_dropdown_open = None;
                    this.ui.pi_dropdown_typing = false;
                    cx.notify();
                }
                _ => {}
            }
        }).detach();

        let codex_installed_search = cx.new(|cx| TextInput::new("搜索已安装插件…", cx));
        let codex_market_search = cx.new(|cx| TextInput::new("搜索市场插件…", cx));
        let grok_installed_search = cx.new(|cx| TextInput::new("搜索已安装插件…", cx));
        let grok_market_search = cx.new(|cx| TextInput::new("搜索市场插件…", cx));
        let agent_session_search = cx.new(|cx| TextInput::new(crate::pages::workspace_search_placeholder(), cx));
        cx.subscribe(&agent_session_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(text) => {
                    crate::pages::tool_page::schedule_agent_session_search(
                        this,
                        text.clone(),
                        false,
                        cx,
                    );
                }
                crate::text_input::TextInputEvent::Enter => {
                    let query = this.ui.agent_session_search.read(cx).text().to_string();
                    crate::pages::tool_page::schedule_agent_session_search(this, query, true, cx);
                }
                _ => {}
            }
        })
        .detach();
        let antigravity_search = cx.new(|cx| TextInput::new("搜索账号（邮箱、备注）…", cx));
        let antigravity_session_search = cx.new(|cx| TextInput::new(crate::pages::workspace_search_placeholder(), cx));
        cx.subscribe(&antigravity_session_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
            match event {
                crate::text_input::TextInputEvent::Change(text) => {
                    crate::pages::antigravity_page::schedule_antigravity_session_search(
                        this,
                        text.clone(),
                        false,
                        cx,
                    );
                }
                crate::text_input::TextInputEvent::Enter => {
                    let query = this.ui.antigravity_session_search.read(cx).text().to_string();
                    crate::pages::antigravity_page::schedule_antigravity_session_search(
                        this,
                        query,
                        true,
                        cx,
                    );
                }
                _ => {}
            }
        })
        .detach();

        let proxy_host_input = cx.new(|cx| TextInput::new("127.0.0.1", cx));
        let proxy_port_input = cx.new(|cx| TextInput::new("7890", cx));

        let drag_reorder = match std::env::var("AITOOLPLUS_TEST_DRAG_HOVER").as_deref() {
            Ok("provider") => Some(DragReorderState::Provider {
                tool: ToolId::ClaudeCode,
                from_index: 0,
                hover_index: Some(1),
            }),
            Ok("failover") => Some(DragReorderState::GatewayFailover {
                cli: aitoolplus_core::gateway::GatewayCliKey::Claude,
                from_pos: 0,
                hover_pos: Some(1),
            }),
            Ok(s) if s.starts_with("failover:") => {
                let parts: Vec<&str> = s.split(':').collect();
                let from = parts.get(1).and_then(|p| p.parse().ok()).unwrap_or(0);
                let to = parts.get(2).and_then(|p| p.parse().ok()).unwrap_or(1);
                Some(DragReorderState::GatewayFailover {
                    cli: aitoolplus_core::gateway::GatewayCliKey::Claude,
                    from_pos: from,
                    hover_pos: Some(to),
                })
            }
            Ok(s) if s.starts_with("provider:") => {
                let parts: Vec<&str> = s.split(':').collect();
                let from = parts.get(1).and_then(|p| p.parse().ok()).unwrap_or(0);
                let to = parts.get(2).and_then(|p| p.parse().ok()).unwrap_or(1);
                Some(DragReorderState::Provider {
                    tool: ToolId::ClaudeCode,
                    from_index: from,
                    hover_index: Some(to),
                })
            }
            _ => None,
        };

        Self {
            drag_reorder,
            tool_tab: ToolTab::Providers,
            common_editors: Default::default(),
            common_dirty: false,
            provider_dialog: None,
            prompt_dialog: None,
            open_session: None,
            mcp_dialog: None,
            confirm: None,
            codex_unify_dialog: None,
            settings_tab: SettingsTab::General,
            skills_tool_filter: None,
            toast: None,
            mcp_discovered: false,
            skills_discovered: false,
            rename_dialog: None,
            session_cleanup_dialog: None,
            backup_rename_dialog: None,
            pi_ms_initialized: false,
            pi_ms_provider_input,
            pi_ms_model_input,
            pi_ms_thinking_input,
            pi_ms_provider: None,
            pi_ms_model: None,
            pi_ms_thinking: None,
            pi_ms_transport: None,
            pi_ms_cache_warming: None,
            opencode_ms_initialized: false,
            opencode_ms_model: None,
            opencode_ms_small_model: None,
            opencode_dropdown_open: None,
            opencode_dropdown_search,
            opencode_dropdown_active_index: None,
            opencode_dropdown_pressed_while_open: false,
            openclaw_ms_initialized: false,
            openclaw_ms_primary: None,
            openclaw_ms_fallbacks: Vec::new(),
            openclaw_dropdown_open: None,
            openclaw_dropdown_search,
            openclaw_dropdown_active_index: None,
            openclaw_dropdown_pressed_while_open: false,
            webdav_inputs: None,
            s3_inputs: None,
            restore_conflict_strategy: aitoolplus_core::backup::ConflictStrategy::Overwrite,
            restore_allow_custom_absolute: false,
            downloaded_update_asset_path: None,
            update_install_confirm_dialog: None,
            provider_test_results: Default::default(),
            update_info: None,
            update_checking: false,
            update_downloading: false,
            update_download_progress: 0.0,
            update_download_speed: 0,
            update_downloaded_bytes: 0,
            update_total_bytes: 0,
            update_error: None,
            custom_mirror_input,
            custom_api_input,
            remote_backups: vec![],
            backup_custom_inputs: None,
            tool_root_inputs: Default::default(),
            addon_editors: Default::default(),
            skill_git_url,
            proxy_url_input,
            proxy_protocol_dropdown_open: false,
            proxy_host_input,
            proxy_port_input,
            is_testing_proxy: false,
            proxy_test_result: None,
            cli_path_inputs: Default::default(),
            pi_extensions: None,
            pi_extensions_loading: false,
            pi_extension_input,
            grok_plugins: None,
            grok_plugins_loading: false,
            claude_marketplaces_input,
            claude_installed_search,
            claude_market_search,
            claude_market_page: 0,
            claude_market_page_size: 20,
            claude_market_scroll_handle: gpui::UniformListScrollHandle::new(),
            claude_marketplaces_expanded: false,
            claude_plugins_tab: ClaudePluginsTab::Installed,
            claude_plugins: None,
            claude_plugins_loading: false,
            pi_other_editor: None,
            runtime_files_cache: None,
            runtime_edit_dialog: None,
            prompt_search,
            mcp_search,
            selected_mcp_id: None,
            mcp_import_json_modal: None,
            mcp_import_existing_modal: false,
            mcp_editing_metadata: None,
            mcp_adding_tag: None,
            skill_search,
            skills_page_tab: SkillsPageTab::Installed,
            skill_store_search,
            skill_store_source: SkillStoreSource::default(),
            skill_store_repo_filter: "all".to_string(),
            skill_store_repo_dropdown_open: false,
            skill_store_status_filter: "all".to_string(),
            skill_store_status_dropdown_open: false,
            update_mirror_dropdown_open: false,
            skill_store_repos_search,
            skill_store_repo_manager_open: false,
            skill_store_new_repo_url,
            skill_store_new_repo_branch,
            skill_store_results: vec![],
            skill_store_scroll_handle: gpui::UniformListScrollHandle::new(),
            skill_store_loading: false,
            skill_store_error: None,
            skill_store_query: String::new(),
            skill_store_installing: None,
            skill_detail_dialog: None,
            selected_skill_id: None,
            skill_detail_active_doc: None,
            skill_editing_metadata: None,
            skill_adding_tag: None,
            skill_git_modal: None,
            skill_multi_select_modal: None,
            expanded_prompts: std::collections::HashSet::new(),
            pi_dropdown_open: None,
            pi_dropdown_typing: false,
            pi_dropdown_search,
            pi_dropdown_active_index: None,
            pi_dropdown_pressed_while_open: false,
            pi_dropdown_just_closed: None,
            codex_plugins: None,
            codex_plugins_loading: false,
            codex_installed_search,
            codex_market_search,
            grok_installed_search,
            grok_market_search,
            agent_session_search,
            agent_sessions: None,
            agent_sessions_loading: false,
            agent_session_scan: 0,
            agent_session_scroll: gpui::UniformListScrollHandle::new(),
            agent_session_content_hits: std::collections::HashMap::new(),
            agent_session_content_query: String::new(),
            agent_session_search_seq: 0,
            agent_session_indexing: None,
            antigravity_store: None,
            antigravity_loading: false,
            antigravity_dialog: None,
            antigravity_details_account: None,
            antigravity_device_account: None,
            antigravity_editing_label: None,
            antigravity_refreshing_all: false,
            antigravity_manager_importing: false,
            local_env_tools: Vec::new(),
            local_env_loading: false,
            local_env_loaded: false,
            local_env_busy: None,
            local_env_last_checked: None,
            antigravity_refreshing_ids: std::collections::HashSet::new(),
            antigravity_search,
            antigravity_quota_window: if std::env::var("AITOOLPLUS_ANTIGRAVITY_WINDOW").map(|v| v.to_lowercase()).as_deref() == Ok("weekly") {
                AntigravityQuotaWindow::Weekly
            } else {
                AntigravityQuotaWindow::default()
            },
            antigravity_tier_filter: match std::env::var("AITOOLPLUS_ANTIGRAVITY_TIER").map(|v| v.to_lowercase()).as_deref() {
                Ok("pro") => AntigravityTierFilter::Pro,
                Ok("plus") => AntigravityTierFilter::Plus,
                Ok("ultra") => AntigravityTierFilter::Ultra,
                Ok("free") => AntigravityTierFilter::Free,
                _ => AntigravityTierFilter::All,
            },
            antigravity_tab: AntigravityPageTab::Accounts,
            antigravity_session_filter: AntigravitySessionFilter::All,
            antigravity_session_search,
            antigravity_sessions: None,
            antigravity_sessions_loading: false,
            antigravity_open_session: None,
            antigravity_session_scroll_handle: gpui::UniformListScrollHandle::new(),
            antigravity_session_content_hits: std::collections::HashMap::new(),
            antigravity_session_content_query: String::new(),
            antigravity_session_search_seq: 0,
            antigravity_session_indexing: None,
            session_messages_cache: None,
            session_messages_loading: None,
            session_actions_menu_open: false,
            session_expanded_blocks: std::collections::HashSet::new(),
            session_expanded_thinkings: std::collections::HashSet::new(),
            session_expanded_outputs: std::collections::HashSet::new(),
            session_message_limit: 80,
            session_list_state: None,
            skills_more_actions_open: false,
            cc_switch_custom_db_path: None,
            cc_switch_importing: false,
            usage_db: None,
            usage_range: UsageRangePreset::Today,
            usage_app_filter: None,
            usage_provider_filter: None,
            usage_model_filter: None,
            usage_subtab: UsageSubTab::Logs,
            usage_chart_metric: UsageChartMetric::Tokens,
            usage_chart_type: UsageChartType::Area,
            usage_hovered_bucket: None,
            usage_provider_menu_open: false,
            usage_model_menu_open: false,
            usage_date_menu_open: false,
            usage_status_menu_open: false,
            usage_refresh_menu_open: false,
            usage_page: 0,
            usage_status_filter: None,
            usage_refresh_interval: 30,
            usage_syncing: false,
            backup_busy: false,
            skills_busy: false,
            cc_switch_busy: false,
            usage_refreshing: false,
            usage_load_failed: false,
            usage_refresh_pending: false,
            usage_refresh_gen: 0,
            usage_data_dirty: false,
            usage_last_sync_at: None,
            usage_last_refresh_at: None,
            usage_auto_sync: true,
            usage_has_auto_scanned: false,
            antigravity_last_sync_at: None,
            usage_summary: None,
            usage_trends: Vec::new(),
            usage_provider_stats: Vec::new(),
            usage_provider_options: Vec::new(),
            usage_model_stats: Vec::new(),
            usage_model_options: Vec::new(),
            usage_logs: aitoolplus_core::usage::PaginatedLogs::default(),
            usage_pricing: Vec::new(),
            usage_pricing_search: None,
            usage_editing_pricing: None,
            usage_models_dev_syncing: false,
            usage_unpriced_models: Vec::new(),
            usage_app_pricing_configs: Vec::new(),
            usage_app_pricing_inputs: std::collections::BTreeMap::new(),
            usage_app_pricing_sources: std::collections::BTreeMap::new(),
            gateway_tab: GatewayTab::Overview,
            gateway_status: None,
            gateway_takeovers: Vec::new(),
            gateway_requests: Vec::new(),
            gateway_selected_request: None,
            gateway_settings: aitoolplus_core::gateway::GatewaySettings::default(),
            gateway_busy: false,
        }
    }

    pub fn pi_other_editor(
        &mut self,
        initial: &str,
        cx: &mut Context<Workspace>,
    ) -> gpui::Entity<TextArea> {
        if let Some(editor) = &self.pi_other_editor {
            return editor.clone();
        }
        let initial = initial.to_string();
        let editor = cx.new(|cx| {
            let mut ta = TextArea::new("{}", cx);
            ta.set_text_silent(initial, cx);
            ta.set_syntax_mode(crate::text_area::SyntaxMode::Json, cx);
            ta
        });
        self.pi_other_editor = Some(editor.clone());
        editor
    }

    pub fn addon_editor(
        &mut self,
        kind: aitoolplus_core::opencode_addons::AddonKind,
        current: &str,
        cx: &mut Context<Workspace>,
    ) -> gpui::Entity<TextArea> {
        let key = kind.key().to_string();
        if let Some(editor) = self.addon_editors.get(&key) {
            return editor.clone();
        }
        let current = current.to_string();
        let editor = cx.new(|cx| {
            let mut editor = TextArea::new("{}", cx);
            editor.set_max_lines(16, cx);
            editor.set_text_silent(current, cx);
            editor
        });
        self.addon_editors.insert(key, editor.clone());
        editor
    }

    pub fn cli_path_input(
        &mut self,
        command: &str,
        current: &str,
        cx: &mut Context<Workspace>,
    ) -> gpui::Entity<TextInput> {
        if let Some(input) = self.cli_path_inputs.get(command) {
            return input.clone();
        }
        let current = current.to_string();
        let input = cx.new(|cx| {
            let mut input = TextInput::new("C:\\path\\to\\cli.exe", cx);
            input.set_text_silent(current, cx);
            input
        });
        self.cli_path_inputs.insert(command.into(), input.clone());
        input
    }

    pub fn tool_root_input(
        &mut self,
        tool: ToolId,
        current: &str,
        cx: &mut Context<Workspace>,
    ) -> gpui::Entity<TextInput> {
        let key = tool.key().to_string();
        if let Some(input) = self.tool_root_inputs.get(&key) {
            return input.clone();
        }
        let current = current.to_string();
        let input = cx.new(|cx| {
            let mut input = TextInput::new("D:\\custom\\tool-root", cx);
            input.set_text_silent(current, cx);
            input
        });
        self.tool_root_inputs.insert(key, input.clone());
        input
    }

    pub fn backup_custom_inputs(&mut self, cx: &mut Context<Workspace>) -> &BackupCustomInputs {
        if self.backup_custom_inputs.is_none() {
            self.backup_custom_inputs = Some(BackupCustomInputs {
                source: cx.new(|cx| TextInput::new("D:\\path\\to\\file-or-folder", cx)),
                restore: cx.new(|cx| TextInput::new("可选恢复路径 / optional restore path", cx)),
            });
        }
        self.backup_custom_inputs
            .as_ref()
            .expect("backup custom inputs initialized")
    }

    pub fn webdav_inputs(
        &mut self,
        config: &aitoolplus_core::settings::WebDavConfig,
        cx: &mut Context<Workspace>,
    ) -> &WebDavInputs {
        if self.webdav_inputs.is_none() {
            let url = cx.new(|cx| {
                let mut input =
                    TextInput::new("https://dav.example.com/remote.php/dav/files/user", cx);
                input.set_text_silent(config.url.clone(), cx);
                input
            });
            let username = cx.new(|cx| {
                let mut input = TextInput::new("Username", cx);
                input.set_text_silent(config.username.clone(), cx);
                input
            });
            let password = cx.new(|cx| {
                let mut input = TextInput::new("Password", cx);
                input.set_secret(true, cx);
                input.set_text_silent(config.password.clone(), cx);
                input
            });
            let remote_directory = cx.new(|cx| {
                let mut input = TextInput::new("aitoolplus", cx);
                input.set_text_silent(config.remote_directory.clone(), cx);
                input
            });
            self.webdav_inputs = Some(WebDavInputs {
                url,
                username,
                password,
                remote_directory,
            });
        }
        self.webdav_inputs
            .as_ref()
            .expect("webdav inputs initialized")
    }

    pub fn s3_inputs(
        &mut self,
        config: &aitoolplus_core::settings::S3Config,
        cx: &mut Context<Workspace>,
    ) -> &S3Inputs {
        if self.s3_inputs.is_none() {
            let endpoint = cx.new(|cx| {
                let mut input = TextInput::new("https://s3.amazonaws.com", cx);
                input.set_text_silent(config.endpoint.clone(), cx);
                input
            });
            let region = cx.new(|cx| {
                let mut input = TextInput::new("us-east-1", cx);
                input.set_text_silent(config.region.clone(), cx);
                input
            });
            let bucket = cx.new(|cx| {
                let mut input = TextInput::new("my-backup-bucket", cx);
                input.set_text_silent(config.bucket.clone(), cx);
                input
            });
            let access_key_id = cx.new(|cx| {
                let mut input = TextInput::new("Access Key ID / AKIA...", cx);
                input.set_text_silent(config.access_key_id.clone(), cx);
                input
            });
            let secret_access_key = cx.new(|cx| {
                let mut input = TextInput::new("Secret Access Key", cx);
                input.set_secret(true, cx);
                input.set_text_silent(config.secret_access_key.clone(), cx);
                input
            });
            let prefix = cx.new(|cx| {
                let mut input = TextInput::new("aitoolplus", cx);
                input.set_text_silent(config.prefix.clone(), cx);
                input
            });
            self.s3_inputs = Some(S3Inputs {
                endpoint,
                region,
                bucket,
                access_key_id,
                secret_access_key,
                prefix,
            });
        }
        self.s3_inputs.as_ref().expect("s3 inputs initialized")
    }

    pub fn close_skill_multi_select_modal(&mut self) {
        if let Some(modal) = self.skill_multi_select_modal.take() {
            if !modal.busy {
                if let SkillMultiSelectMode::InstallFromGit { cloned } = modal.mode {
                    aitoolplus_core::skill_git::cleanup_cloned_repo(&cloned.temp_dir);
                }
            }
        }
    }

    pub fn dismiss_confirm(&mut self) {
        if let Some(confirm) = self.confirm.take() {
            if let ConfirmAction::OverwriteGitSkills { cloned, .. } = confirm.action {
                aitoolplus_core::skill_git::cleanup_cloned_repo(&cloned.temp_dir);
            }
        }
    }

    pub fn on_page_change(&mut self, page: Page, _cx: &mut Context<Workspace>) {
        self.toast = None;
        self.dismiss_confirm();
        self.session_cleanup_dialog = None;
        self.skill_git_modal = None;
        self.close_skill_multi_select_modal();
        self.skill_store_repo_manager_open = false;
        self.selected_mcp_id = None;
        self.mcp_import_json_modal = None;
        self.mcp_import_existing_modal = false;
        self.mcp_editing_metadata = None;
        self.mcp_adding_tag = None;
        if let Page::Tool(tool) = page {
            let valid_tab = match self.tool_tab {
                ToolTab::Providers | ToolTab::Prompts | ToolTab::Runtime | ToolTab::Sessions => true,
                ToolTab::Common => tool == aitoolplus_core::tools::ToolId::Pi,
                ToolTab::Extensions => tool == aitoolplus_core::tools::ToolId::Pi,
                ToolTab::Plugins => matches!(tool, aitoolplus_core::tools::ToolId::ClaudeCode | aitoolplus_core::tools::ToolId::Codex | aitoolplus_core::tools::ToolId::Grok),
                ToolTab::Marketplace => matches!(tool, aitoolplus_core::tools::ToolId::ClaudeCode | aitoolplus_core::tools::ToolId::Codex | aitoolplus_core::tools::ToolId::Grok),
                ToolTab::Addons => tool == aitoolplus_core::tools::ToolId::OpenCode,
            };
            if !valid_tab {
                self.tool_tab = ToolTab::Providers;
            }
        }
    }

    pub fn modal_active(&self) -> bool {
        self.provider_dialog.is_some()
            || self.prompt_dialog.is_some()
            || self.mcp_dialog.is_some()
            || self.confirm.is_some()
            || self.rename_dialog.is_some()
            || self.session_cleanup_dialog.is_some()
            || self.backup_rename_dialog.is_some()
            || self.runtime_edit_dialog.is_some()
            || self.skill_detail_dialog.is_some()
            || self.selected_skill_id.is_some()
            || self.skill_editing_metadata.is_some()
            || self.skill_adding_tag.is_some()
            || self.skill_git_modal.is_some()
            || self.skill_multi_select_modal.is_some()
            || self.skill_store_repo_manager_open
            || self.selected_mcp_id.is_some()
            || self.mcp_import_json_modal.is_some()
            || self.mcp_import_existing_modal
            || self.mcp_editing_metadata.is_some()
            || self.mcp_adding_tag.is_some()
            || self.antigravity_dialog.is_some()
            || self.antigravity_details_account.is_some()
            || self.antigravity_device_account.is_some()
            || self.antigravity_editing_label.is_some()
            || self.update_install_confirm_dialog.is_some()
            || self.codex_unify_dialog.is_some()
            || self.gateway_selected_request.is_some()
            || self.usage_editing_pricing.is_some()
    }

    pub fn has_non_drawer_modal(&self) -> bool {
        self.provider_dialog.is_some()
            || self.prompt_dialog.is_some()
            || self.mcp_dialog.is_some()
            || self.confirm.is_some()
            || self.rename_dialog.is_some()
            || self.session_cleanup_dialog.is_some()
            || self.backup_rename_dialog.is_some()
            || self.runtime_edit_dialog.is_some()
            || self.skill_detail_dialog.is_some()
            || self.skill_editing_metadata.is_some()
            || self.skill_adding_tag.is_some()
            || self.skill_git_modal.is_some()
            || self.skill_multi_select_modal.is_some()
            || self.skill_store_repo_manager_open
            || self.mcp_import_json_modal.is_some()
            || self.mcp_import_existing_modal
            || self.mcp_editing_metadata.is_some()
            || self.mcp_adding_tag.is_some()
            || self.antigravity_dialog.is_some()
            || self.antigravity_details_account.is_some()
            || self.antigravity_device_account.is_some()
            || self.antigravity_editing_label.is_some()
            || self.update_install_confirm_dialog.is_some()
            || self.codex_unify_dialog.is_some()
            || self.gateway_selected_request.is_some()
            || self.usage_editing_pricing.is_some()
    }

    pub fn close_all_modals(&mut self) {
        self.provider_dialog = None;
        self.prompt_dialog = None;
        self.mcp_dialog = None;
        self.dismiss_confirm();
        self.rename_dialog = None;
        self.session_cleanup_dialog = None;
        self.backup_rename_dialog = None;
        self.runtime_edit_dialog = None;
        self.skill_detail_dialog = None;
        self.selected_skill_id = None;
        self.skill_editing_metadata = None;
        self.skill_adding_tag = None;
        self.skill_git_modal = None;
        self.close_skill_multi_select_modal();
        self.skill_store_repo_manager_open = false;
        self.selected_mcp_id = None;
        self.mcp_import_json_modal = None;
        self.mcp_import_existing_modal = false;
        self.mcp_editing_metadata = None;
        self.mcp_adding_tag = None;
        self.antigravity_dialog = None;
        self.antigravity_details_account = None;
        self.antigravity_device_account = None;
        self.antigravity_editing_label = None;
        self.update_install_confirm_dialog = None;
        self.codex_unify_dialog = None;
        self.gateway_selected_request = None;
        self.usage_editing_pricing = None;
    }

    /// Resolve or lazily create the common-config editor for a tool.
    /// `current` is the persisted common config text, read by the caller.
    pub fn common_editor(
        &mut self,
        tool: ToolId,
        current: &str,
        cx: &mut Context<Workspace>,
    ) -> gpui::Entity<TextArea> {
        let key = tool.key().to_string();
        if let Some(e) = self.common_editors.get(&key) {
            return e.clone();
        }
        let current = current.to_string();
        let editor = cx.new(|cx| {
            let mut ta = TextArea::new("{}", cx);
            ta.set_text_silent(current, cx);
            ta
        });
        self.common_editors.insert(key, editor.clone());
        editor
    }

    pub fn toast(&mut self, message: impl Into<String>, error: bool) {
        let id = TOAST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.toast = Some(Toast {
            id,
            message: message.into(),
            error,
            created_at: std::time::Instant::now(),
        });
    }
}

/// Shared modal scaffold: darkened backdrop + centered card.
pub fn modal_scaffold(
    theme: &Theme,
    title: &str,
    body: gpui::AnyElement,
    cx: &mut Context<Workspace>,
    on_close: impl Fn(&mut Workspace, &ClickEvent, &mut Window, &mut Context<Workspace>) + 'static,
) -> gpui::AnyElement {
    modal_scaffold_sized(theme, title, px(560.0), None, body, cx, on_close)
}

/// Shared modal scaffold with configurable card width.
pub fn modal_scaffold_custom(
    theme: &Theme,
    title: &str,
    width: gpui::Pixels,
    body: gpui::AnyElement,
    cx: &mut Context<Workspace>,
    on_close: impl Fn(&mut Workspace, &ClickEvent, &mut Window, &mut Context<Workspace>) + 'static,
) -> gpui::AnyElement {
    modal_scaffold_sized(theme, title, width, Some(px(720.0)), body, cx, on_close)
}

pub struct ModalFocusHandle(pub gpui::FocusHandle);
impl gpui::Global for ModalFocusHandle {}

pub struct DrawerFocusHandle(pub gpui::FocusHandle);
impl gpui::Global for DrawerFocusHandle {}

pub fn focus_drawer(window: &mut Window, cx: &mut gpui::App) {
    if let Some(fh) = cx.try_global::<DrawerFocusHandle>().map(|g| g.0.clone()) {
        fh.focus(window, cx);
    }
}

pub fn modal_scaffold_sized(
    theme: &Theme,
    title: &str,
    width: gpui::Pixels,
    height: Option<gpui::Pixels>,
    body: gpui::AnyElement,
    cx: &mut Context<Workspace>,
    on_close: impl Fn(&mut Workspace, &ClickEvent, &mut Window, &mut Context<Workspace>) + 'static,
) -> gpui::AnyElement {
    use gpui_kit::base::FocusTrapElement as _;

    let t = theme.clone();
    let on_close = std::rc::Rc::new(on_close);
    let on_close_backdrop = on_close.clone();
    let on_close_button = on_close.clone();
    let modal_focus = cx.try_global::<ModalFocusHandle>().map(|g| g.0.clone());
    let modal_title_key = title.to_string();
    let backdrop_bg = t.modal_backdrop;

    let backdrop = div()
        .id("modal-backdrop")
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |ws, ev, window, cx| on_close_backdrop(ws, ev, window, cx)));

    let mut dialog = div()
        .id("modal-card")
        .w(width)
        .max_w(gpui::relative(0.92))
        .max_h(gpui::relative(0.90))
        .p(px(20.0))
        .rounded(px(14.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .shadow_xl()
        .occlude()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            // stop mouse down inside the dialog from bubbling
            cx.stop_propagation();
        })
        .on_click(|_, _, cx| {
            // stop clicks inside the dialog from closing it
            cx.stop_propagation();
        })
        .on_key_down(cx.listener(|ws, ev: &gpui::KeyDownEvent, _, cx| {
            if ev.keystroke.key == "escape" {
                ws.ui.close_all_modals();
                cx.notify();
            }
        }));

    if let Some(h) = height {
        dialog = dialog.h(h);
    }

    let dialog = dialog
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .mb(px(12.0))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(title.to_string()),
                )
                .child(crate::components::icon_button_svg(
                    "modal-close",
                    crate::icons::X_SVG,
                    "Close",
                    false,
                    theme,
                    cx,
                    move |ws, ev, window, cx| {
                        ws.ui.close_all_modals();
                        on_close_button(ws, ev, window, cx);
                        cx.notify();
                    },
                )),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .flex_col()
                .child(body),
        );

    let dialog_el: gpui::AnyElement = if let Some(fh) = modal_focus {
        dialog
            .track_focus(&fh)
            .focus_trap("workspace-modal-trap", &fh)
            .into_any_element()
    } else {
        dialog.into_any_element()
    };

    let dialog_wrap = div()
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(dialog_el)
        .with_animation(
            gpui::ElementId::Name(format!("modal-card-anim-{modal_title_key}").into()),
            gpui::Animation::new(crate::motion::MODAL_ENTER)
                .with_easing(crate::motion::ease_out_cubic),
            |el, delta| el.pt(px((1.0 - delta) * 12.0)).opacity(0.4 + 0.6 * delta),
        );

    backdrop
        .child(dialog_wrap)
        .with_animation(
            gpui::ElementId::Name(format!("modal-backdrop-anim-{modal_title_key}").into()),
            gpui::Animation::new(crate::motion::MODAL_BACKDROP_ENTER)
                .with_easing(crate::motion::ease_out_cubic),
            move |el, delta| el.bg(crate::motion::scale_alpha(backdrop_bg, delta)),
        )
        .into_any_element()
}

pub fn drawer_scaffold(
    id_prefix: &'static str,
    theme: &Theme,
    width: gpui::Pixels,
    modal_above: bool,
    content: gpui::AnyElement,
    cx: &mut Context<Workspace>,
    on_close: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> gpui::AnyElement {
    use gpui_kit::base::FocusTrapElement as _;

    let t = theme.clone();
    let on_close = std::rc::Rc::new(on_close);
    let on_close_backdrop = on_close.clone();
    let on_close_esc = on_close;
    let drawer_focus = cx.try_global::<DrawerFocusHandle>().map(|g| g.0.clone());

    let backdrop_scrim = crate::rgba_const(0x00000038);
    let backdrop = div()
        .id(gpui::SharedString::from(format!("{id_prefix}-backdrop")))
        .absolute()
        .inset_0()
        .occlude()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |ws, _, window, cx| {
            on_close_backdrop(ws, window, cx);
        }))
        .with_animation(
            gpui::ElementId::Name(format!("{id_prefix}-backdrop-anim").into()),
            gpui::Animation::new(crate::motion::MODAL_BACKDROP_ENTER)
                .with_easing(crate::motion::ease_out_cubic),
            move |el, delta| el.bg(crate::motion::scale_alpha(backdrop_scrim, delta)),
        );

    let panel = div()
        .id(gpui::SharedString::from(format!("{id_prefix}-panel")))
        .size_full()
        .occlude()
        .bg(t.card_bg)
        .border_l_1()
        .border_color(t.card_border)
        .shadow_xl()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(|_, _, cx| {
            cx.stop_propagation();
        })
        .on_key_down(cx.listener(move |ws, ev: &gpui::KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" && !ws.ui.has_non_drawer_modal() {
                on_close_esc(ws, window, cx);
            }
        }))
        .child(content);

    let panel_el: gpui::AnyElement = if !modal_above {
        if let Some(fh) = drawer_focus {
            panel
                .track_focus(&fh)
                .focus_trap("workspace-drawer-trap", &fh)
                .into_any_element()
        } else {
            panel.into_any_element()
        }
    } else {
        panel.into_any_element()
    };

    let panel_slot = div()
        .absolute()
        .top_0()
        .right_0()
        .bottom_0()
        .h_full()
        .w(width)
        .child(panel_el)
        .with_animation(
            gpui::ElementId::Name(format!("{id_prefix}-panel-anim").into()),
            gpui::Animation::new(crate::motion::DRAWER_ENTER)
                .with_easing(crate::motion::ease_out_cubic),
            |el, delta| el.right(px(-220.0 * (1.0 - delta))).opacity(0.65 + 0.35 * delta),
        );

    div()
        .id(gpui::SharedString::from(format!("{id_prefix}-overlay")))
        .absolute()
        .inset_0()
        .size_full()
        .occlude()
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(backdrop)
        .child(panel_slot)
        .into_any_element()
}

pub fn render_confirm_dialog(
    state: ConfirmState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let ConfirmState {
        title,
        message,
        action,
    } = state;
    let i = ws.i18n;
    let confirm_label = match &action {
        ConfirmAction::OverwriteGitSkills { .. }
        | ConfirmAction::OverwriteStoreSkill { .. }
        | ConfirmAction::OverwriteImportSkillDir { .. }
        | ConfirmAction::OverwriteInstallSkillZip { .. } => i.raw("覆盖安装", "Overwrite"),
        _ => i.t("pages.delete"),
    };
    let cancel_label = i.t("pages.cancel");

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(t.text_secondary)
                .child(message),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(button_l(
                    "confirm-cancel",
                    cancel_label,
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.dismiss_confirm();
                        cx.notify();
                    },
                ))
                .child(button_l(
                    "confirm-ok",
                    confirm_label,
                    ButtonVariant::Danger,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        ws.ui.confirm = None;
                        execute_confirm(action.clone(), ws, cx);
                    },
                )),
        );

    modal_scaffold_sized(&t, &title, px(420.0), None, body.into_any_element(), cx, |ws, _, _, cx| {
        ws.ui.dismiss_confirm();
        cx.notify();
    })
}

pub fn render_codex_unify_dialog(
    state: CodexUnifyDialogState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    match state {
        CodexUnifyDialogState::Enable { migrate_existing, busy } => {
            let title = i.t("settings_import.unify_codex_history_title");
            let message = i.t("settings_import.unify_codex_history_message");
            let check_label = i.t("settings_import.unify_codex_history_migrate_existing");
            let confirm_label = i.t("settings_import.unify_codex_history_confirm");
            let cancel_label = i.t("pages.cancel");

            let body = div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .text_color(t.text_secondary)
                        .child(message),
                )
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(6.0))
                        .bg(crate::rgba_const(0xf59e0b15))
                        .border_1()
                        .border_color(crate::rgba_const(0xf59e0b35))
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(crate::rgba_const(0xf59e0bff))
                        .child("提示：跨供应商继续旧会话时，对方后端可能无法解密会话中的 encrypted_content 推理内容导致续聊失败，建议老会话回原供应商继续。"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(t.sidebar_bg)
                        .border_1()
                        .border_color(t.card_border)
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(check_label),
                        )
                        .child(toggle(
                            "dialog-migrate-existing",
                            migrate_existing,
                            &t,
                            cx,
                            |ws, _, _, cx| {
                                if let Some(CodexUnifyDialogState::Enable { busy: true, .. }) =
                                    ws.ui.codex_unify_dialog
                                {
                                    return;
                                }
                                if let Some(CodexUnifyDialogState::Enable { ref mut migrate_existing, .. }) =
                                    ws.ui.codex_unify_dialog
                                {
                                    *migrate_existing = !*migrate_existing;
                                    cx.notify();
                                }
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(button_l(
                            "unify-enable-cancel",
                            cancel_label,
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _, _, cx| {
                                if let Some(CodexUnifyDialogState::Enable { busy: true, .. }) =
                                    ws.ui.codex_unify_dialog
                                {
                                    return;
                                }
                                ws.ui.codex_unify_dialog = None;
                                cx.notify();
                            },
                        ))
                        .child(button_loading_l(
                            "unify-enable-confirm",
                            confirm_label,
                            ButtonVariant::Primary,
                            busy,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                if busy {
                                    return;
                                }
                                let migrate = match ws.ui.codex_unify_dialog {
                                    Some(CodexUnifyDialogState::Enable { migrate_existing, .. }) => migrate_existing,
                                    _ => migrate_existing,
                                };
                                ws.enable_codex_unified_history(migrate, cx);
                            },
                        )),
                );

            modal_scaffold_sized(&t, &title, px(520.0), None, body.into_any_element(), cx, |ws, _, _, cx| {
                if let Some(CodexUnifyDialogState::Enable { busy: true, .. }) = ws.ui.codex_unify_dialog {
                    return;
                }
                ws.ui.codex_unify_dialog = None;
                cx.notify();
            })
        }
        CodexUnifyDialogState::Disable { has_backup, restore_backup, busy } => {
            let title = i.t("settings_import.unify_codex_history_off_title");
            let message = i.t("settings_import.unify_codex_history_off_message");
            let check_label = i.t("settings_import.unify_codex_history_off_restore_backup");
            let confirm_label = i.t("settings_import.unify_codex_history_off_confirm");
            let cancel_label = i.t("pages.cancel");

            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .text_color(t.text_secondary)
                        .child(message),
                );

            if has_backup {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(t.sidebar_bg)
                        .border_1()
                        .border_color(t.card_border)
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(check_label),
                        )
                        .child(toggle(
                            "dialog-restore-backup",
                            restore_backup,
                            &t,
                            cx,
                            |ws, _, _, cx| {
                                if let Some(CodexUnifyDialogState::Disable { busy: true, .. }) =
                                    ws.ui.codex_unify_dialog
                                {
                                    return;
                                }
                                if let Some(CodexUnifyDialogState::Disable { ref mut restore_backup, .. }) =
                                    ws.ui.codex_unify_dialog
                                {
                                    *restore_backup = !*restore_backup;
                                    cx.notify();
                                }
                            },
                        )),
                );
            }

            body = body.child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(button_l(
                        "unify-disable-cancel",
                        cancel_label,
                        ButtonVariant::Secondary,
                        &t,
                        cx,
                        |ws, _, _, cx| {
                            if let Some(CodexUnifyDialogState::Disable { busy: true, .. }) =
                                ws.ui.codex_unify_dialog
                            {
                                return;
                            }
                            ws.ui.codex_unify_dialog = None;
                            cx.notify();
                        },
                    ))
                    .child(button_loading_l(
                        "unify-disable-confirm",
                        confirm_label,
                        ButtonVariant::Danger,
                        busy,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            if busy {
                                return;
                            }
                            let restore = match ws.ui.codex_unify_dialog {
                                Some(CodexUnifyDialogState::Disable { restore_backup, .. }) => restore_backup,
                                _ => restore_backup,
                            };
                            ws.disable_codex_unified_history(if has_backup { restore } else { false }, cx);
                        },
                    )),
            );

            modal_scaffold_sized(&t, &title, px(520.0), None, body.into_any_element(), cx, |ws, _, _, cx| {
                if let Some(CodexUnifyDialogState::Disable { busy: true, .. }) = ws.ui.codex_unify_dialog {
                    return;
                }
                ws.ui.codex_unify_dialog = None;
                cx.notify();
            })
        }
    }
}

pub fn render_update_install_dialog(
    asset_path: std::path::PathBuf,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let title = i.t("pages.install_application_update");
    let version_text = if let Some(info) = &ws.ui.update_info {
        format!("v{} → v{}", info.current_version, info.latest_version)
    } else {
        String::new()
    };

    let filename = asset_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    let path_clone = asset_path.clone();

    let filename_lower = filename.to_ascii_lowercase();
    let action_hint = if filename_lower.ends_with(".dmg") {
        i.raw(
            "更新镜像已准备就绪。点击“立即安装并重启”将自动挂载镜像、替换 AIToolPlus.app、解除系统隔离属性并重启应用。",
            "Update image ready. Clicking \"Install & Restart Now\" will mount the DMG, replace AIToolPlus.app, clear quarantine, and relaunch automatically.",
        )
    } else if filename_lower.ends_with(".deb") || filename_lower.ends_with(".rpm") {
        i.raw(
            "更新包已准备就绪。点击“立即安装并重启”将弹出系统授权框以升级软件包，并在完成后自动重启应用。",
            "Update package ready. Clicking \"Install & Restart Now\" will request administrator permission via your system dialog to upgrade the package and relaunch automatically.",
        )
    } else {
        i.t("pages.the_update_package_has")
    };

    let body = div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(36.0))
                        .h(px(36.0))
                        .rounded(px(8.0))
                        .bg(t.accent.opacity(0.12))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::icons::svg_icon(
                            crate::icons::DOWNLOAD_SVG,
                            px(20.0),
                            t.accent,
                        )),
                )
                .child(
                    div()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(i.t("pages.update_package_downloaded_succ")),
                        )
                        .when(!version_text.is_empty(), |s| {
                            s.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.accent)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(version_text),
                            )
                        }),
                ),
        )
        .child(
            div()
                .p(px(12.0))
                .rounded(px(6.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.card_border)
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(gpui::relative(1.5))
                        .text_color(t.text_secondary)
                        .child(action_hint),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.text_muted)
                        .child(format!("{}: {}", i.t("pages.file"), filename)),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.success)
                        .child(i.t("pages.all_configurations_in_aitoolpl")),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .items_center()
                .gap(px(8.0))
                .child(button_l(
                    "install-update-later-btn",
                    i.t("pages.install_later"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.update_install_confirm_dialog = None;
                        cx.notify();
                    },
                ))
                .child(button_l(
                    "install-update-now-btn",
                    i.t("pages.install_and_restart_now"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        ws.ui.update_install_confirm_dialog = None;
                        ws.ui.downloaded_update_asset_path = None;
                        if let Err(e) =
                            aitoolplus_core::updater::install_update_and_restart(&path_clone)
                        {
                            ws.ui.toast(format!("启动安装程序失败: {e}"), true);
                            cx.notify();
                        }
                    },
                )),
        );

    modal_scaffold_sized(
        &t,
        &title,
        px(480.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.update_install_confirm_dialog = None;
            cx.notify();
        },
    )
}

fn execute_confirm(action: ConfirmAction, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let i = ws.i18n;
    match action {
        ConfirmAction::DeleteProvider { tool, id } => {
            let deleted_name = ws
                .store
                .store()
                .tool(tool)
                .providers
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let _ = ws.store.update(|store| {
                let section = store.tool_mut(tool);
                aitoolplus_core::providers::delete(&mut section.providers, &id);
            });
            ws.persist_store();
            ws.ui.runtime_files_cache = None;

            // Clean up native runtime files for tools that persist multi-provider catalogs (parity with cc-switch)
            match tool {
                aitoolplus_core::ToolId::Pi => {
                    let paths = (*ws.paths).clone();
                    if let Err(e) = aitoolplus_core::pi_runtime::remove_provider(&paths, &id) {
                        tracing::warn!("failed to remove provider from Pi runtime: {e}");
                    }
                    ws.ui.pi_extensions = None;
                    ws.ui.pi_ms_initialized = false;
                }
                aitoolplus_core::ToolId::Mcode => {
                    let paths = (*ws.paths).clone();
                    if let Err(e) = aitoolplus_core::adapters::mcode::remove_provider(&paths, &id) {
                        tracing::warn!("failed to remove provider from MCode runtime: {e}");
                    }
                }
                aitoolplus_core::ToolId::OpenCode => {
                    let paths = (*ws.paths).clone();
                    if let Err(e) = aitoolplus_core::adapters::opencode::remove_provider(&paths, &id) {
                        tracing::warn!("failed to remove provider from OpenCode runtime: {e}");
                    }
                    ws.ui.opencode_ms_initialized = false;
                }
                aitoolplus_core::ToolId::OpenClaw => {
                    let paths = (*ws.paths).clone();
                    if let Err(e) = aitoolplus_core::adapters::openclaw::remove_provider(&paths, &id) {
                        tracing::warn!("failed to remove provider from OpenClaw runtime: {e}");
                    }
                    ws.ui.openclaw_ms_initialized = false;
                }
                aitoolplus_core::ToolId::Hermes => {
                    let h = aitoolplus_core::hermes::HermesRuntimePaths::from_paths(&ws.paths);
                    if let Err(e) = aitoolplus_core::hermes::remove_provider(&h, &id) {
                        tracing::warn!("failed to remove provider from Hermes runtime: {e}");
                    }
                    let id_tail = id.strip_prefix("hermes:").unwrap_or(&id);
                    if !deleted_name.is_empty()
                        && aitoolplus_core::hermes::slug_key(&deleted_name)
                            != aitoolplus_core::hermes::slug_key(id_tail)
                        && let Err(e) = aitoolplus_core::hermes::remove_provider(&h, &deleted_name)
                    {
                        tracing::warn!("failed to remove provider by name from Hermes runtime: {e}");
                    }
                }
                aitoolplus_core::ToolId::Dsh => {
                    let d = aitoolplus_core::dsh::DshRuntimePaths::from_paths(&ws.paths);
                    if let Err(e) = aitoolplus_core::dsh::remove_provider(&d, &id) {
                        tracing::warn!("failed to remove provider from DSH runtime: {e}");
                    }
                }
                aitoolplus_core::ToolId::ClaudeDesktop => {
                    let cd = aitoolplus_core::claude_desktop::ClaudeDesktopPaths::from_paths(&ws.paths);
                    if let Err(e) = aitoolplus_core::claude_desktop::remove_provider(&cd, &id) {
                        tracing::warn!("failed to remove provider from Claude Desktop: {e}");
                    }
                }
                _ => {}
            }

            // Sync with Gateway manifest if this deleted provider was the active P0
            let cli_key = match tool {
                aitoolplus_core::ToolId::ClaudeCode => Some(aitoolplus_core::gateway::GatewayCliKey::Claude),
                aitoolplus_core::ToolId::Codex => Some(aitoolplus_core::gateway::GatewayCliKey::Codex),
                _ => None,
            };
            if let Some(cli) = cli_key {
                let paths = (*ws.paths).clone();
                if let Some(mut manifest) = aitoolplus_core::gateway::CliProxyManifest::read(&paths, cli) {
                    if manifest.enabled && manifest.primary_provider_id == id {
                        let next_provider = ws.store.store().tool(tool).providers.iter().find(|p| !p.is_disabled).map(|p| p.id.clone());
                        if let Some(next_id) = next_provider {
                            manifest.primary_provider_id = next_id.clone();
                            let _ = manifest.write(&paths);
                            let _ = ws.store.update(|store| {
                                let section = store.tool_mut(tool);
                                aitoolplus_core::providers::select(&mut section.providers, &next_id);
                            });
                            ws.persist_store();
                        }
                    }
                }
            }
            ws.refresh_gateway_data(cx);

            let msg = i.t("pages.provider_deleted").to_string();
            ws.ui.toast(msg, false);
        }
        ConfirmAction::DeletePrompt { tool, id } => {
            let _ = ws.store.update(|store| {
                let section = store.tool_mut(tool);
                aitoolplus_core::prompt::delete(&mut section.prompts, &id);
            });
            ws.persist_store();
            let msg = i.t("pages.prompt_deleted").to_string();
            ws.ui.toast(msg, false);
        }
        ConfirmAction::DeleteSession { tool, id } => {
            let from_list = ws
                .ui
                .agent_sessions
                .as_ref()
                .filter(|(loaded, _)| *loaded == tool)
                .and_then(|(_, list)| list.iter().find(|s| s.session_id == id).cloned());
            let meta = from_list.or_else(|| {
                aitoolplus_core::session::cached_scan(&ws.paths, tool, 500)
                    .into_iter()
                    .find(|s| s.session_id == id)
            });
            if let Some(meta) = meta {
                let _ = aitoolplus_core::session::delete_session(&meta);
                aitoolplus_core::session::invalidate_cache();
                aitoolplus_core::session_search::forget_indexed_sources(
                    &ws.paths,
                    &[(meta.provider_id.clone(), meta.source_path.clone())],
                );
                ws.ui.agent_session_content_hits.remove(&meta.source_path);
                ws.ui.agent_sessions = None;
                if ws.ui.open_session.as_ref().map(|(t, sid)| *t == tool && sid == &id).unwrap_or(false) {
                    ws.ui.open_session = None;
                }
                let msg = i.t("pages.session_deleted_2").to_string();
                ws.ui.toast(msg, false);
            }
        }
        ConfirmAction::DeleteMcp { id } => {
            let _ = ws.store.update(|store| {
                aitoolplus_core::mcp::delete(&mut store.mcp, &id);
            });
            ws.persist_store();
            let msg = i.t("pages.mcp_server_deleted").to_string();
            ws.ui.toast(msg, false);
        }
        ConfirmAction::DeleteSkill { id } => {
            let mut store = ws.store.store().skills.clone();
            let deleted = aitoolplus_core::skills::delete_skills_by_ids(
                &mut store,
                &ws.paths,
                &[id.clone()],
            );
            if !deleted.is_empty() {
                if ws.ui.selected_skill_id.as_deref() == Some(id.as_str()) {
                    ws.ui.selected_skill_id = None;
                }
                let _ = ws.store.update(|db| db.skills = store);
                ws.persist_store();
                let msg = i.t("pages.skill_deleted").to_string();
                ws.ui.toast(msg, false);
            }
        }
        ConfirmAction::BatchDeleteSkills { ids } => {
            let mut store = ws.store.store().skills.clone();
            let deleted = aitoolplus_core::skills::delete_skills_by_ids(
                &mut store,
                &ws.paths,
                &ids,
            );
            if !deleted.is_empty() {
                if let Some(selected) = ws.ui.selected_skill_id.as_deref() {
                    if ids.iter().any(|id| id == selected) {
                        ws.ui.selected_skill_id = None;
                    }
                }
                let _ = ws.store.update(|db| db.skills = store);
                ws.persist_store();
                let count = deleted.len();
                let msg = i
                    .raw(
                        &format!("已批量删除 {count} 个技能"),
                        &format!("Deleted {count} skills"),
                    )
                    .to_string();
                ws.ui.toast(msg, false);
            } else {
                let msg = i
                    .raw("未找到可删除的技能", "No matching skills to delete")
                    .to_string();
                ws.ui.toast(msg, true);
            }
        }
        ConfirmAction::OverwriteGitSkills {
            cloned,
            selected_subpaths,
        } => {
            crate::pages::skills_page::execute_install_git_candidates(
                ws,
                cloned,
                selected_subpaths,
                true,
                cx,
            );
        }
        ConfirmAction::OverwriteStoreSkill { item } => {
            crate::pages::skills_page::run_install_store_skill(ws, item, true, cx);
        }
        ConfirmAction::OverwriteImportSkillDir { path } => {
            crate::pages::skills_page::run_import_skill_dir(ws, path, true, cx);
        }
        ConfirmAction::OverwriteInstallSkillZip { zip_path } => {
            crate::pages::skills_page::run_install_from_zip(ws, zip_path, true, cx);
        }
        ConfirmAction::DeleteAntigravityAccount { id } => {
            if let Some(mut store) = ws.ui.antigravity_store.clone() {
                if store.remove_account(&id) {
                    let _ = aitoolplus_core::antigravity::save_store(&ws.paths.app_data, &store);
                    ws.ui.antigravity_store = Some(store);
                    if ws.settings.antigravity_locked_cli_account_id.as_deref() == Some(id.as_str()) {
                        ws.settings.antigravity_locked_cli_account_id = None;
                        (ws.callbacks.save_settings)(&ws.settings);
                    }
                    let msg = i.t("pages.account_deleted").to_string();
                    ws.ui.toast(msg, false);
                }
            }
        }
        ConfirmAction::DeleteAntigravitySession { session } => {
            if let Err(err) = aitoolplus_core::antigravity::delete_antigravity_session(&ws.paths.home, &session) {
                ws.ui.toast(err, true);
            } else {
                aitoolplus_core::session::invalidate_cache();
                let meta: aitoolplus_core::session::SessionMeta = session.clone().into();
                aitoolplus_core::session_search::forget_indexed_sources(
                    &ws.paths,
                    &[(meta.provider_id, meta.source_path.clone())],
                );
                ws.ui.antigravity_session_content_hits.remove(&meta.source_path);
                if let Some(ref mut list) = ws.ui.antigravity_sessions {
                    list.retain(|s| s.session_id != session.session_id);
                }
                if ws.ui.antigravity_open_session.as_ref().map(|s| &s.session_id) == Some(&session.session_id) {
                    ws.ui.antigravity_open_session = None;
                }
                if ws.ui.open_session.as_ref().map(|(_, sid)| sid == &session.session_id).unwrap_or(false) {
                    ws.ui.open_session = None;
                }
                ws.ui.agent_sessions = None;
                let msg = i.t("pages.session_deleted").to_string();
                ws.ui.toast(msg, false);
            }
        }
        ConfirmAction::DeleteModelPricing { model_id, display_name } => {
            if let Some(db) = ws.ensure_usage_db() {
                match db.delete_model_pricing(&model_id) {
                    Ok(()) => {
                        let label = if display_name.trim().is_empty() {
                            model_id.as_str()
                        } else {
                            display_name.as_str()
                        };
                        let msg = i.raw(
                            &format!("已删除模型定价：{label}"),
                            &format!("Deleted model pricing: {label}"),
                        ).to_string();
                        ws.ui.toast(msg, false);
                        ws.refresh_usage_data(cx);
                    }
                    Err(e) => {
                        ws.ui.toast(e, true);
                    }
                }
            }
        }
        ConfirmAction::RestoreSkillsToPlain => {
            let mut store = ws.store.store().skills.clone();
            let (restored, errors) = aitoolplus_core::skills::restore_all_to_plain(&mut store, &ws.paths);
            let _ = ws.store.update(|db| db.skills = store);
            ws.persist_store();
            let msg = if errors == 0 {
                i.raw(
                    &format!("已成功将 {restored} 个技能超链还原为独立实体目录"),
                    &format!("Successfully restored {restored} skill junctions to plain directories"),
                ).to_string()
            } else {
                i.raw(
                    &format!("已还原 {restored} 个技能为独立实体目录，{errors} 个失败"),
                    &format!("Restored {restored} skills to plain directories, {errors} failed"),
                ).to_string()
            };
            ws.ui.toast(msg, errors > 0);
        }
    }
    cx.notify();
}

/// Toast notification pinned bottom-right with solid opaque background, left accent border, status icon, auto-dismiss, and close button.
pub fn render_toast(ws: &mut Workspace, cx: &mut Context<Workspace>) -> Option<gpui::AnyElement> {
    let toast = ws.ui.toast.as_ref()?;
    let max_duration = if toast.error {
        std::time::Duration::from_secs(7)
    } else {
        std::time::Duration::from_secs(4)
    };
    let elapsed = toast.created_at.elapsed();
    if elapsed >= max_duration {
        ws.ui.toast = None;
        return None;
    }

    let toast_id = toast.id;
    let remaining = max_duration.saturating_sub(elapsed);
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        cx.background_executor().timer(remaining).await;
        let _ = weak.update(cx, |ws, cx| {
            if let Some(t) = &ws.ui.toast {
                if t.id == toast_id {
                    ws.ui.toast = None;
                    cx.notify();
                }
            }
        });
    })
    .detach();

    let t = &ws.theme;
    let is_error = toast.error;
    let (accent_color, icon_bg, icon_data, default_title) = if is_error {
        (t.danger, t.danger_subtle, crate::icons::ALERT_SVG, ws.i18n.t("pages.operation_failed"))
    } else {
        (t.success, t.success_subtle, crate::icons::CHECK_SVG, ws.i18n.t("pages.success"))
    };

    Some(
        div()
            .id("toast-container")
            .occlude()
            .absolute()
            .right(px(20.0))
            .min_w(px(320.0))
            .max_w(px(520.0))
            .rounded(px(12.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(t.card_border_hover)
            .shadow_xl()
            .px(px(14.0))
            .py(px(12.0))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(10.0))
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(|_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .flex_none()
                    .size(px(24.0))
                    .rounded_full()
                    .bg(icon_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::icons::svg_icon(icon_data, px(13.5), accent_color)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if is_error { accent_color } else { t.text_primary })
                            .child(default_title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_secondary)
                            .line_height(px(18.0))
                            .child(toast.message.clone()),
                    ),
            )
            .child(
                div()
                    .id("toast-close-btn")
                    .flex_none()
                    .cursor_pointer()
                    .p(px(2.0))
                    .rounded(px(4.0))
                    .text_color(t.text_muted)
                    .hover(|s| s.bg(t.hover_overlay).text_color(t.text_primary))
                    .on_click(cx.listener(|ws, _, _, cx| {
                        ws.ui.toast = None;
                        cx.notify();
                    }))
                    .child(crate::icons::svg_icon(crate::icons::X_SVG, px(14.0), t.text_muted)),
            )
            .with_animation(
                gpui::ElementId::NamedInteger("toast-enter".into(), toast_id),
                gpui::Animation::new(crate::motion::TOAST_ENTER)
                    .with_easing(crate::motion::ease_out_cubic),
                |el, delta| el.bottom(px(4.0 + 16.0 * delta)).opacity(delta),
            )
            .into_any_element(),
    )
}

pub fn workspace_search_placeholder() -> &'static str {
    "搜索会话标题、目录或消息正文（支持 URL / 关键词）…"
}

/// Page content router.
pub fn render_page(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    match ws.page {
        Page::Tool(tool) => tool_page::render_tool_page(tool, ws, cx),
        Page::Mcp => mcp_page::render_mcp_page(ws, cx),
        Page::Skills => skills_page::render_skills_page(ws, cx),
        Page::Usage => usage_page::render_usage_page(ws, cx),
        Page::Antigravity => antigravity_page::render_antigravity_page(ws, cx),
        Page::Gateway => gateway_page::render_gateway_page(ws, cx),
        Page::Apps => local_env_page::local_env_tab(ws, cx),
        Page::Settings => settings_page::render_settings_page(ws, cx),
    }
}

#[cfg(target_os = "windows")]
fn normalize_path_for_shell(path: &std::path::Path) -> std::path::PathBuf {
    let raw = path.to_string_lossy();
    let trimmed = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.into_owned()
    };
    std::path::PathBuf::from(trimmed.replace('/', "\\"))
}

#[cfg(not(target_os = "windows"))]
fn normalize_path_for_shell(path: &std::path::Path) -> std::path::PathBuf {
    path.to_path_buf()
}

#[cfg(target_os = "windows")]
struct ComStaGuard {
    initialized: bool,
}

#[cfg(target_os = "windows")]
impl ComStaGuard {
    fn enter() -> Self {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
        };
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

fn spawn_file_manager_worker(task: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name("open-file-manager".to_string())
        .spawn(move || {
            if let Err(err) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task)) {
                tracing::error!("打开文件管理器后台线程异常: {:?}", err);
            }
        });
}

/// 打开目录（若目录不存在则先在后台尝试创建），避免在 GPUI UI 线程同步调用 Shell API 导致消息重入崩溃
pub fn open_dir_ensuring_exists(path: impl AsRef<std::path::Path>) {
    let p = path.as_ref().to_path_buf();
    spawn_file_manager_worker(move || {
        if let Err(err) = std::fs::create_dir_all(&p) {
            tracing::warn!("创建目录失败: path={} err={}", p.display(), err);
        }
        open_path_in_default_manager_blocking(&p);
    });
}

/// 打开路径（文件夹或文件所在目录）：在独立后台线程调用系统默认文件管理器（支持 Directory Opus、Total Commander、系统默认资源管理器等）
pub fn open_path_in_default_manager(path: impl AsRef<std::path::Path>) {
    let p = path.as_ref().to_path_buf();
    spawn_file_manager_worker(move || {
        open_path_in_default_manager_blocking(&p);
    });
}

fn open_path_in_default_manager_blocking(path: &std::path::Path) {
    let normalized = normalize_path_for_shell(path);
    if !normalized.exists() {
        tracing::warn!("无法打开不存在的路径: {}", normalized.display());
        return;
    }

    #[cfg(target_os = "windows")]
    let _com = ComStaGuard::enter();

    if normalized.is_dir() {
        if let Err(err) = opener::open(&normalized) {
            tracing::warn!(
                "默认方式打开目录失败，尝试资源管理器: path={} err={}",
                normalized.display(),
                err
            );
            #[cfg(target_os = "windows")]
            if let Err(spawn_err) = std::process::Command::new("explorer").arg(&normalized).spawn()
            {
                tracing::warn!(
                    "explorer 打开目录失败: path={} err={}",
                    normalized.display(),
                    spawn_err
                );
            }
        }
        return;
    }

    #[cfg(target_os = "windows")]
    {
        // opener::reveal 在 Windows 上使用 MTA + SHOpenFolderAndSelectItems 并 .join().expect()，
        // 遇到第三方壳扩展/特定环境容易崩溃；改用独立进程 explorer /select,，失败再回退打开父目录
        if let Err(err) = std::process::Command::new("explorer")
            .arg("/select,")
            .arg(&normalized)
            .spawn()
        {
            tracing::warn!(
                "explorer /select, 定位文件失败，回退打开父目录: path={} err={}",
                normalized.display(),
                err
            );
            if let Some(parent) = normalized.parent() {
                let _ = opener::open(parent);
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Err(err) = opener::reveal(&normalized) {
            tracing::warn!(
                "默认方式定位文件失败，回退打开父目录: path={} err={}",
                normalized.display(),
                err
            );
            if let Some(parent) = normalized.parent() {
                let _ = opener::open(parent);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_path_for_shell() {
        #[cfg(target_os = "windows")]
        {
            assert_eq!(
                normalize_path_for_shell(std::path::Path::new(r"\\?\C:\Users\demo/.agents\skills")),
                std::path::PathBuf::from(r"C:\Users\demo\.agents\skills")
            );
            assert_eq!(
                normalize_path_for_shell(std::path::Path::new(r"\\?\UNC\server\share\skills")),
                std::path::PathBuf::from(r"\\server\share\skills")
            );
            assert_eq!(
                normalize_path_for_shell(std::path::Path::new(r"D:/foo/bar")),
                std::path::PathBuf::from(r"D:\foo\bar")
            );
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert_eq!(
                normalize_path_for_shell(std::path::Path::new("/tmp/skills")),
                std::path::PathBuf::from("/tmp/skills")
            );
        }
    }

    #[test]
    fn test_confirm_state_clone() {
        let confirm = ConfirmState {
            title: "Delete Provider".into(),
            message: "Are you sure?".into(),
            action: ConfirmAction::DeleteProvider {
                tool: ToolId::ClaudeCode,
                id: "prov-1".into(),
            },
        };

        // Ensure ConfirmState derives Clone properly
        let cloned = confirm.clone();
        assert_eq!(cloned.title, confirm.title);
        assert_eq!(cloned.message, confirm.message);
        match cloned.action {
            ConfirmAction::DeleteProvider { tool, id } => {
                assert_eq!(tool, ToolId::ClaudeCode);
                assert_eq!(id, "prov-1");
            }
            _ => panic!("unexpected action"),
        }
    }

    #[test]
    fn test_codex_unify_dialog_state_clone() {
        let enable = CodexUnifyDialogState::Enable {
            migrate_existing: true,
            busy: false,
        };
        let cloned_enable = enable.clone();
        match cloned_enable {
            CodexUnifyDialogState::Enable {
                migrate_existing,
                busy,
            } => {
                assert!(migrate_existing);
                assert!(!busy);
            }
            _ => panic!("unexpected state"),
        }

        let disable = CodexUnifyDialogState::Disable {
            has_backup: true,
            restore_backup: false,
            busy: true,
        };
        let cloned_disable = disable.clone();
        match cloned_disable {
            CodexUnifyDialogState::Disable {
                has_backup,
                restore_backup,
                busy,
            } => {
                assert!(has_backup);
                assert!(!restore_backup);
                assert!(busy);
            }
            _ => panic!("unexpected state"),
        }
    }

    #[test]
    fn test_failover_reorder_math_and_p0_reassignment() {
        // Case 1: Dragging P0 (0) downwards to P1 (1)
        let candidates = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        let from_pos = 0;
        let to_pos = 1;
        let mut ordered_ids = candidates.clone();
        let item = ordered_ids.remove(from_pos);
        let insert_idx = to_pos.min(ordered_ids.len());
        ordered_ids.insert(insert_idx, item);

        assert_eq!(ordered_ids, vec!["B", "A", "C"]);
        let new_p0_id = &ordered_ids[0];
        assert_eq!(new_p0_id, "B");
        let p0_changed = candidates.first() != Some(new_p0_id);
        assert!(p0_changed, "P0 should change from A to B");

        // Case 2: Dragging P2 (2) upwards to P0 (0)
        let from_pos = 2;
        let to_pos = 0;
        let mut ordered_ids = candidates.clone();
        let item = ordered_ids.remove(from_pos);
        let insert_idx = to_pos.min(ordered_ids.len());
        ordered_ids.insert(insert_idx, item);

        assert_eq!(ordered_ids, vec!["C", "A", "B"]);
        let new_p0_id = &ordered_ids[0];
        assert_eq!(new_p0_id, "C");
        let p0_changed = candidates.first() != Some(new_p0_id);
        assert!(p0_changed, "P0 should change from A to C");

        // Case 3: Dragging P1 (1) to P2 (2) - non-P0 reorder
        let from_pos = 1;
        let to_pos = 2;
        let mut ordered_ids = candidates.clone();
        let item = ordered_ids.remove(from_pos);
        let insert_idx = to_pos.min(ordered_ids.len());
        ordered_ids.insert(insert_idx, item);

        assert_eq!(ordered_ids, vec!["A", "C", "B"]);
        let new_p0_id = &ordered_ids[0];
        assert_eq!(new_p0_id, "A");
        let p0_changed = candidates.first() != Some(new_p0_id);
        assert!(!p0_changed, "P0 should not change when reordering backups");
    }

    #[test]
    fn test_usage_page_key_and_i18n_term() {
        assert_eq!(Page::Usage.key(), "usage");
        let zh = crate::i18n::I18n::new(aitoolplus_core::settings::Language::Zh);
        let en = crate::i18n::I18n::new(aitoolplus_core::settings::Language::En);
        assert_eq!(zh.t("layout.usage"), "用量统计");
        assert_eq!(en.t("layout.usage"), "Usage");
    }
}

//! Unified plugin manager types mirroring `cc-switch` v4 across 7 plugin-capable agents.

use serde::{Deserialize, Serialize};

use crate::tools::ToolId;

/// Agents that support native plugins/packages via CLI or online marketplace catalogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginApp {
    Claude,
    Codex,
    Grok,
    Antigravity,
    Mcode,
    OpenClaw,
    Pi,
}

impl PluginApp {
    pub const ALL: &'static [PluginApp] = &[
        PluginApp::Claude,
        PluginApp::Codex,
        PluginApp::Grok,
        PluginApp::Antigravity,
        PluginApp::Mcode,
        PluginApp::OpenClaw,
        PluginApp::Pi,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            PluginApp::Claude => "claude",
            PluginApp::Codex => "codex",
            PluginApp::Grok => "grok",
            PluginApp::Antigravity => "antigravity",
            PluginApp::Mcode => "mcode",
            PluginApp::OpenClaw => "openclaw",
            PluginApp::Pi => "pi",
        }
    }

    pub fn from_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude_code" => Some(PluginApp::Claude),
            "codex" => Some(PluginApp::Codex),
            "grok" | "grokbuild" => Some(PluginApp::Grok),
            "antigravity" | "agy" => Some(PluginApp::Antigravity),
            "mcode" => Some(PluginApp::Mcode),
            "openclaw" => Some(PluginApp::OpenClaw),
            "pi" => Some(PluginApp::Pi),
            _ => None,
        }
    }

    pub const fn cli_name(self) -> &'static str {
        match self {
            PluginApp::Claude => "claude",
            PluginApp::Codex => "codex",
            PluginApp::Grok => "grok",
            PluginApp::Antigravity => "agy",
            PluginApp::Mcode => "mcode",
            PluginApp::OpenClaw => "openclaw",
            PluginApp::Pi => "pi",
        }
    }

    pub const fn visible_key(self) -> &'static str {
        match self {
            PluginApp::Claude => "claude_code",
            PluginApp::Codex => "codex",
            PluginApp::Grok => "grok",
            PluginApp::Antigravity => "antigravity",
            PluginApp::Mcode => "mcode",
            PluginApp::OpenClaw => "openclaw",
            PluginApp::Pi => "pi",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            PluginApp::Claude => "Claude Code",
            PluginApp::Codex => "Codex",
            PluginApp::Grok => "Grok Build",
            PluginApp::Antigravity => "Antigravity",
            PluginApp::Mcode => "MiniMax Code",
            PluginApp::OpenClaw => "OpenClaw",
            PluginApp::Pi => "Pi",
        }
    }

    pub const fn tool_id(self) -> Option<ToolId> {
        match self {
            PluginApp::Claude => Some(ToolId::ClaudeCode),
            PluginApp::Codex => Some(ToolId::Codex),
            PluginApp::Grok => Some(ToolId::Grok),
            PluginApp::Antigravity => None,
            PluginApp::Mcode => Some(ToolId::Mcode),
            PluginApp::OpenClaw => Some(ToolId::OpenClaw),
            PluginApp::Pi => Some(ToolId::Pi),
        }
    }

    pub const fn from_tool_id(tool: ToolId) -> Option<Self> {
        match tool {
            ToolId::ClaudeCode => Some(PluginApp::Claude),
            ToolId::Codex => Some(PluginApp::Codex),
            ToolId::Grok => Some(PluginApp::Grok),
            ToolId::Mcode => Some(PluginApp::Mcode),
            ToolId::OpenClaw => Some(PluginApp::OpenClaw),
            ToolId::Pi => Some(PluginApp::Pi),
            _ => None,
        }
    }

    pub const fn features(self) -> PluginAppFeatures {
        match self {
            PluginApp::Claude => PluginAppFeatures {
                marketplaces: true,
                refresh: true,
                update: true,
                confirm_install: false,
                gateway_restart: false,
            },
            PluginApp::Codex => PluginAppFeatures {
                marketplaces: true,
                refresh: true,
                update: true,
                confirm_install: false,
                gateway_restart: false,
            },
            PluginApp::Grok => PluginAppFeatures {
                marketplaces: true,
                refresh: true,
                update: true,
                confirm_install: true,
                gateway_restart: false,
            },
            PluginApp::Antigravity => PluginAppFeatures {
                marketplaces: false,
                refresh: true,
                update: true,
                confirm_install: false,
                gateway_restart: false,
            },
            PluginApp::Mcode => PluginAppFeatures {
                marketplaces: false,
                refresh: false,
                update: false,
                confirm_install: false,
                gateway_restart: false,
            },
            PluginApp::OpenClaw => PluginAppFeatures {
                marketplaces: false,
                refresh: true,
                update: true,
                confirm_install: true,
                gateway_restart: true,
            },
            PluginApp::Pi => PluginAppFeatures {
                marketplaces: false,
                refresh: true,
                update: true,
                confirm_install: true,
                gateway_restart: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginAppFeatures {
    pub marketplaces: bool,
    pub refresh: bool,
    pub update: bool,
    pub confirm_install: bool,
    pub gateway_restart: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub marketplace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    #[serde(default = "default_true")]
    pub manageable: bool,
    #[serde(default = "default_true")]
    pub removable: bool,
    #[serde(default = "default_true")]
    pub installable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

fn default_true() -> bool {
    true
}

impl PluginEntry {
    pub fn label(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.name)
    }

    pub fn row_key(&self) -> String {
        format!(
            "{}::{}::{}",
            self.id,
            self.scope.as_deref().unwrap_or(""),
            self.project_path.as_deref().unwrap_or("")
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketplace {
    pub name: String,
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default = "default_true")]
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginActionOutcome {
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub needs_configuration: bool,
}

impl PluginActionOutcome {
    pub fn changed() -> Self {
        Self {
            changed: true,
            message: None,
            needs_configuration: false,
        }
    }

    pub fn unchanged() -> Self {
        Self {
            changed: false,
            message: None,
            needs_configuration: false,
        }
    }
}

/// Canonical error tokens mapped to friendly localized UI messages.
pub const ERR_CLI_NOT_INSTALLED: &str = "PLUGIN_CLI_NOT_INSTALLED";
pub const ERR_NEEDS_TERMINAL_CONFIRM: &str = "PLUGIN_NEEDS_TERMINAL_CONFIRM";
pub const ERR_AUTH_REQUIRED: &str = "PLUGIN_AUTH_REQUIRED";
pub const ERR_IN_USE: &str = "PLUGIN_IN_USE";
pub const ERR_UPDATE_NEEDS_REINSTALL: &str = "PLUGIN_UPDATE_NEEDS_REINSTALL";
pub const ERR_UPDATE_UNSUPPORTED_SOURCE: &str = "PLUGIN_UPDATE_UNSUPPORTED_SOURCE";

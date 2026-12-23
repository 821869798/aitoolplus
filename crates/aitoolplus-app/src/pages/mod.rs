pub mod antigravity_page;
pub mod gateway_page;
pub mod local_env_page;
pub mod mcp_page;
pub mod plugins_page;
pub mod session_detail;
pub mod settings_page;
pub mod skills_page;
pub mod tool_page;
pub mod usage_page;

use nsh_core::prelude::*;

use crate::store::{AppStore, Page};

pub fn render_page(app: AppStore, page: Page) -> View {
    match page {
        Page::Tool(tool) => tool_page::render_tool_page(app, tool),
        Page::Apps => local_env_page::render_local_env_page(app),
        Page::Settings => settings_page::render_settings_page(app),
        Page::Antigravity => antigravity_page::render_antigravity_page(app),
        Page::Gateway => gateway_page::render_gateway_page(app),
        Page::Mcp => mcp_page::render_mcp_page(app),
        Page::Skills => skills_page::render_skills_page(app),
        Page::Usage => usage_page::render_usage_page(app),
    }
}

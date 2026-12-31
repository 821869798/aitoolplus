use serde_json::{Value, json};

pub(super) struct CapDef {
    pub(super) name: &'static str,
    pub(super) category: &'static str,
    pub(super) summary: &'static str,
    pub(super) mutating: bool,
    pub(super) dangerous: bool,
    pub(super) tags: &'static [&'static str],
    pub(super) keywords: &'static str,
    pub(super) parameters: fn() -> Value,
    pub(super) examples: fn() -> Value,
}

pub(super) fn capabilities() -> &'static [CapDef] {
    static CAPS: &[CapDef] = &[
        // --- System / Settings / Local Env ---
        CapDef {
            name: "get_status",
            category: "system",
            summary: "读取 AI ToolPlus 当前页面、窗口显隐、各工具供应商数、本地网关、Antigravity 与用量概况。",
            mutating: false,
            dangerous: false,
            tags: &["status", "overview", "system"],
            keywords: "状态 概览 页面 统计 status overview system health",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "navigate_ui",
            category: "system",
            summary: "切换 AI ToolPlus 当前主页面、工具页签、设置页签或显示主窗口并同步 UI。",
            mutating: true,
            dangerous: false,
            tags: &["ui", "navigate", "page", "tab"],
            keywords: "切换 导航 页面 设置 窗口 navigate ui page tab settings window",
            parameters: || json!({
                "page": "claude_code | claude_desktop | codex | opencode | openclaw | pi | mcode | grok | kimi | hermes | dsh | antigravity | gateway | mcp | skills | usage | apps | settings (可选)",
                "tool_tab": "providers | prompts | runtime | extensions | common | plugins | marketplace | addons | sessions (可选)",
                "settings_tab": "general | data_import | backup | advanced | ai_agent | about | local_env (可选)",
                "show_window": "boolean (可选，true 显示主窗口)"
            }),
            examples: || json!([{ "page": "gateway" }, { "page": "settings", "settings_tab": "ai_agent" }]),
        },
        CapDef {
            name: "get_settings",
            category: "settings",
            summary: "读取 AI ToolPlus 常用应用偏好设置（外观、语言、托盘、自动刷新与代理配置，敏感字段自动脱敏）。",
            mutating: false,
            dangerous: false,
            tags: &["settings", "preferences"],
            keywords: "设置 偏好 主题 语言 托盘 settings preferences theme language",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "update_settings",
            category: "settings",
            summary: "更新应用偏好（主题、语言、最小化托盘、静默启动、侧边栏可见工具、网络代理、用量币种与汇率、自动刷新/扫描）。",
            mutating: true,
            dangerous: false,
            tags: &["settings", "update", "theme", "language", "proxy", "currency"],
            keywords: "修改 更新 设置 主题 语言 托盘 代理 可见工具 币种 汇率 自动刷新 update settings theme language tray proxy visible tools currency",
            parameters: || json!({
                "theme_mode": "system | light | dark (可选)",
                "language": "system | zh | en (可选)",
                "minimize_to_tray_on_close": "boolean (可选)",
                "start_minimized": "boolean (可选)",
                "visible_tools": "string[] (可选，至少保留 1 个有效工具 key)",
                "proxy_mode": "direct | system | custom (可选)",
                "proxy_type": "direct | system | http | https | socks5 | socks4 (可选)",
                "proxy_host": "string (可选)",
                "proxy_port": "string (可选)",
                "proxy_url": "string (可选)",
                "usage_currency": "string (可选，如 USD / CNY)",
                "usage_rate_source": "auto | manual (可选)",
                "usage_manual_rates": "object (可选，如 { \"CNY\": 7.25 })",
                "antigravity_auto_refresh": "boolean (可选)",
                "antigravity_refresh_interval_minutes": "integer (可选，1..1440)",
                "antigravity_mask_email": "boolean (可选)",
                "usage_auto_scan_sessions": "boolean (可选)",
                "usage_refresh_interval_secs": "integer (可选，0 或 10..3600)"
            }),
            examples: || json!([{ "theme_mode": "dark", "visible_tools": ["claude_code", "codex"], "usage_currency": "CNY" }]),
        },
        CapDef {
            name: "check_app_updates",
            category: "system",
            summary: "触发检查 AI ToolPlus 应用新版本更新（不自动下载或安装）。",
            mutating: false,
            dangerous: false,
            tags: &["system", "update", "version"],
            keywords: "检查 更新 新版本 升级 check app update version",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "list_local_env",
            category: "system",
            summary: "检测本机各 AI CLI 工具安装状态、版本号与安装路径。",
            mutating: false,
            dangerous: false,
            tags: &["env", "cli", "install"],
            keywords: "本地 环境 检测 cli 安装 版本 local env detect tools",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        // --- Providers (11 tools) ---
        CapDef {
            name: "list_providers",
            category: "provider",
            summary: "列出指定工具（或全部 11 款工具）的供应商配置，敏感凭证字段严格脱敏。",
            mutating: false,
            dangerous: false,
            tags: &["provider", "list"],
            keywords: "供应商 列表 模型 配置 provider list models",
            parameters: || json!({
                "tool": "string (可选，工具 key，如 claude_code / codex / opencode；省略则返回全部)"
            }),
            examples: || json!([{ "tool": "codex" }]),
        },
        CapDef {
            name: "apply_provider",
            category: "provider",
            summary: "切换并应用指定工具的供应商（同步写入客户端真实配置并刷新界面）。",
            mutating: true,
            dangerous: false,
            tags: &["provider", "switch", "apply"],
            keywords: "切换 启用 应用 供应商 switch apply provider",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "provider_id": "string (与 name 二选一)",
                "name": "string (与 provider_id 二选一，按名称匹配)"
            }),
            examples: || json!([{ "tool": "claude_code", "name": "Official" }]),
        },
        CapDef {
            name: "create_provider",
            category: "provider",
            summary: "为指定工具创建新的供应商配置（支持传入 settings JSON 与新 API Key）。",
            mutating: true,
            dangerous: false,
            tags: &["provider", "create"],
            keywords: "新增 创建 添加 供应商 create add provider",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "name": "string (必填，供应商名称)",
                "category": "string (可选，默认 custom)",
                "settings": "object (可选，工具对应的配置 JSON 对象)",
                "notes": "string (可选)",
                "apply": "boolean (可选，创建后是否立即应用)"
            }),
            examples: || json!([{ "tool": "codex", "name": "My Relay", "category": "custom", "settings": {} }]),
        },
        CapDef {
            name: "update_provider",
            category: "provider",
            summary: "修改指定工具下已有供应商的名称、分类、备注、禁用状态或配置 JSON。",
            mutating: true,
            dangerous: false,
            tags: &["provider", "update"],
            keywords: "修改 编辑 更新 禁用 启用 供应商 update edit provider disable",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "provider_id": "string (与 name 二选一)",
                "name": "string (与 provider_id 二选一，用于匹配目标)",
                "new_name": "string (可选)",
                "category": "string (可选)",
                "notes": "string (可选)",
                "is_disabled": "boolean (可选)",
                "settings": "object (可选，合并或替换配置 JSON)"
            }),
            examples: || json!([{ "tool": "codex", "name": "My Relay", "is_disabled": true }]),
        },
        CapDef {
            name: "delete_provider",
            category: "provider",
            summary: "删除指定工具下的供应商记录（不可撤销，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["provider", "delete"],
            keywords: "删除 移除 供应商 delete remove provider",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "provider_id": "string (与 name 二选一)",
                "name": "string (与 provider_id 二选一)"
            }),
            examples: || json!([{ "tool": "codex", "name": "My Relay" }]),
        },
        CapDef {
            name: "test_provider",
            category: "provider",
            summary: "对指定工具下的供应商执行轻量 HTTP 连通性探测。",
            mutating: false,
            dangerous: false,
            tags: &["provider", "test", "connectivity"],
            keywords: "测试 探测 连通性 延迟 供应商 test probe connectivity provider",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "provider_id": "string (与 name 二选一)",
                "name": "string (与 provider_id 二选一)"
            }),
            examples: || json!([{ "tool": "claude_code", "name": "My Relay" }]),
        },
        // --- Prompts ---
        CapDef {
            name: "list_prompts",
            category: "prompt",
            summary: "列出指定工具的系统提示词预设及当前启用状态。",
            mutating: false,
            dangerous: false,
            tags: &["prompt", "list"],
            keywords: "提示词 预设 列表 prompt list system",
            parameters: || json!({
                "tool": "string (必填，工具 key)"
            }),
            examples: || json!([{ "tool": "claude_code" }]),
        },
        CapDef {
            name: "apply_prompt",
            category: "prompt",
            summary: "应用指定工具的提示词预设（或传 unapply=true 取消全部应用）。",
            mutating: true,
            dangerous: false,
            tags: &["prompt", "apply"],
            keywords: "切换 应用 启用 提示词 apply prompt",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "prompt_id": "string (与 name 二选一)",
                "name": "string (与 prompt_id 二选一)",
                "unapply": "boolean (可选，true 时取消全部启用)"
            }),
            examples: || json!([{ "tool": "claude_code", "name": "Rust Expert" }]),
        },
        CapDef {
            name: "save_prompt",
            category: "prompt",
            summary: "新增或更新指定工具的系统提示词预设。",
            mutating: true,
            dangerous: false,
            tags: &["prompt", "create", "update"],
            keywords: "新增 保存 修改 提示词 save create update prompt",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "prompt_id": "string (可选，传入则更新)",
                "name": "string (必填，名称)",
                "content": "string (必填，Markdown 正文)",
                "description": "string (可选)"
            }),
            examples: || json!([{ "tool": "claude_code", "name": "Concise", "content": "Reply concisely." }]),
        },
        CapDef {
            name: "delete_prompt",
            category: "prompt",
            summary: "删除指定工具下的提示词预设（不可撤销，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["prompt", "delete"],
            keywords: "删除 移除 提示词 delete prompt",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "prompt_id": "string (与 name 二选一)",
                "name": "string (与 prompt_id 二选一)"
            }),
            examples: || json!([{ "tool": "claude_code", "name": "Concise" }]),
        },
        // --- MCP ---
        CapDef {
            name: "list_mcp_servers",
            category: "mcp",
            summary: "列出全部托管的 MCP 服务器及其各工具启用状态（环境变量中的敏感值自动脱敏）。",
            mutating: false,
            dangerous: false,
            tags: &["mcp", "list"],
            keywords: "mcp 服务器 列表 list servers",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "save_mcp_server",
            category: "mcp",
            summary: "新增或更新一个 MCP 服务器配置并同步到已启用工具。",
            mutating: true,
            dangerous: false,
            tags: &["mcp", "save", "create", "update"],
            keywords: "新增 保存 修改 mcp 服务器 save create update mcp",
            parameters: || json!({
                "server_id": "string (可选，传入则更新)",
                "name": "string (必填，显示名称)",
                "server_type": "stdio | sse | http (可选，默认 stdio)",
                "config": "object (必填，command/args/env 或 url/headers JSON)",
                "enabled": "boolean (可选，默认 true)",
                "tools": "string[] (可选，启用的工具 key 列表)"
            }),
            examples: || json!([{ "name": "fetch", "server_type": "stdio", "config": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-fetch"] } }]),
        },
        CapDef {
            name: "toggle_mcp_server",
            category: "mcp",
            summary: "切换 MCP 服务器的全局托管开关，或切换其对某款工具的同步绑定。",
            mutating: true,
            dangerous: false,
            tags: &["mcp", "toggle", "enable", "disable"],
            keywords: "开关 启用 禁用 同步 mcp toggle enable disable",
            parameters: || json!({
                "server_id": "string (与 name 二选一)",
                "name": "string (与 server_id 二选一)",
                "tool": "string (可选，传入则切换该工具绑定)",
                "enabled": "boolean (可选，无 tool 时设置全局托管开关)"
            }),
            examples: || json!([{ "name": "fetch", "tool": "claude_code" }]),
        },
        CapDef {
            name: "delete_mcp_server",
            category: "mcp",
            summary: "删除 MCP 服务器并从各工具配置移除（不可撤销，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["mcp", "delete"],
            keywords: "删除 移除 mcp 服务器 delete remove mcp",
            parameters: || json!({
                "server_id": "string (与 name 二选一)",
                "name": "string (与 server_id 二选一)"
            }),
            examples: || json!([{ "name": "fetch" }]),
        },
        // --- Skills ---
        CapDef {
            name: "list_skills",
            category: "skill",
            summary: "列出已安装的 Skills 技能及其来源、标签和各工具启用状态。",
            mutating: false,
            dangerous: false,
            tags: &["skill", "list"],
            keywords: "skill 技能 列表 list skills",
            parameters: || json!({
                "query": "string (可选，按名称/描述/标签筛选)"
            }),
            examples: || json!([{ "query": "rust" }]),
        },
        CapDef {
            name: "sync_skills",
            category: "skill",
            summary: "重新扫描本地 Skills 目录并同步到已启用工具（可选 import_existing 导入各工具未纳管的现有技能）。",
            mutating: true,
            dangerous: false,
            tags: &["skill", "sync", "scan", "import"],
            keywords: "扫描 同步 刷新 导入 skill 技能 sync scan import skills",
            parameters: || json!({
                "import_existing": "boolean (可选，true 时同时扫描导入各工具目录下的现有技能)"
            }),
            examples: || json!([{ "import_existing": true }]),
        },
        CapDef {
            name: "toggle_skill_tool",
            category: "skill",
            summary: "切换指定 Skill 对某个工具的同步启用状态或全局管理开关。",
            mutating: true,
            dangerous: false,
            tags: &["skill", "toggle"],
            keywords: "开关 启用 禁用 skill 技能 工具 toggle skill",
            parameters: || json!({
                "skill_id": "string (与 name 二选一)",
                "name": "string (与 skill_id 二选一)",
                "tool": "string (可选，传入则切换该工具绑定)",
                "enabled": "boolean (可选，无 tool 时设置全局开关)"
            }),
            examples: || json!([{ "name": "my-skill", "tool": "codex" }]),
        },
        CapDef {
            name: "install_skill_git",
            category: "skill",
            summary: "从 Git 仓库 URL 安装 Skill 到托管目录并更新界面列表。",
            mutating: true,
            dangerous: false,
            tags: &["skill", "install", "git"],
            keywords: "安装 git 仓库 skill 技能 install skill git",
            parameters: || json!({
                "git_url": "string (必填，GitHub/Git 仓库 URL)"
            }),
            examples: || json!([{ "git_url": "https://github.com/owner/repo" }]),
        },
        CapDef {
            name: "delete_skill",
            category: "skill",
            summary: "删除指定 Skill 并移除其在各工具中的链接（不可撤销，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["skill", "delete"],
            keywords: "删除 卸载 移除 skill 技能 delete uninstall skill",
            parameters: || json!({
                "skill_id": "string (与 name 二选一)",
                "name": "string (与 skill_id 二选一)"
            }),
            examples: || json!([{ "name": "my-skill" }]),
        },
        // --- Local Gateway ---
        CapDef {
            name: "get_gateway_status",
            category: "gateway",
            summary: "查询本地路由网关运行状态、监听端口、故障转移设置与 Claude/Codex 接管状态。",
            mutating: false,
            dangerous: false,
            tags: &["gateway", "proxy", "status"],
            keywords: "网关 路由 代理 状态 接管 gateway proxy status takeover",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "set_gateway_state",
            category: "gateway",
            summary: "启动或停止本地路由网关，或更新端口、故障转移开关、重试状态码、请求日志开关及故障转移优先级。",
            mutating: true,
            dangerous: false,
            tags: &["gateway", "start", "stop", "failover"],
            keywords: "启动 停止 开启 关闭 网关 路由 故障转移 优先级 状态码 日志 start stop gateway failover retryable",
            parameters: || json!({
                "running": "boolean (可选，true 启动 / false 停止)",
                "port": "integer (可选，1024..65535)",
                "failover_enabled": "boolean (可选)",
                "retryable_status_codes": "string (可选，如 \"429,500-504\")",
                "request_log_enabled": "boolean (可选)",
                "failover_priorities": "object (可选，如 { \"claude\": [\"id1\"], \"codex\": [\"id2\"] })"
            }),
            examples: || json!([{ "running": true, "failover_enabled": true }]),
        },
        CapDef {
            name: "set_gateway_primary",
            category: "gateway",
            summary: "指定 Claude Code / Codex 本地网关接管模式的主供应商。",
            mutating: true,
            dangerous: false,
            tags: &["gateway", "primary", "provider"],
            keywords: "主站点 主供应商 接管 网关 gateway primary provider",
            parameters: || json!({
                "cli": "claude | codex (必填)",
                "provider_id": "string (必填)"
            }),
            examples: || json!([{ "cli": "claude", "provider_id": "..." }]),
        },
        CapDef {
            name: "set_cli_takeover",
            category: "gateway",
            summary: "开启或关闭 Claude Code / Codex 的本地网关接管模式（会修改 CLI 配置，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["gateway", "takeover", "cli"],
            keywords: "接管 恢复 直连 路由 claude codex cli takeover restore gateway",
            parameters: || json!({
                "cli": "claude | codex (必填)",
                "enabled": "boolean (必填，true 接管 / false 恢复直连)"
            }),
            examples: || json!([{ "cli": "codex", "enabled": false }]),
        },
        CapDef {
            name: "list_gateway_requests",
            category: "gateway",
            summary: "读取本地路由网关近期请求审计日志摘要。",
            mutating: false,
            dangerous: false,
            tags: &["gateway", "logs", "requests"],
            keywords: "网关 请求 日志 审计 gateway logs requests audit",
            parameters: || json!({
                "limit": "integer (可选，1..200，默认 50)"
            }),
            examples: || json!([{ "limit": 20 }]),
        },
        // --- Antigravity ---
        CapDef {
            name: "list_antigravity_accounts",
            category: "antigravity",
            summary: "列出 Antigravity 多账号列表、当前激活客户端（APP/IDE/CLI）与配额摘要（Token 严格脱敏）。",
            mutating: false,
            dangerous: false,
            tags: &["antigravity", "account", "quota", "list"],
            keywords: "antigravity 账号 配额 列表 额度 account quota list",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "refresh_antigravity_quotas",
            category: "antigravity",
            summary: "刷新单个或全部 Antigravity 账号的实时配额。",
            mutating: true,
            dangerous: false,
            tags: &["antigravity", "quota", "refresh"],
            keywords: "刷新 配额 antigravity refresh quota",
            parameters: || json!({
                "account_id": "string (可选，省略则刷新全部账号)"
            }),
            examples: || json!([{}]),
        },
        CapDef {
            name: "switch_antigravity_account",
            category: "antigravity",
            summary: "切换 Antigravity 账号到指定目标客户端（classic=APP / ide=IDE / agy=CLI）。",
            mutating: true,
            dangerous: false,
            tags: &["antigravity", "switch", "account"],
            keywords: "切换 账号 antigravity app ide cli switch account",
            parameters: || json!({
                "account_id": "string (与 email 二选一)",
                "email": "string (与 account_id 二选一)",
                "target": "classic | ide | agy (必填)"
            }),
            examples: || json!([{ "email": "user@gmail.com", "target": "agy" }]),
        },
        CapDef {
            name: "toggle_antigravity_account",
            category: "antigravity",
            summary: "启用或禁用指定 Antigravity 账号。",
            mutating: true,
            dangerous: false,
            tags: &["antigravity", "toggle", "disable"],
            keywords: "启用 禁用 账号 antigravity toggle enable disable account",
            parameters: || json!({
                "account_id": "string (与 email 二选一)",
                "email": "string (与 account_id 二选一)"
            }),
            examples: || json!([{ "email": "user@gmail.com" }]),
        },
        // --- Usage Analytics ---
        CapDef {
            name: "get_usage_summary",
            category: "usage",
            summary: "查询用量统计汇总（总费用、请求数、真实 Tokens、缓存命中率）。",
            mutating: false,
            dangerous: false,
            tags: &["usage", "summary", "cost"],
            keywords: "用量 统计 汇总 费用 token 缓存 usage summary cost tokens",
            parameters: || json!({
                "range": "today | 24h | 7d | 14d | 30d | all (可选，默认 today)",
                "app_type": "string (可选，如 claude / codex / agy)"
            }),
            examples: || json!([{ "range": "today" }, { "range": "7d", "app_type": "codex" }]),
        },
        CapDef {
            name: "get_usage_breakdown",
            category: "usage",
            summary: "按供应商或模型维度查询用量与费用排行。",
            mutating: false,
            dangerous: false,
            tags: &["usage", "breakdown", "provider", "model"],
            keywords: "用量 排行 分布 供应商 模型 费用 usage breakdown provider model",
            parameters: || json!({
                "group_by": "provider | model (可选，默认 model)",
                "range": "today | 24h | 7d | 14d | 30d | all (可选，默认 7d)"
            }),
            examples: || json!([{ "group_by": "model", "range": "7d" }]),
        },
        CapDef {
            name: "list_usage_logs",
            category: "usage",
            summary: "分页查询用量请求明细日志。",
            mutating: false,
            dangerous: false,
            tags: &["usage", "logs"],
            keywords: "用量 日志 明细 请求 usage logs history",
            parameters: || json!({
                "range": "today | 24h | 7d | 14d | 30d | all (可选，默认 7d)",
                "page": "integer (可选，从 0 开始)",
                "page_size": "integer (可选，1..100，默认 20)"
            }),
            examples: || json!([{ "range": "today", "page": 0, "page_size": 20 }]),
        },
        CapDef {
            name: "sync_usage_sessions",
            category: "usage",
            summary: "增量扫描各 AI 工具本地会话日志并导入新用量记录。",
            mutating: true,
            dangerous: false,
            tags: &["usage", "sync"],
            keywords: "同步 扫描 用量 会话 日志 sync usage sessions",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        // --- Sessions ---
        CapDef {
            name: "list_sessions",
            category: "session",
            summary: "列出指定工具（或 Antigravity）的历史会话元数据列表。",
            mutating: false,
            dangerous: false,
            tags: &["session", "list", "history"],
            keywords: "会话 历史 列表 对话 session list history",
            parameters: || json!({
                "tool": "string (必填，工具 key 或 antigravity)",
                "limit": "integer (可选，1..200，默认 30)"
            }),
            examples: || json!([{ "tool": "antigravity", "limit": 20 }]),
        },
        CapDef {
            name: "search_sessions",
            category: "session",
            summary: "按关键词全文检索历史会话内容索引。",
            mutating: false,
            dangerous: false,
            tags: &["session", "search"],
            keywords: "搜索 检索 会话 内容 历史 search session content",
            parameters: || json!({
                "query": "string (必填，搜索关键词)",
                "tool": "string (可选，工具 key 或 antigravity)",
                "limit": "integer (可选，1..100，默认 20)"
            }),
            examples: || json!([{ "query": "updater", "tool": "antigravity" }]),
        },
        CapDef {
            name: "get_session_messages",
            category: "session",
            summary: "读取指定会话的消息列表（长内容自动截断保护上下文）。",
            mutating: false,
            dangerous: false,
            tags: &["session", "messages", "detail"],
            keywords: "会话 消息 详情 内容 对话 session messages detail",
            parameters: || json!({
                "tool": "string (必填，工具 key 或 antigravity)",
                "session_id": "string (必填，会话 ID)",
                "max_messages": "integer (可选，默认 40，上限 200)"
            }),
            examples: || json!([{ "tool": "codex", "session_id": "..." }]),
        },
        CapDef {
            name: "delete_sessions",
            category: "session",
            summary: "批量删除指定工具（或 Antigravity）的会话记录与索引（不可撤销，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["session", "delete", "cleanup"],
            keywords: "删除 清理 会话 历史 delete cleanup sessions",
            parameters: || json!({
                "tool": "string (必填，工具 key 或 antigravity)",
                "session_ids": "string[] (可选，精确删除指定会话 ID 列表)",
                "older_than_days": "integer (可选，删除超过 N 天的旧会话，与 session_ids 至少传一个)"
            }),
            examples: || json!([{ "tool": "antigravity", "older_than_days": 30 }]),
        },
        CapDef {
            name: "export_session_markdown",
            category: "session",
            summary: "将指定会话导出为 Markdown 文本。",
            mutating: false,
            dangerous: false,
            tags: &["session", "export", "markdown"],
            keywords: "导出 会话 markdown export session",
            parameters: || json!({
                "tool": "string (必填，工具 key 或 antigravity)",
                "session_id": "string (必填，会话 ID)"
            }),
            examples: || json!([{ "tool": "claude_code", "session_id": "..." }]),
        },
        // --- Tool Common Config & Runtime Files ---
        CapDef {
            name: "get_tool_common_config",
            category: "tool_config",
            summary: "读取指定工具的通用合并配置（JSON 自动脱敏）。",
            mutating: false,
            dangerous: false,
            tags: &["config", "common", "tool"],
            keywords: "通用配置 读取 工具 common config get",
            parameters: || json!({ "tool": "string (必填，工具 key)" }),
            examples: || json!([{ "tool": "claude_code" }]),
        },
        CapDef {
            name: "save_tool_common_config",
            category: "tool_config",
            summary: "保存指定工具的通用合并配置，可选立即重新应用当前供应商。",
            mutating: true,
            dangerous: false,
            tags: &["config", "common", "save"],
            keywords: "通用配置 保存 修改 工具 common config save",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "common_config": "string (必填，通用配置文本)",
                "apply_current": "boolean (可选，true 时重刷当前已启用供应商)"
            }),
            examples: || json!([{ "tool": "claude_code", "common_config": "{}" }]),
        },
        CapDef {
            name: "list_runtime_files",
            category: "tool_config",
            summary: "列出指定工具受控的运行时配置文件清单（路径、是否存在、大小）。",
            mutating: false,
            dangerous: false,
            tags: &["runtime", "files", "list"],
            keywords: "运行时 配置文件 列表 runtime files list",
            parameters: || json!({ "tool": "string (必填，工具 key)" }),
            examples: || json!([{ "tool": "claude_code" }]),
        },
        CapDef {
            name: "read_runtime_file",
            category: "tool_config",
            summary: "安全读取指定工具白名单内的运行时配置文件内容（自动脱敏）。",
            mutating: false,
            dangerous: false,
            tags: &["runtime", "file", "read"],
            keywords: "读取 运行时 配置 文件 read runtime file",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "label": "string (可选，文件标签，与 path 至少传一个)",
                "path": "string (可选，必须在白名单内)"
            }),
            examples: || json!([{ "tool": "claude_code", "label": "settings.json" }]),
        },
        CapDef {
            name: "write_runtime_file",
            category: "tool_config",
            summary: "原子写入指定工具白名单内的运行时配置文件（高危操作，建议先 dryRun）。",
            mutating: true,
            dangerous: true,
            tags: &["runtime", "file", "write"],
            keywords: "写入 保存 修改 运行时 配置 文件 write runtime file",
            parameters: || json!({
                "tool": "string (必填，工具 key)",
                "label": "string (可选，文件标签，与 path 至少传一个)",
                "path": "string (可选，必须在白名单内)",
                "content": "string (必填，写入内容)"
            }),
            examples: || json!([{ "tool": "claude_code", "label": "settings.json", "content": "{}" }]),
        },
        // --- Plugins & Extensions ---
        CapDef {
            name: "list_plugins",
            category: "plugin",
            summary: "列出指定工具已安装的插件或扩展（支持 claude_code / codex / opencode / kimi / pi）。",
            mutating: false,
            dangerous: false,
            tags: &["plugin", "extension", "list"],
            keywords: "插件 扩展 列表 plugin extension list opencode pi kimi claude codex",
            parameters: || json!({ "tool": "string (必填，claude_code | codex | opencode | kimi | pi)" }),
            examples: || json!([{ "tool": "opencode" }]),
        },
        CapDef {
            name: "toggle_plugin",
            category: "plugin",
            summary: "启用/停用或增删插件与内置扩展（支持 claude_code / codex / opencode / pi）。",
            mutating: true,
            dangerous: false,
            tags: &["plugin", "extension", "toggle"],
            keywords: "启用 停用 插件 扩展 toggle enable disable plugin extension opencode pi",
            parameters: || json!({
                "tool": "string (必填，claude_code | codex | opencode | pi)",
                "plugin_id": "string (必填，插件 ID 或名称)",
                "enabled": "boolean (必填)"
            }),
            examples: || json!([{ "tool": "opencode", "plugin_id": "oh-my-opencode", "enabled": true }]),
        },
        // --- Antigravity Advanced ---
        CapDef {
            name: "update_antigravity_account",
            category: "antigravity",
            summary: "修改 Antigravity 账号自定义备注标签并实时刷新界面。",
            mutating: true,
            dangerous: false,
            tags: &["antigravity", "account", "label"],
            keywords: "修改 备注 标签 antigravity 账号 label rename",
            parameters: || json!({
                "account_id": "string (可选，与 email 二选一)",
                "email": "string (可选)",
                "custom_label": "string (必填，空字符串表示清空)"
            }),
            examples: || json!([{ "email": "user@gmail.com", "custom_label": "主力号" }]),
        },
        CapDef {
            name: "delete_antigravity_account",
            category: "antigravity",
            summary: "删除指定 Antigravity 账号记录（不可撤销，高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["antigravity", "account", "delete"],
            keywords: "删除 移除 antigravity 账号 delete account",
            parameters: || json!({
                "account_id": "string (可选，与 email 二选一)",
                "email": "string (可选)"
            }),
            examples: || json!([{ "account_id": "..." }]),
        },
        CapDef {
            name: "set_antigravity_cli_lock",
            category: "antigravity",
            summary: "开启或关闭 Antigravity CLI (agy) 账号锁定开关。",
            mutating: true,
            dangerous: false,
            tags: &["antigravity", "cli", "lock"],
            keywords: "锁定 解锁 antigravity cli agy lock",
            parameters: || json!({ "enabled": "boolean (必填)" }),
            examples: || json!([{ "enabled": true }]),
        },
        // --- Usage Pricing ---
        CapDef {
            name: "list_model_pricing",
            category: "usage",
            summary: "读取用量统计中的模型定价表。",
            mutating: false,
            dangerous: false,
            tags: &["usage", "pricing", "list"],
            keywords: "模型 定价 价格 用量 list model pricing",
            parameters: || json!({}),
            examples: || json!([{}]),
        },
        CapDef {
            name: "save_model_pricing",
            category: "usage",
            summary: "新增或更新指定模型的用量计费单价（美元/百万 Token）并刷新定价目录。",
            mutating: true,
            dangerous: false,
            tags: &["usage", "pricing", "save"],
            keywords: "保存 新增 更新 模型 定价 价格 save model pricing",
            parameters: || json!({
                "model_id": "string (必填)",
                "display_name": "string (可选，默认等于 model_id)",
                "input_cost_per_million": "string | number (必填)",
                "output_cost_per_million": "string | number (必填)",
                "cache_read_cost_per_million": "string | number (可选，默认 \"0\")",
                "cache_creation_cost_per_million": "string | number (可选，默认 \"0\")"
            }),
            examples: || json!([{ "model_id": "my-model", "input_cost_per_million": "1.5", "output_cost_per_million": "6.0" }]),
        },
        CapDef {
            name: "delete_model_pricing",
            category: "usage",
            summary: "删除指定模型的自定义定价记录（高危操作）。",
            mutating: true,
            dangerous: true,
            tags: &["usage", "pricing", "delete"],
            keywords: "删除 移除 模型 定价 delete model pricing",
            parameters: || json!({ "model_id": "string (必填)" }),
            examples: || json!([{ "model_id": "my-model" }]),
        },
    ];
    CAPS
}

pub(super) fn find_capability(name: &str) -> Option<&'static CapDef> {
    capabilities().iter().find(|c| c.name == name)
}

pub(super) fn compact_capabilities_json() -> Value {
    Value::Array(
        capabilities()
            .iter()
            .map(|c| {
                json!({
                    "name": c.name,
                    "category": c.category,
                    "summary": c.summary,
                    "mutating": c.mutating,
                    "dangerous": c.dangerous,
                    "tags": c.tags
                })
            })
            .collect(),
    )
}

pub(super) fn recommend_capabilities_json(intent: &str) -> Value {
    let trimmed = intent.trim().to_ascii_lowercase();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();

    let mut scored: Vec<(i32, &'static CapDef)> = capabilities()
        .iter()
        .filter_map(|c| {
            if trimmed.is_empty() {
                return Some((1, c));
            }
            let haystack = format!(
                "{} {} {} {} {}",
                c.name,
                c.category,
                c.summary,
                c.tags.join(" "),
                c.keywords
            )
            .to_ascii_lowercase();

            let mut score = 0i32;
            if haystack.contains(&trimmed) {
                score += 10;
            }
            for tok in &tokens {
                if haystack.contains(tok) {
                    score += 4;
                }
            }
            // CJK 2-gram fallback so natural phrases like "切换供应商" match cleanly
            if score == 0 {
                let chars: Vec<char> = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
                for w in chars.windows(2) {
                    let gram: String = w.iter().collect();
                    if haystack.contains(&gram) {
                        score += 2;
                    }
                }
            }
            if score > 0 { Some((score, c)) } else { None }
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(b.1.name)));
    let top: Vec<Value> = scored
        .into_iter()
        .take(10)
        .map(|(_, c)| {
            json!({
                "name": c.name,
                "category": c.category,
                "summary": c.summary,
                "mutating": c.mutating,
                "dangerous": c.dangerous,
                "tags": c.tags
            })
        })
        .collect();
    Value::Array(top)
}

pub(super) fn capability_detail_json(name: &str) -> Option<Value> {
    let c = find_capability(name)?;
    Some(json!({
        "name": c.name,
        "category": c.category,
        "summary": c.summary,
        "mutating": c.mutating,
        "dangerous": c.dangerous,
        "tags": c.tags,
        "parameters": (c.parameters)(),
        "examples": (c.examples)()
    }))
}

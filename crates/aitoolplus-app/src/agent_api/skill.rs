use std::fs;
use std::path::{Path, PathBuf};

use super::{
    ENV_PORT_VAR, PORT_RANGE_END, PORT_RANGE_START, SKILL_MARKER, SKILL_MARKER_FILE,
    SkillTargetStatus,
};

pub(super) fn random_hex(bytes_len: usize) -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    raw.chars().take(bytes_len * 2).collect()
}

pub(super) fn candidate_ports_from_override(env_val: Option<&str>) -> Vec<u16> {
    if let Some(raw) = env_val
        && let Ok(port) = raw.trim().parse::<u16>()
        && port >= 1024
    {
        return vec![port];
    }
    (PORT_RANGE_START..=PORT_RANGE_END).collect()
}

pub(super) fn candidate_ports() -> Vec<u16> {
    let env_val = std::env::var(ENV_PORT_VAR).ok();
    candidate_ports_from_override(env_val.as_deref())
}

pub(super) fn active_port_range_label() -> String {
    let ports = candidate_ports();
    if ports.len() == 1 {
        format!("固定端口 {}（{}）", ports[0], ENV_PORT_VAR)
    } else {
        format!("{PORT_RANGE_START}–{PORT_RANGE_END}")
    }
}

pub(super) fn home_dir_path() -> Option<PathBuf> {
    std::env::var("AITOOLPLUS_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(aitoolplus_core::paths::home_dir)
}

pub(super) struct SkillTargetSpec {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) recommended: bool,
    detect_rel: &'static [&'static str],
    skill_rel: &'static [&'static str],
    display_path: &'static str,
}

fn skill_target_specs() -> &'static [SkillTargetSpec] {
    &[
        SkillTargetSpec {
            id: "agents",
            label: "Universal Agents (~/.agents)",
            recommended: true,
            detect_rel: &[".agents"],
            skill_rel: &[".agents", "skills", "aitoolplus"],
            display_path: "~/.agents/skills/aitoolplus",
        },
        SkillTargetSpec {
            id: "claude",
            label: "Claude Code",
            recommended: false,
            detect_rel: &[".claude"],
            skill_rel: &[".claude", "skills", "aitoolplus"],
            display_path: "~/.claude/skills/aitoolplus",
        },
        SkillTargetSpec {
            id: "codex",
            label: "OpenAI Codex",
            recommended: false,
            detect_rel: &[".codex"],
            skill_rel: &[".codex", "skills", "aitoolplus"],
            display_path: "~/.codex/skills/aitoolplus",
        },
        SkillTargetSpec {
            id: "cursor",
            label: "Cursor",
            recommended: false,
            detect_rel: &[".cursor"],
            skill_rel: &[".cursor", "skills", "aitoolplus"],
            display_path: "~/.cursor/skills/aitoolplus",
        },
        SkillTargetSpec {
            id: "windsurf",
            label: "Windsurf",
            recommended: false,
            detect_rel: &[".codeium", "windsurf"],
            skill_rel: &[".codeium", "windsurf", "skills", "aitoolplus"],
            display_path: "~/.codeium/windsurf/skills/aitoolplus",
        },
        SkillTargetSpec {
            id: "gemini",
            label: "Gemini CLI / Antigravity",
            recommended: false,
            detect_rel: &[".gemini"],
            skill_rel: &[".gemini", "skills", "aitoolplus"],
            display_path: "~/.gemini/skills/aitoolplus",
        },
    ]
}

fn join_rel(base: &Path, parts: &[&str]) -> PathBuf {
    let mut p = base.to_path_buf();
    for seg in parts {
        p.push(seg);
    }
    p
}

pub(super) fn inspect_all_skill_targets(home_override: Option<&Path>) -> Vec<SkillTargetStatus> {
    let base = home_override
        .map(Path::to_path_buf)
        .or_else(home_dir_path);

    skill_target_specs()
        .iter()
        .map(|spec| {
            let (detect_dir, dir) = match &base {
                Some(h) => (join_rel(h, spec.detect_rel), join_rel(h, spec.skill_rel)),
                None => (
                    join_rel(Path::new("."), spec.detect_rel),
                    join_rel(Path::new("."), spec.skill_rel),
                ),
            };
            let detected = detect_dir.exists();
            let insp = inspect_skill_at(&dir);
            SkillTargetStatus {
                id: spec.id.to_owned(),
                label: spec.label.to_owned(),
                recommended: spec.recommended,
                detected,
                installed: insp.installed,
                current: insp.current,
                managed: insp.managed,
                state: insp.state.to_owned(),
                message: insp.message,
                display_path: spec.display_path.to_owned(),
                dir: insp.dir.to_string_lossy().into_owned(),
                file: insp.file.to_string_lossy().into_owned(),
            }
        })
        .collect()
}

pub(super) fn resolve_target_dir_by_id(
    target_id: &str,
    home_override: Option<&Path>,
) -> Result<(&'static SkillTargetSpec, PathBuf), String> {
    let spec = skill_target_specs()
        .iter()
        .find(|s| s.id == target_id)
        .ok_or_else(|| format!("未知 Skill 目标: {target_id}"))?;
    let base = home_override
        .map(Path::to_path_buf)
        .or_else(home_dir_path)
        .unwrap_or_else(|| PathBuf::from("."));
    Ok((spec, join_rel(&base, spec.skill_rel)))
}

pub(super) fn resolve_custom_skill_dir(base_dir: &str) -> Result<PathBuf, String> {
    let trimmed = base_dir.trim();
    if trimmed.is_empty() {
        return Err("自定义安装目录不能为空".to_owned());
    }
    let expanded = if trimmed == "~" {
        home_dir_path().unwrap_or_else(|| PathBuf::from(trimmed))
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Some(home) = home_dir_path() {
            home.join(rest)
        } else {
            PathBuf::from(trimmed)
        }
    } else {
        PathBuf::from(trimmed)
    };
    let already_named = expanded
        .file_name()
        .and_then(|s| s.to_str())
        .map(|name| name.eq_ignore_ascii_case("aitoolplus"))
        .unwrap_or(false);
    Ok(if already_named {
        expanded
    } else {
        expanded.join("aitoolplus")
    })
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SkillInspection {
    pub(super) installed: bool,
    pub(super) current: bool,
    pub(super) managed: bool,
    pub(super) state: &'static str,
    pub(super) message: String,
    pub(super) dir: PathBuf,
    pub(super) file: PathBuf,
}

fn is_reparse_point(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return true;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                return (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
            }
            #[cfg(not(windows))]
            false
        }
        Err(_) => false,
    }
}

pub(super) fn check_skill_target_safe(dir: &Path) -> Result<(), String> {
    if dir.exists() && is_reparse_point(dir) {
        return Err("Skill 目录是符号链接或重解析点，出于安全未修改。".to_owned());
    }
    for name in ["SKILL.md", SKILL_MARKER_FILE] {
        let p = dir.join(name);
        if p.exists() && is_reparse_point(&p) {
            return Err("Skill 文件是符号链接或重解析点，出于安全未修改。".to_owned());
        }
    }
    Ok(())
}

pub(super) fn inspect_skill_at(dir: &Path) -> SkillInspection {
    let file = dir.join("SKILL.md");
    let marker = dir.join(SKILL_MARKER_FILE);
    let expected_content = render_skill_markdown();

    let installed = file.exists();
    let current = installed
        && fs::read_to_string(&file)
            .map(|c| c == expected_content)
            .unwrap_or(false);
    let managed = marker.exists()
        && fs::read_to_string(&marker)
            .map(|m| m.trim() == SKILL_MARKER)
            .unwrap_or(false);

    let (state, message) = if !installed {
        ("not_installed", "Skill 尚未安装".to_owned())
    } else if current {
        ("current", "Skill 已安装，版本与当前程序一致".to_owned())
    } else if managed {
        ("outdated", "Skill 已安装，可更新至当前版本".to_owned())
    } else {
        (
            "unmanaged",
            "检测到同名 Skill 但并非由 AI ToolPlus 管理（未覆盖）".to_owned(),
        )
    };

    SkillInspection {
        installed,
        current,
        managed,
        state,
        message,
        dir: dir.to_path_buf(),
        file,
    }
}

fn atomic_write_file(dest: &Path, content: &str) -> Result<(), String> {
    let suffix = random_hex(6);
    let file_name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("skill");
    let tmp = dest.with_file_name(format!(".{file_name}.{suffix}.tmp"));
    fs::write(&tmp, content).map_err(|e| format!("写入临时文件失败: {e}"))?;
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入 {} 失败: {e}", dest.display()));
    }
    Ok(())
}

pub(super) fn install_skill_at(dir: &Path) -> Result<SkillInspection, String> {
    check_skill_target_safe(dir)?;
    let state = inspect_skill_at(dir);
    if state.installed && !state.managed && !state.current {
        return Err(
            "同名 Skill 已存在且内容不同、未由 AI ToolPlus 管理；请先备份或移走该目录。".to_owned(),
        );
    }
    fs::create_dir_all(dir).map_err(|e| format!("创建 Skill 目录失败: {e}"))?;
    let content = render_skill_markdown();
    atomic_write_file(&dir.join("SKILL.md"), &content)?;
    atomic_write_file(&dir.join(SKILL_MARKER_FILE), SKILL_MARKER)?;
    Ok(inspect_skill_at(dir))
}

pub(super) fn uninstall_skill_at(dir: &Path) -> Result<SkillInspection, String> {
    check_skill_target_safe(dir)?;
    let state = inspect_skill_at(dir);
    if state.installed && !state.managed && !state.current {
        return Err("同名 Skill 未由 AI ToolPlus 管理，已拒绝删除。".to_owned());
    }
    let file = dir.join("SKILL.md");
    if file.exists() {
        fs::remove_file(&file).map_err(|e| format!("移除 SKILL.md 失败: {e}"))?;
    }
    let marker = dir.join(SKILL_MARKER_FILE);
    if marker.exists() {
        fs::remove_file(&marker).map_err(|e| format!("移除 Skill 标记文件失败: {e}"))?;
    }
    if dir.exists() {
        let is_empty = fs::read_dir(dir)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(dir);
        }
    }
    Ok(inspect_skill_at(dir))
}

pub fn render_skill_markdown() -> String {
    r##"---
name: aitoolplus
description: 通过 AI ToolPlus 本地 HTTP API 发现并操作当前电脑上的 11 款 AI 编程工具供应商、提示词、MCP 服务器、Skills 技能、本地路由网关、Antigravity 多账号配额与切号、用量统计及会话历史。能力目录与参数规范由 API 动态发现，不在本 skill 中硬编码端口或全量参数清单。
---

# AI ToolPlus AI API

先确认 AI ToolPlus 的本地 AI HTTP API 已在「系统设置 → AI 代理」中开启。默认在本机回环地址 `127.0.0.1` 的 `37360–37369` 端口范围内自动挑选可用端口（设置页显示实际端口），也可用环境变量 `AITOOLPLUS_AI_API_PORT` 指定固定端口。**不要硬编码端口，必须先探测 `/api/ai/health`。**

## 能力范围概览

- **系统状态、界面导航与偏好**：查询应用状态/当前页面/各模块统计，切换页面与设置分区，读取或更新外观/语言/托盘/自动刷新等偏好，以及检测本地 AI CLI 安装环境。
- **11 款工具供应商（Providers）**：支持 Claude Code、Claude Desktop、Codex、OpenCode、OpenClaw、Pi、MiniMax Code、Grok、Kimi、Hermes、DSH 的列表查询、新增、更新、切换启用、连通性探测与删除。
- **系统提示词（Prompts）**：查询、创建/更新、应用与删除各工具提示词预设。
- **MCP 服务器与 Skills 技能**：查询、新增/修改、开关工具绑定、删除 MCP；列出、扫描同步、工具绑定开关、Git 安装与删除 Skills。
- **本地网关（Local Gateway）**：查看运行状态、启停网关、配置 Claude/Codex CLI 接管与模式切换、查询近期请求审计日志。
- **Antigravity 多账号与配额**：列出账号及配额窗口（凭证严格脱敏）、刷新配额、切换 APP/IDE/CLI 当前账号、启停账号。
- **用量统计与会话历史**：查询指定时间范围汇总、按供应商/模型分布、分页请求日志、增量同步会话用量；检索历史会话、全文搜索、读取消息内容与批量删除。

以上是能力范围概览，完整能力清单与参数 schema 均以 API 实时返回为准；调用前必须通过发现接口确认参数，不得猜测未提供的字段或接口。

## 服务发现（先确定地址与实例，再调用）

1. 若用户或设置页已给出当前地址，先校验该地址；若设置了 `AITOOLPLUS_AI_API_PORT`，优先请求该端口。否则探测 `http://127.0.0.1:37360/api/ai/health` 到 `http://127.0.0.1:37369/api/ai/health`。每次请求超时不超过 1 秒。
2. 仅接受 HTTP 200 且响应满足 `ok == true`、`data.service == "aitoolplus"`、`data.api_version == "1"` 并包含非空 `data.instance_id` 的端口；连接被拒绝、非 JSON 或其他程序占用直接跳过。
3. 整个范围扫描后仍无可用实例时，请提示用户在 AI ToolPlus「系统设置 → AI 代理」中开启本地 AI HTTP API。后续执行均须锁定同一个 `instance_id` 并复用该地址；若连接中断需重新发现，不盲目重放写操作。

## 固定调用流程

1. `GET /api/ai/health`：确认服务健康与 `instance_id`。
2. `GET /api/ai/scope`：读取当前页面、各工具供应商数、本地网关、Antigravity 与用量摘要。
3. `GET /api/ai/capabilities/recommend?intent=<关键词>`（或 `GET /api/ai/capabilities`）：按意图发现候选能力名称，不凭印象猜测能力名。
4. `GET /api/ai/capabilities/{name}`：读取参数 schema 与示例。
5. `POST /api/ai/invoke?mode=dryRun`：对写操作先做参数与前置条件预检（校验目标是否存在及 `dangerous` / `would_change` 影响）。
6. `POST /api/ai/invoke`：预检通过后再正式执行（传入同一个 `instance_id`）。界面会随操作实时刷新，最后可通过只读查询确认最新状态。

## 请求与响应格式

```json
POST /api/ai/invoke
Content-Type: application/json

{
  "instance_id": "从 /api/ai/health 获取的实例 ID",
  "capability": "从 API 发现的能力名",
  "arguments": {}
}
```

所有响应统一包裹在 `{ "ok": true|false, "request_id": "req_...", "data": ..., "error": { "code", "message", "details" } | null }` 中。

## 安全边界

- 修改或覆盖用户已有配置前，先调用 `scope` / 列表能力核对现状。
- 当 `dryRun` 或能力目录标明 `dangerous: true`（例如删除供应商/提示词/MCP/Skill/会话、开启/关闭 CLI 接管）时，执行前先向用户确认意图与目标。
- 所有读取响应与调用历史均严格默认脱敏 `api_key`、`token`、`access_token`、`refresh_token`、`password`、`cookie` 等敏感凭证；写接口仅在需要新增或替换凭证时接受新值。
"##
    .to_owned()
}

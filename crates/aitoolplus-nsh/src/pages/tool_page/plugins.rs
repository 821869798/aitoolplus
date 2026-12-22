//! Installed Plugins & Marketplace tabs for Claude Code, Codex, and Grok.

use aitoolplus_core::ToolId;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons};

pub fn plugins_section(app: AppStore, tool: ToolId, marketplace: bool) -> View {
    let needs_load = match tool {
        ToolId::ClaudeCode => app.claude_plugins.with_untracked(Option::is_none),
        ToolId::Codex => app.codex_plugins.with_untracked(Option::is_none),
        ToolId::Grok => app.grok_plugins.with_untracked(Option::is_none),
        _ => false,
    };
    if needs_load {
        app.load_tool_plugins(tool);
    }

    view()
        .w_full()
        .gap(px(14.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    ui::app_search_input(
                        None,
                        32.0,
                        move || app.plugin_search.get(),
                        move || app.raw("搜索插件…", "Search plugins…").to_string(),
                        move |v| app.plugin_search.set(v.to_owned()),
                        move || app.plugin_search.set(String::new()),
                        None,
                    )
                    .w(px(260.0)),
                )
                .child(ui::app_button_icon_loading(
                    icons::REFRESH_SVG,
                    move || {
                        if app.plugins_loading.get() {
                            app.raw("加载中…", "Loading…")
                        } else {
                            app.raw("刷新", "Refresh")
                        }
                    },
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.plugins_loading.get(),
                    move || app.load_tool_plugins(tool),
                )),
        )
        .child(dynamic(move || {
            let loading = app.plugins_loading.get();
            let q = app.plugin_search.get().trim().to_lowercase();
            match tool {
                ToolId::ClaudeCode => render_claude(app, app.claude_plugins.get(), marketplace, &q, loading),
                ToolId::Codex => render_codex(app, app.codex_plugins.get(), marketplace, &q, loading),
                ToolId::Grok => render_grok(app, app.grok_plugins.get(), marketplace, &q, loading),
                _ => view(),
            }
        }))
}

fn render_claude(
    app: AppStore,
    res: Option<Result<aitoolplus_core::claude_plugins::ClaudePluginsData, String>>,
    marketplace: bool,
    q: &str,
    loading: bool,
) -> View {
    if loading && res.is_none() {
        return untracked(|| loading_state(app));
    }
    match res {
        Some(Ok(data)) => {
            if marketplace {
                let installed_ids: std::collections::HashSet<String> = data
                    .installed_plugins
                    .iter()
                    .map(|p| p.plugin_id.to_lowercase())
                    .collect();
                let items: Vec<_> = data
                    .marketplace_plugins
                    .into_iter()
                    .filter(|p| {
                        q.is_empty()
                            || p.name.to_lowercase().contains(q)
                            || p.plugin_id.to_lowercase().contains(q)
                            || p.marketplace_name.to_lowercase().contains(q)
                            || p.description.as_deref().is_some_and(|d| d.to_lowercase().contains(q))
                    })
                    .collect();
                if items.is_empty() {
                    return untracked(|| empty_plugins(app));
                }
                untracked(|| {
                    let rows: Vec<PluginRowItem> = items
                        .into_iter()
                        .map(|p| {
                            let is_inst = installed_ids.contains(&p.plugin_id.to_lowercase());
                            PluginRowItem {
                                key: format!("claude-mkt-{}", p.plugin_id),
                                tool: ToolId::ClaudeCode,
                                plugin_id: p.plugin_id,
                                name: p.name,
                                marketplace: p.marketplace_name,
                                description: p.description,
                                version: p.version,
                                enabled: false,
                                is_marketplace: true,
                                is_installed: is_inst,
                                grok_item: None,
                            }
                        })
                        .collect();
                    virtual_plugin_list(app, rows)
                })
            } else {
                let items: Vec<_> = data
                    .installed_plugins
                    .into_iter()
                    .filter(|p| {
                        q.is_empty()
                            || p.name.to_lowercase().contains(q)
                            || p.plugin_id.to_lowercase().contains(q)
                            || p.marketplace_name.to_lowercase().contains(q)
                            || p.description.as_deref().is_some_and(|d| d.to_lowercase().contains(q))
                    })
                    .collect();
                if items.is_empty() {
                    return untracked(|| empty_plugins(app));
                }
                untracked(|| {
                    let rows: Vec<PluginRowItem> = items
                        .into_iter()
                        .map(|p| PluginRowItem {
                            key: format!("claude-inst-{}", p.plugin_id),
                            tool: ToolId::ClaudeCode,
                            plugin_id: p.plugin_id,
                            name: p.name,
                            marketplace: p.marketplace_name,
                            description: p.description,
                            version: p.version,
                            enabled: p.user_scope_enabled,
                            is_marketplace: false,
                            is_installed: true,
                            grok_item: None,
                        })
                        .collect();
                    virtual_plugin_list(app, rows)
                })
            }
        }
        Some(Err(e)) => untracked(|| error_plugins(app, e)),
        None => untracked(|| empty_plugins(app)),
    }
}

fn render_codex(
    app: AppStore,
    res: Option<Result<aitoolplus_core::codex_plugins::CodexPluginData, String>>,
    marketplace: bool,
    q: &str,
    loading: bool,
) -> View {
    if loading && res.is_none() {
        return untracked(|| loading_state(app));
    }
    match res {
        Some(Ok(data)) => {
            if marketplace {
                let installed_ids: std::collections::HashSet<String> = data
                    .installed_plugins
                    .iter()
                    .map(|p| p.plugin_id.to_lowercase())
                    .collect();
                let items: Vec<_> = data
                    .marketplace_plugins
                    .into_iter()
                    .filter(|p| {
                        q.is_empty()
                            || p.name.to_lowercase().contains(q)
                            || p.plugin_id.to_lowercase().contains(q)
                            || p.marketplace_name.to_lowercase().contains(q)
                            || p.description.as_deref().is_some_and(|d| d.to_lowercase().contains(q))
                    })
                    .collect();
                if items.is_empty() {
                    return untracked(|| empty_plugins(app));
                }
                untracked(|| {
                    let rows: Vec<PluginRowItem> = items
                        .into_iter()
                        .map(|p| {
                            let is_inst = installed_ids.contains(&p.plugin_id.to_lowercase());
                            PluginRowItem {
                                key: format!("codex-mkt-{}", p.plugin_id),
                                tool: ToolId::Codex,
                                plugin_id: p.plugin_id,
                                name: p.name,
                                marketplace: p.marketplace_name,
                                description: p.description,
                                version: None,
                                enabled: false,
                                is_marketplace: true,
                                is_installed: is_inst,
                                grok_item: None,
                            }
                        })
                        .collect();
                    virtual_plugin_list(app, rows)
                })
            } else {
                let items: Vec<_> = data
                    .installed_plugins
                    .into_iter()
                    .filter(|p| {
                        q.is_empty()
                            || p.name.to_lowercase().contains(q)
                            || p.plugin_id.to_lowercase().contains(q)
                            || p.marketplace_name.to_lowercase().contains(q)
                            || p.description.as_deref().is_some_and(|d| d.to_lowercase().contains(q))
                    })
                    .collect();
                if items.is_empty() {
                    return untracked(|| empty_plugins(app));
                }
                untracked(|| {
                    let rows: Vec<PluginRowItem> = items
                        .into_iter()
                        .map(|p| PluginRowItem {
                            key: format!("codex-inst-{}", p.plugin_id),
                            tool: ToolId::Codex,
                            plugin_id: p.plugin_id,
                            name: p.name,
                            marketplace: p.marketplace_name,
                            description: p.description,
                            version: None,
                            enabled: p.enabled,
                            is_marketplace: false,
                            is_installed: true,
                            grok_item: None,
                        })
                        .collect();
                    virtual_plugin_list(app, rows)
                })
            }
        }
        Some(Err(e)) => untracked(|| error_plugins(app, e)),
        None => untracked(|| empty_plugins(app)),
    }
}

fn render_grok(
    app: AppStore,
    res: Option<Result<(Vec<aitoolplus_core::grok_plugins::GrokPlugin>, Vec<aitoolplus_core::grok_plugins::GrokPlugin>), String>>,
    marketplace: bool,
    q: &str,
    loading: bool,
) -> View {
    if loading && res.is_none() {
        return untracked(|| loading_state(app));
    }
    match res {
        Some(Ok((installed, market))) => {
            let installed_ids: std::collections::HashSet<String> = installed
                .iter()
                .map(|p| p.plugin_id.to_lowercase())
                .collect();
            let src = if marketplace { market } else { installed };
            let items: Vec<_> = src
                .into_iter()
                .filter(|p| {
                    q.is_empty()
                        || p.name.to_lowercase().contains(q)
                        || p.plugin_id.to_lowercase().contains(q)
                        || p.marketplace_name.to_lowercase().contains(q)
                        || p.description.as_deref().is_some_and(|d| d.to_lowercase().contains(q))
                })
                .collect();
            if items.is_empty() {
                return untracked(|| empty_plugins(app));
            }
            untracked(|| {
                let rows: Vec<PluginRowItem> = items
                    .into_iter()
                    .map(|p| {
                        let is_inst = !marketplace || installed_ids.contains(&p.plugin_id.to_lowercase());
                        let grok_item = marketplace.then(|| p.clone());
                        PluginRowItem {
                            key: format!("grok-{}-{}", if marketplace { "mkt" } else { "inst" }, p.plugin_id),
                            tool: ToolId::Grok,
                            plugin_id: p.plugin_id,
                            name: p.name,
                            marketplace: p.marketplace_name,
                            description: p.description,
                            version: p.version,
                            enabled: p.enabled,
                            is_marketplace: marketplace,
                            is_installed: is_inst,
                            grok_item,
                        }
                    })
                    .collect();
                virtual_plugin_list(app, rows)
            })
        }
        Some(Err(e)) => untracked(|| error_plugins(app, e)),
        None => untracked(|| empty_plugins(app)),
    }
}

#[derive(Clone)]
struct PluginRowItem {
    key: String,
    tool: ToolId,
    plugin_id: String,
    name: String,
    marketplace: String,
    description: Option<String>,
    version: Option<String>,
    enabled: bool,
    is_marketplace: bool,
    is_installed: bool,
    grok_item: Option<aitoolplus_core::grok_plugins::GrokPlugin>,
}

fn virtual_plugin_list(app: AppStore, items: Vec<PluginRowItem>) -> View {
    let count = items.len();
    let data = std::rc::Rc::new(items);
    let data_keys = data.clone();
    view().w_full().child(
        list(count, move |at| {
            let Some(p) = data.get(at.index()) else {
                return view();
            };
            plugin_row(app, p.clone())
        })
        .key_at(move |i| data_keys.get(i).map(|p| p.key.clone()))
        .row_gap(px(8.0))
        .estimated_item_size(px(84.0))
        .viewport(nsh_core::ListViewport::Parent)
        .w_full(),
    )
}

fn plugin_row(app: AppStore, item: PluginRowItem) -> View {
    let pid_toggle = item.plugin_id.clone();
    let pid_uninst = item.plugin_id.clone();
    let pid_inst = item.plugin_id.clone();
    let grok_inst = item.grok_item.clone();
    let tool = item.tool;
    let enabled = item.enabled;

    ui::card().p(px(14.0)).child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(4.0))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                text(item.name)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(ui::badge(item.marketplace, BadgeTone::Neutral))
                            .child(item.version.map(|v| ui::badge(v, BadgeTone::Accent)))
                            .child((!item.is_marketplace && enabled).then(|| {
                                ui::badge(move || app.raw("已启用", "Enabled"), BadgeTone::Success)
                            })),
                    )
                    .child(item.description.map(|d| {
                        text(d)
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                            .number_of_lines(2)
                    })),
            )
            .child(
                view()
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(8.0))
                    .child(if item.is_marketplace {
                        if item.is_installed {
                            ui::badge(move || app.raw("已安装", "Installed"), BadgeTone::Success)
                                .into_element()
                        } else {
                            ui::app_compact_action_pill(
                                icons::PLUS_SVG,
                                move || app.raw("安装", "Install"),
                                false,
                                move || {
                                    app.install_tool_plugin(
                                        tool,
                                        pid_inst.clone(),
                                        grok_inst.clone(),
                                    )
                                },
                            )
                            .into_element()
                        }
                    } else {
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(ui::app_switch_sm(
                                move || enabled,
                                "Toggle plugin enabled",
                                move |next| app.set_plugin_enabled(tool, pid_toggle.clone(), next),
                            ))
                            .child(ui::app_compact_action_pill(
                                icons::TRASH_SVG,
                                move || app.raw("卸载", "Uninstall"),
                                true,
                                move || app.uninstall_tool_plugin(tool, pid_uninst.clone()),
                            ))
                            .into_element()
                    }),
            ),
    )
}

fn loading_state(app: AppStore) -> View {
    ui::empty_state_loading(
        move || app.raw("正在加载插件…", "Loading plugins…"),
        move || app.raw("查询本地插件与市场配置中", "Inspecting installed plugins and marketplaces"),
    )
}

fn empty_plugins(app: AppStore) -> View {
    ui::empty_state(
        icons::LAYOUT_GRID_SVG,
        move || app.raw("暂无插件", "No plugins found"),
        move || app.raw("未检测到符合条件的插件", "No plugins match the current view"),
    )
}

fn error_plugins(app: AppStore, err: String) -> View {
    ui::empty_state(
        icons::ALERT_SVG,
        move || app.raw("加载插件失败", "Failed to load plugins"),
        SharedString::from(err),
    )
}

//! Shared Plugin & Marketplace engine rendered inside each Agent's own tabs
//! (Claude Code, Codex, Grok Build, Antigravity, MiniMax Code, OpenClaw, and Pi).

use aitoolplus_core::plugin_manager::{
    self, ERR_CLI_NOT_INSTALLED, PluginApp, PluginEntry, PluginMarketplace,
};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::{AppStore, ConfirmAction, ConfirmModal, Page, ToolTab};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

const PAGE_SIZE: usize = 50;

fn filter_entries(entries: &[PluginEntry], query: &str) -> Vec<PluginEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|e| {
            e.id.to_ascii_lowercase().contains(&q)
                || e.name.to_ascii_lowercase().contains(&q)
                || e.display_name
                    .as_deref()
                    .is_some_and(|d| d.to_ascii_lowercase().contains(&q))
                || e.description
                    .as_deref()
                    .is_some_and(|d| d.to_ascii_lowercase().contains(&q))
                || e.marketplace.to_ascii_lowercase().contains(&q)
                || e.category
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().contains(&q))
                || e.project_path
                    .as_deref()
                    .is_some_and(|p| p.to_ascii_lowercase().contains(&q))
        })
        .cloned()
        .collect()
}

/// Embedded view for per-tool `Plugins` and `Marketplace` tabs
/// (Claude Code, Codex, Grok Build, MiniMax Code, OpenClaw, and Pi Marketplace).
pub fn embedded_tool_plugins(app: AppStore, papp: PluginApp, marketplace: bool) -> View {
    app.load_plugins_installed(papp, false);
    if marketplace {
        app.load_plugins_catalog(papp, false);
        if papp.features().marketplaces {
            app.load_plugin_marketplaces(papp, false);
        }
    }
    let show_markets = signal(false);

    view()
        .w_full()
        .gap(px(12.0))
        .child(embedded_header(app, papp, marketplace, show_markets))
        .child(dynamic(move || {
            let mkt_panel = show_markets.get();
            untracked(|| {
                if marketplace && mkt_panel && papp.features().marketplaces {
                    marketplaces_view(app, papp)
                } else if marketplace {
                    discover_view(app, papp)
                } else {
                    installed_view(app, papp, move || {
                        app.set_tool_tab(ToolTab::Marketplace);
                        app.load_plugins_catalog(papp, false);
                    })
                }
            })
        }))
}

/// Embedded view for Antigravity's `Plugins` tab with live count badges on `[已安装 | 发现]`.
pub fn embedded_antigravity_plugins(app: AppStore) -> View {
    let papp = PluginApp::Antigravity;
    let show_discover = signal(false);
    app.load_plugins_installed(papp, false);

    let subtabs = dynamic(move || {
        let inst_cnt = app
            .pm_installed
            .with(|m| m.get(&papp).and_then(|r| r.as_ref().ok()).map(Vec::len));
        let disc_cnt = app.pm_installed.with(|im| {
            app.pm_catalog.with(|cm| {
                let inst = im.get(&papp)?.as_ref().ok()?;
                let cat = cm.get(&papp)?.as_ref().ok()?;
                Some(plugin_manager::available_from_catalog(cat, inst).len())
            })
        });
        untracked(|| {
            ui::segmented_tabs(
                "ag-plugins-subtab",
                vec![
                    (
                        false,
                        match inst_cnt {
                            Some(n) => app.raw(&format!("已安装 · {n}"), &format!("Installed · {n}")),
                            None => app.raw("已安装", "Installed"),
                        },
                    ),
                    (
                        true,
                        match disc_cnt {
                            Some(n) => app.raw(&format!("发现 · {n}"), &format!("Discover · {n}")),
                            None => app.raw("发现", "Discover"),
                        },
                    ),
                ],
                move || show_discover.get(),
                move |next| {
                    show_discover.set(next);
                    if next {
                        app.load_plugins_catalog(papp, false);
                    }
                },
            )
        })
    });

    view()
        .w_full()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(subtabs)
                .child(ui::app_button_icon_loading(
                    icons::REFRESH_SVG,
                    move || app.raw("刷新目录", "Refresh Catalog"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || {
                        app.pm_busy_keys
                            .with(|s| s.contains(&format!("{}::mkt:refresh", papp.key())))
                            || app.pm_installed_loading.with(|s| s.contains(&papp))
                            || app.pm_catalog_loading.with(|s| s.contains(&papp))
                    },
                    move || app.refresh_plugin_marketplaces(papp),
                )),
        )
        .child(dynamic(move || {
            let is_discover = show_discover.get();
            untracked(|| {
                if is_discover {
                    discover_view(app, papp)
                } else {
                    installed_view(app, papp, move || {
                        show_discover.set(true);
                        app.load_plugins_catalog(papp, false);
                    })
                }
            })
        }))
}

fn embedded_header(
    app: AppStore,
    papp: PluginApp,
    marketplace: bool,
    show_markets: Signal<bool>,
) -> View {
    let feats = papp.features();
    let mut actions = view().flex_row().flex_wrap().items_center().gap(px(8.0));
    if feats.refresh {
        actions = actions.child(ui::app_button_icon_loading(
            icons::REFRESH_SVG,
            move || {
                if feats.marketplaces {
                    app.raw("刷新市场", "Refresh Markets")
                } else {
                    app.raw("刷新目录", "Refresh Catalog")
                }
            },
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            move || {
                app.pm_busy_keys
                    .with(|s| s.contains(&format!("{}::mkt:refresh", papp.key())))
                    || app.pm_installed_loading.with(|s| s.contains(&papp))
                    || app.pm_catalog_loading.with(|s| s.contains(&papp))
            },
            move || app.refresh_plugin_marketplaces(papp),
        ));
    }
    if feats.marketplaces {
        actions = actions.child(
            ui::app_button_icon(
                icons::PLUS_SVG,
                move || app.raw("添加市场", "Add Marketplace"),
                ButtonVariant::Primary,
                ButtonSize::Sm,
                move || app.pm_add_market_modal.set(Some((papp, String::new()))),
            )
            .test_id("tool-plugins-add-market"),
        );
    }

    let left = if marketplace && feats.marketplaces {
        dynamic(move || {
            let disc_cnt = app.pm_installed.with(|im| {
                app.pm_catalog.with(|cm| {
                    let inst = im.get(&papp)?.as_ref().ok()?;
                    let cat = cm.get(&papp)?.as_ref().ok()?;
                    Some(plugin_manager::available_from_catalog(cat, inst).len())
                })
            });
            let mkt_cnt = app
                .pm_marketplaces
                .with(|m| m.get(&papp).and_then(|r| r.as_ref().ok()).map(Vec::len));
            untracked(|| {
                view().child(ui::segmented_tabs(
                    "tool-plugins-market-subtab",
                    vec![
                        (
                            false,
                            match disc_cnt {
                                Some(n) => app.raw(&format!("发现 · {n}"), &format!("Discover · {n}")),
                                None => app.raw("发现", "Discover"),
                            },
                        ),
                        (
                            true,
                            match mkt_cnt {
                                Some(n) => app.raw(&format!("市场源 · {n}"), &format!("Marketplaces · {n}")),
                                None => app.raw("市场源", "Marketplaces"),
                            },
                        ),
                    ],
                    move || show_markets.get(),
                    move |next| {
                        show_markets.set(next);
                        if next {
                            app.load_plugin_marketplaces(papp, false);
                        } else {
                            app.load_plugins_catalog(papp, false);
                        }
                    },
                ))
            })
        })
    } else {
        dynamic(move || {
            let name = papp.display_name();
            untracked(|| {
                view().child(
                    text(if marketplace {
                        app.raw(&format!("{name} 插件市场"), &format!("{name} Marketplace"))
                    } else {
                        app.raw(
                            &format!("{name} 已安装插件"),
                            &format!("{name} Installed Plugins"),
                        )
                    })
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
            })
        })
    };

    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(left)
        .child(actions)
}

fn compact_version_label(raw: &str) -> String {
    let t = raw.trim();
    if t.len() >= 10 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        t[..7].to_string()
    } else {
        t.to_string()
    }
}

fn search_toolbar(app: AppStore, papp: PluginApp, shown: usize, total: usize, is_refreshing: bool) -> View {
    let restart_note = if papp.features().gateway_restart {
        app.raw(
            &format!("改动在 {} Gateway 重启后生效", papp.display_name()),
            &format!("Changes apply after restarting {} Gateway", papp.display_name()),
        )
    } else {
        app.raw(
            &format!("改动在新的 {} 会话中生效", papp.display_name()),
            &format!("Changes apply in a new {} session", papp.display_name()),
        )
    };
    let count_lbl = if shown == total {
        app.raw(&format!("{total} 个插件"), &format!("{total} plugins"))
    } else {
        app.raw(
            &format!("{shown} / {total} 个插件"),
            &format!("{shown} / {total} plugins"),
        )
    };

    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    ui::app_search_input(
                        Some("plugins-search"),
                        30.0,
                        move || app.plugin_search.get(),
                        move || app.raw("搜索插件名称、市场、描述…", "Search name, marketplace, description…").to_string(),
                        move |v| {
                            app.plugin_search.set(v.to_owned());
                            app.plugin_discover_page.set(0);
                        },
                        move || {
                            app.plugin_search.set(String::new());
                            app.plugin_discover_page.set(0);
                        },
                        None,
                    )
                    .w(px(290.0)),
                )
                .child(ui::badge(count_lbl, BadgeTone::Neutral))
                .child(is_refreshing.then(|| icons::spinner(13.0, || theme().muted_foreground))),
        )
        .child(
            text(restart_note)
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
        )
}

fn cli_missing_state(app: AppStore, papp: PluginApp) -> View {
    view()
        .w_full()
        .p(px(28.0))
        .items_center()
        .gap(px(10.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(icons::icon(icons::ALERT_SVG, 22.0, ut::warning))
        .child(
            text(app.raw(
                &format!("未检测到 {} CLI", papp.display_name()),
                &format!("{} CLI is not installed", papp.display_name()),
            ))
            .text_size(px(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground),
        )
        .child(
            text(app.raw(
                &format!("请先在「应用」页安装 {}，或确认 `{}` 已加入 PATH。", papp.display_name(), papp.cli_name()),
                &format!("Install {} from the Apps page or ensure `{}` is on PATH.", papp.display_name(), papp.cli_name()),
            ))
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
        )
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(ui::app_button(
                    move || app.raw("前往应用页安装", "Open Apps Page"),
                    ButtonVariant::Primary,
                    ButtonSize::Sm,
                    move || app.navigate(Page::Apps),
                ))
                .child(ui::app_button_icon(
                    icons::REFRESH_SVG,
                    move || app.raw("重试检测", "Retry"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || app.load_plugins_installed(papp, true),
                )),
        )
}

fn error_state(
    app: AppStore,
    papp: PluginApp,
    title: SharedString,
    err: String,
    on_retry: impl Fn() + 'static,
) -> View {
    let display = app.format_plugin_error(papp, err);
    view()
        .w_full()
        .p(px(24.0))
        .items_center()
        .gap(px(10.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(icons::icon(icons::ALERT_SVG, 20.0, || theme().destructive))
        .child(
            text(title)
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(display)
                .text_size(px(11.5))
                .text_color(move || theme().muted_foreground)
                .number_of_lines(4),
        )
        .child(ui::app_button_icon(
            icons::REFRESH_SVG,
            move || app.raw("重试", "Retry"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            on_retry,
        ))
}

fn installed_view(
    app: AppStore,
    papp: PluginApp,
    on_browse_discover: impl Fn() + Copy + 'static,
) -> View {
    view().w_full().gap(px(10.0)).child(dynamic(move || {
        let loading = app.pm_installed_loading.with(|s| s.contains(&papp));
        let res = app.pm_installed.with(|m| m.get(&papp).cloned());
        let cat_opt = app.pm_catalog.with(|m| m.get(&papp).and_then(|r| r.as_ref().ok()).cloned());
        let q = app.plugin_search.get();

        match res {
            None if loading => untracked(|| {
                ui::empty_state_loading(
                    move || app.raw("正在查询已安装插件…", "Loading installed plugins…"),
                    move || app.raw("首次查询可能需要几秒，请稍候", "First query may take a moment"),
                )
            }),
            Some(Err(e)) if e == ERR_CLI_NOT_INSTALLED => untracked(|| cli_missing_state(app, papp)),
            Some(Err(e)) => untracked(|| {
                error_state(
                    app,
                    papp,
                    app.raw("读取已安装插件失败", "Failed to load installed plugins"),
                    e,
                    move || app.load_plugins_installed(papp, true),
                )
            }),
            Some(Ok(raw_list)) => {
                let enriched = match cat_opt {
                    Some(cat) => plugin_manager::enrich_installed_from_catalog(&raw_list, &cat),
                    None => raw_list,
                };
                let total = enriched.len();
                let filtered = filter_entries(&enriched, &q);
                let shown = filtered.len();
                if total == 0 {
                    return untracked(|| {
                        view()
                            .w_full()
                            .p(px(28.0))
                            .items_center()
                            .gap(px(10.0))
                            .rounded(px(12.0))
                            .bg(move || theme().card)
                            .border_1()
                            .border_color(move || theme().border)
                            .child(icons::icon(icons::PUZZLE_SVG, 22.0, || theme().muted_foreground))
                            .child(
                                text(move || app.raw("还没有安装插件", "No plugins installed yet"))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(move || {
                                    app.raw(
                                        "前往「发现」浏览官方或已添加市场的可用插件",
                                        "Browse available plugins in the Discover tab",
                                    )
                                })
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                            )
                            .child(ui::app_button(
                                move || app.raw("浏览插件市场", "Browse Discover"),
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                                on_browse_discover,
                            ))
                    });
                }
                untracked(|| {
                    view()
                        .w_full()
                        .gap(px(10.0))
                        .child(search_toolbar(app, papp, shown, total, loading))
                        .child(if filtered.is_empty() {
                            ui::empty_state(
                                icons::SEARCH_SVG,
                                move || app.raw("没有匹配的插件", "No matching plugins"),
                                move || app.raw("请尝试其他关键词", "Try a different search query"),
                            )
                        } else {
                            plugin_list_panel(app, papp, filtered, false)
                        })
                })
            }
            None => untracked(|| {
                ui::empty_state_loading(
                    move || app.raw("正在准备查询…", "Preparing…"),
                    move || app.raw("即将读取本地插件列表", "Reading local plugins"),
                )
            }),
        }
    }))
}

fn discover_view(app: AppStore, papp: PluginApp) -> View {
    view().w_full().gap(px(10.0)).child(dynamic(move || {
        let inst_res = app.pm_installed.with(|m| m.get(&papp).cloned());
        let inst_loading = app.pm_installed_loading.with(|s| s.contains(&papp));
        let cat_res = app.pm_catalog.with(|m| m.get(&papp).cloned());
        let cat_loading = app.pm_catalog_loading.with(|s| s.contains(&papp));
        let q = app.plugin_search.get();
        let page = app.plugin_discover_page.get();

        if matches!(&inst_res, Some(Err(e)) if e == ERR_CLI_NOT_INSTALLED) {
            return untracked(|| cli_missing_state(app, papp));
        }
        if cat_res.is_none() && (cat_loading || inst_loading) {
            return untracked(|| {
                ui::empty_state_loading(
                    move || app.raw("正在加载插件目录…", "Loading plugin catalog…"),
                    move || {
                        if papp == PluginApp::Codex {
                            app.raw(
                                "Codex 首次拉取官方目录可能需要 1–2 分钟（成功后会缓存）",
                                "Codex cold catalog fetch may take 1–2 min before caching",
                            )
                        } else {
                            app.raw("正在读取官方与已添加市场目录", "Fetching available plugins")
                        }
                    },
                )
            });
        }
        match cat_res {
            Some(Err(e)) if e == ERR_CLI_NOT_INSTALLED => untracked(|| cli_missing_state(app, papp)),
            Some(Err(e)) => untracked(|| {
                error_state(
                    app,
                    papp,
                    app.raw("加载插件市场目录失败", "Failed to load catalog"),
                    e,
                    move || app.load_plugins_catalog(papp, true),
                )
            }),
            Some(Ok(catalog)) => {
                let installed = inst_res
                    .and_then(|r| r.ok())
                    .unwrap_or_default();
                let available = plugin_manager::available_from_catalog(&catalog, &installed);
                let total = available.len();
                let filtered = filter_entries(&available, &q);
                let shown = filtered.len();
                if total == 0 {
                    return untracked(|| {
                        let mut box_v = view()
                            .w_full()
                            .p(px(28.0))
                            .items_center()
                            .gap(px(10.0))
                            .rounded(px(12.0))
                            .bg(move || theme().card)
                            .border_1()
                            .border_color(move || theme().border)
                            .child(icons::icon(icons::PUZZLE_SVG, 22.0, || theme().muted_foreground))
                            .child(
                                text(move || app.raw("暂无可发现的新插件", "No new plugins in catalog"))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(move || {
                                    if papp.features().marketplaces {
                                        app.raw(
                                            "可以点击「添加市场」添加 GitHub 市场源，或刷新现有市场",
                                            "Add a GitHub marketplace source or refresh existing markets",
                                        )
                                    } else {
                                        app.raw(
                                            "当前目录为空或插件已全部安装，可点击刷新重试",
                                            "Catalog is empty or all plugins are installed",
                                        )
                                    }
                                })
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                            );
                        let mut btns = view().flex_row().gap(px(8.0));
                        if papp.features().marketplaces {
                            btns = btns.child(ui::app_button_icon(
                                icons::PLUS_SVG,
                                move || app.raw("添加市场", "Add Marketplace"),
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                                move || app.pm_add_market_modal.set(Some((papp, String::new()))),
                            ));
                        }
                        if papp == PluginApp::Grok {
                            btns = btns.child(ui::app_button(
                                move || app.raw("添加 xAI 官方市场", "Add xAI Official"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    app.add_plugin_marketplace(
                                        PluginApp::Grok,
                                        "xai-org/plugin-marketplace".into(),
                                    )
                                },
                            ));
                        }
                        btns = btns.child(ui::app_button_icon(
                            icons::REFRESH_SVG,
                            move || app.raw("刷新", "Refresh"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || app.load_plugins_catalog(papp, true),
                        ));
                        box_v = box_v.child(btns);
                        box_v
                    });
                }
                let total_pages = (shown.max(1) + PAGE_SIZE - 1) / PAGE_SIZE;
                let safe_page = page.min(total_pages.saturating_sub(1));
                let slice: Vec<PluginEntry> = filtered
                    .into_iter()
                    .skip(safe_page * PAGE_SIZE)
                    .take(PAGE_SIZE)
                    .collect();
                untracked(|| {
                    view()
                        .w_full()
                        .gap(px(10.0))
                        .child(search_toolbar(app, papp, shown, total, cat_loading))
                        .child(if slice.is_empty() {
                            ui::empty_state(
                                icons::SEARCH_SVG,
                                move || app.raw("没有匹配的插件", "No matching plugins"),
                                move || app.raw("请尝试其他关键词", "Try a different search query"),
                            )
                        } else {
                            plugin_list_panel(app, papp, slice, true)
                        })
                        .child((total_pages > 1).then(|| {
                            pagination_bar(app, safe_page, total_pages, shown, move |p| {
                                app.plugin_discover_page.set(p);
                            })
                        }))
                })
            }
            None => untracked(|| {
                view()
                    .w_full()
                    .p(px(24.0))
                    .items_center()
                    .child(ui::app_button_icon(
                        icons::REFRESH_SVG,
                        move || app.raw("加载插件市场", "Load Catalog"),
                        ButtonVariant::Primary,
                        ButtonSize::Sm,
                        move || app.load_plugins_catalog(papp, true),
                    ))
            }),
        }
    }))
}

fn marketplaces_view(app: AppStore, papp: PluginApp) -> View {
    view().w_full().gap(px(10.0)).child(dynamic(move || {
        let loading = app.pm_marketplaces_loading.with(|s| s.contains(&papp));
        let res = app.pm_marketplaces.with(|m| m.get(&papp).cloned());
        match res {
            None if loading => untracked(|| {
                ui::empty_state_loading(
                    move || app.raw("正在加载市场源…", "Loading marketplaces…"),
                    move || app.raw("查询已注册的插件市场配置", "Inspecting registered marketplaces"),
                )
            }),
            Some(Err(e)) if e == ERR_CLI_NOT_INSTALLED => untracked(|| cli_missing_state(app, papp)),
            Some(Err(e)) => untracked(|| {
                error_state(
                    app,
                    papp,
                    app.raw("加载市场源失败", "Failed to load marketplaces"),
                    e,
                    move || app.load_plugin_marketplaces(papp, true),
                )
            }),
            Some(Ok(mkts)) if mkts.is_empty() => untracked(|| {
                let mut box_v = view()
                    .w_full()
                    .p(px(28.0))
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(12.0))
                    .bg(move || theme().card)
                    .border_1()
                    .border_color(move || theme().border)
                    .child(icons::icon(icons::PUZZLE_SVG, 22.0, || theme().muted_foreground))
                    .child(
                        text(move || app.raw("还没有添加自定义市场源", "No custom marketplaces yet"))
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(app.raw(
                            &format!("{} 仍会显示内置目录；你也可以添加 GitHub 仓库或本地目录市场。", papp.display_name()),
                            &format!("{} still shows built-in catalogs; add a GitHub repo or local directory market.", papp.display_name()),
                        ))
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                    );
                let mut btns = view().flex_row().gap(px(8.0)).child(ui::app_button_icon(
                    icons::PLUS_SVG,
                    move || app.raw("添加市场", "Add Marketplace"),
                    ButtonVariant::Primary,
                    ButtonSize::Sm,
                    move || app.pm_add_market_modal.set(Some((papp, String::new()))),
                ));
                if papp == PluginApp::Grok {
                    btns = btns.child(ui::app_button(
                        move || app.raw("一键添加 xAI 官方市场", "Add xAI Official"),
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || {
                            app.add_plugin_marketplace(
                                PluginApp::Grok,
                                "xai-org/plugin-marketplace".into(),
                            )
                        },
                    ));
                }
                box_v = box_v.child(btns);
                box_v
            }),
            Some(Ok(mkts)) => {
                let page = app.plugin_market_page.get();
                let total = mkts.len();
                let total_pages = (total.max(1) + PAGE_SIZE - 1) / PAGE_SIZE;
                let safe_page = page.min(total_pages.saturating_sub(1));
                let slice: Vec<PluginMarketplace> = mkts
                    .into_iter()
                    .skip(safe_page * PAGE_SIZE)
                    .take(PAGE_SIZE)
                    .collect();
                untracked(|| {
                    let mut card = ui::card().p(px(0.0)).gap(px(0.0)).overflow_hidden();
                    for (idx, m) in slice.into_iter().enumerate() {
                        let m_name = m.name.clone();
                        let sub = if !m.source.is_empty() {
                            m.source.clone()
                        } else {
                            m.location.clone().unwrap_or_default()
                        };
                        let busy_key = format!("{}::mkt:{}", papp.key(), m.name);
                        let is_busy = move || app.pm_busy_keys.with(|s| s.contains(&busy_key));
                        card = card.child(
                            view()
                                .w_full()
                                .px(px(14.0))
                                .py(px(11.0))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .style_when(move || idx > 0, |s| {
                                    s.border_t_1().border_color(move || theme().border)
                                })
                                .hover(|s| s.bg(ut::row_hover))
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .gap(px(2.0))
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    text(m.name)
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(move || theme().foreground),
                                                )
                                                .child((!m.removable).then(|| {
                                                    ui::badge(app.raw("内置", "Built-in"), BadgeTone::Neutral)
                                                })),
                                        )
                                        .child(
                                            text(sub)
                                                .text_size(px(11.0))
                                                .text_color(move || theme().muted_foreground)
                                                .number_of_lines(1),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(when(is_busy, move || {
                                            icons::spinner(13.0, || theme().muted_foreground)
                                        }))
                                        .child(m.removable.then(|| {
                                            ui::app_compact_action_pill(
                                                icons::TRASH_SVG,
                                                move || app.raw("移除", "Remove"),
                                                true,
                                                move || {
                                                    app.confirm_modal.set(Some(ConfirmModal {
                                                        title: app.raw("移除市场源", "Remove Marketplace"),
                                                        message: app.raw(
                                                            &format!("确定移除市场「{m_name}」？从该市场安装的插件可能会被一并卸载。"),
                                                            &format!("Remove marketplace \"{m_name}\"? Plugins from it may also be uninstalled."),
                                                        ),
                                                        action: ConfirmAction::RemovePluginMarketplace(
                                                            papp,
                                                            m_name.clone(),
                                                        ),
                                                    }));
                                                },
                                            )
                                        })),
                                ),
                        );
                    }
                    view()
                        .w_full()
                        .gap(px(10.0))
                        .child(card)
                        .child((total_pages > 1).then(|| {
                            pagination_bar(app, safe_page, total_pages, total, move |p| {
                                app.plugin_market_page.set(p);
                            })
                        }))
                })
            }
            None => untracked(|| {
                view().w_full().items_center().p(px(20.0)).child(ui::app_button(
                    move || app.raw("加载市场源", "Load Marketplaces"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || app.load_plugin_marketplaces(papp, true),
                ))
            }),
        }
    }))
}

fn plugin_list_panel(
    app: AppStore,
    papp: PluginApp,
    entries: Vec<PluginEntry>,
    discover: bool,
) -> View {
    let feats = papp.features();
    let mut card = ui::card().p(px(0.0)).gap(px(0.0)).overflow_hidden();

    for (idx, entry) in entries.into_iter().enumerate() {
        let busy_key = format!("{}::{}", papp.key(), entry.id);
        let is_busy_memo = computed(move || app.pm_busy_keys.with(|s| s.contains(&busy_key)));
        let is_busy = move || is_busy_memo.get();
        let label = entry.label().to_string();
        let mkt_suffix = (!entry.marketplace.is_empty()).then(|| format!("@{}", entry.marketplace));
        let is_builtin = entry.installed && entry.manageable && !entry.removable;
        let is_ro_scope = entry.installed && !entry.manageable && entry.scope.is_some();
        let scope_badge = is_ro_scope.then(|| {
            let sc = entry.scope.clone().unwrap_or_default();
            app.raw(&format!("{sc} 范围"), &format!("{sc} scope"))
        });

        let entry_toggle = entry.clone();
        let entry_update = entry.clone();
        let entry_install = entry.clone();
        let del_id = entry.id.clone();
        let del_lbl = label.clone();

        let mut meta_row = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                text(label)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
            )
            .child(mkt_suffix.map(|s| {
                text(s)
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground)
            }))
            .child(
                entry
                    .version
                    .clone()
                    .map(|v| ui::badge(compact_version_label(&v), BadgeTone::Accent)),
            )
            .child(is_builtin.then(|| ui::badge(app.raw("内置", "Built-in"), BadgeTone::Neutral)))
            .child(scope_badge.map(|s| ui::badge(s, BadgeTone::Warning)));
        for cap in entry.capabilities.iter().take(4) {
            meta_row = meta_row.child(ui::badge(cap.clone(), BadgeTone::Neutral));
        }

        let left = view()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(3.0))
            .child(meta_row)
            .child(entry.description.clone().map(|d| {
                text(d)
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground)
                    .number_of_lines(1)
            }))
            .child(entry.project_path.clone().map(|pp| {
                text(pp)
                    .text_size(px(10.5))
                    .text_color(move || theme().muted_foreground)
                    .number_of_lines(1)
            }));

        let right = if discover {
            if entry.installable {
                view()
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(6.0))
                    .child(when(is_busy, move || {
                        icons::spinner(13.0, || theme().primary)
                    }))
                    .child(ui::app_compact_action_pill(
                        icons::DOWNLOAD_SVG,
                        move || {
                            if is_busy() {
                                app.raw("安装中…", "Installing…")
                            } else {
                                app.raw("安装", "Install")
                            }
                        },
                        false,
                        move || {
                            if feats.confirm_install {
                                app.pm_confirm_install.set(Some((papp, entry_install.clone())));
                            } else {
                                app.install_plugin_entry(papp, entry_install.clone());
                            }
                        },
                    ))
            } else {
                view()
                    .flex_shrink_0()
                    .child(
                        text(app.raw("不可安装", "Unavailable"))
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                    )
            }
        } else {
            let enabled = entry.enabled;
            view()
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.0))
                .child(when(is_busy, move || {
                    icons::spinner(13.0, || theme().muted_foreground)
                }))
                .child(
                    ui::app_switch_sm(
                        move || enabled,
                        "Toggle plugin enabled",
                        move |next| app.toggle_plugin_enabled(papp, entry_toggle.clone(), next),
                    )
                    .disabled(move || is_busy() || !entry.manageable),
                )
                .child((feats.update && entry.removable).then(|| {
                    ui::app_icon_button_tip(
                        icons::REFRESH_SVG,
                        "Update plugin",
                        move || app.raw("更新", "Update"),
                        false,
                        move || app.update_plugin_entry(papp, entry_update.clone()),
                    )
                }))
                .child(entry.removable.then(|| {
                    ui::app_icon_button_tip(
                        icons::TRASH_SVG,
                        "Uninstall plugin",
                        move || app.raw("卸载", "Uninstall"),
                        true,
                        move || {
                            let msg = if papp == PluginApp::Claude {
                                app.raw(
                                    &format!("确定卸载「{del_lbl}」？数据目录将保留，但若这是最后一份安装，其选项与凭据会被删除。"),
                                    &format!("Uninstall \"{del_lbl}\"? Data is kept unless this is the last installation."),
                                )
                            } else {
                                app.raw(
                                    &format!("确定卸载插件「{del_lbl}」？"),
                                    &format!("Uninstall plugin \"{del_lbl}\"?"),
                                )
                            };
                            app.confirm_modal.set(Some(ConfirmModal {
                                title: app.raw("卸载插件", "Uninstall Plugin"),
                                message: msg,
                                action: ConfirmAction::UninstallPlugin(papp, del_id.clone(), del_lbl.clone()),
                            }));
                        },
                    )
                }))
        };

        card = card.child(
            view()
                .w_full()
                .px(px(14.0))
                .py(px(11.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .style_when(move || idx > 0, |s| {
                    s.border_t_1().border_color(move || theme().border)
                })
                .hover(|s| s.bg(ut::row_hover))
                .child(left)
                .child(right),
        );
    }
    card
}

fn pagination_bar(
    app: AppStore,
    page: usize,
    total_pages: usize,
    total: usize,
    on_page: impl Fn(usize) + Copy + 'static,
) -> View {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(4.0))
        .child(
            text(app.raw(
                &format!("共 {total} 条 · 第 {} / {total_pages} 页", page + 1),
                &format!("Total: {total} · Page {} / {total_pages}", page + 1),
            ))
            .text_size(px(11.5))
            .text_color(move || theme().muted_foreground),
        )
        .child(
            view()
                .flex_row()
                .gap(px(6.0))
                .child(
                    ui::app_button(
                        move || app.raw("上一页", "Prev"),
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || {
                            if page > 0 {
                                on_page(page - 1);
                            }
                        },
                    )
                    .disabled(move || page == 0),
                )
                .child(
                    ui::app_button(
                        move || app.raw("下一页", "Next"),
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || {
                            if page + 1 < total_pages {
                                on_page(page + 1);
                            }
                        },
                    )
                    .disabled(move || page + 1 >= total_pages),
                ),
        )
}

pub fn plugins_modals_overlay(app: AppStore) -> impl IntoElement {
    view()
        .w(px(0.0))
        .h(px(0.0))
        .child(add_marketplace_modal(app))
        .child(confirm_install_modal(app))
}

fn add_marketplace_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.pm_add_market_modal.with(Option::is_some),
        move || {
            let papp = app
                .pm_add_market_modal
                .with_untracked(|m| m.as_ref().map(|(a, _)| *a).unwrap_or(PluginApp::Claude));
            let busy_key = format!("{}::mkt:add", papp.key());
            let is_busy_memo = computed(move || app.pm_busy_keys.with(|s| s.contains(&busy_key)));
            let is_busy = move || is_busy_memo.get();

            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(ui::field_group(
                    move || app.raw("市场来源（GitHub owner/repo、Git URL 或无空格本地路径）", "Marketplace Source"),
                    ui::app_input(
                        move || {
                            app.pm_add_market_modal
                                .with(|m| m.as_ref().map(|(_, s)| s.clone()).unwrap_or_default())
                        },
                        "owner/repo",
                        move |v| {
                            app.pm_add_market_modal.update(|m| {
                                if let Some((_, s)) = m.as_mut() {
                                    *s = v.to_owned();
                                }
                            });
                        },
                    )
                    .test_id("plugins-add-market-input")
                    .on_submit(move |_: &str| {
                        let src = app
                            .pm_add_market_modal
                            .with_untracked(|m| m.as_ref().map(|(_, s)| s.clone()).unwrap_or_default());
                        app.add_plugin_marketplace(papp, src);
                    }),
                ))
                .child((papp == PluginApp::Grok).then(|| {
                    view().flex_row().items_center().gap(px(8.0)).child(ui::app_button(
                        move || app.raw("填入 xAI 官方市场 (xai-org/plugin-marketplace)", "Use xai-org/plugin-marketplace"),
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || {
                            app.pm_add_market_modal.update(|m| {
                                if let Some((_, s)) = m.as_mut() {
                                    *s = "xai-org/plugin-marketplace".into();
                                }
                            });
                        },
                    ))
                }))
                .child(when(is_busy, move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(icons::spinner(13.0, || theme().primary))
                        .child(
                            text(move || {
                                app.raw(
                                    "正在克隆/注册市场，可关闭窗口在后台继续",
                                    "Adding marketplace… You may close this dialog to continue in background",
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                        )
                }));

            ui::modal_dialog(
                "plugins-add-market-dialog",
                move || {
                    app.raw(
                        &format!("添加 {} 市场源", papp.display_name()),
                        &format!("Add {} Marketplace", papp.display_name()),
                    )
                },
                500.0,
                320.0,
                move || app.pm_add_market_modal.set(None),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || {
                            if is_busy() {
                                app.raw("关闭", "Close")
                            } else {
                                app.raw("取消", "Cancel")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.pm_add_market_modal.set(None),
                    ))
                    .child(
                        ui::app_button_loading(
                            move || app.raw("添加", "Add"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            is_busy,
                            move || {
                                let src = app.pm_add_market_modal.with_untracked(|m| {
                                    m.as_ref().map(|(_, s)| s.clone()).unwrap_or_default()
                                });
                                app.add_plugin_marketplace(papp, src);
                            },
                        )
                        .test_id("plugins-add-market-confirm"),
                    ),
            )
        },
    )
}

fn confirm_install_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.pm_confirm_install.with(Option::is_some),
        move || {
            let Some((papp, entry)) = app.pm_confirm_install.get_untracked() else {
                return view();
            };
            let id_disp = entry.id.clone();
            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(
                    text(app.raw(
                        &format!("即将以当前用户权限为 {} 安装以下插件：", papp.display_name()),
                        &format!("This will install the following plugin for {} with your user permissions:", papp.display_name()),
                    ))
                    .text_size(px(12.5))
                    .text_color(move || theme().secondary),
                )
                .child(
                    view()
                        .w_full()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(
                            text(id_disp)
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(
                    text(move || {
                        app.raw(
                            "仅安装来自可信来源的插件或扩展包。",
                            "Only install plugins or packages from sources you trust.",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(ut::warning),
                );

            view().child(ui::modal_dialog(
                "plugins-confirm-install-dialog",
                move || app.raw("确认安装插件", "Confirm Plugin Install"),
                440.0,
                280.0,
                move || app.pm_confirm_install.set(None),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.pm_confirm_install.set(None),
                    ))
                    .child(ui::app_button(
                        move || app.raw("信任并安装", "Trust & Install"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || {
                            let picked = entry.clone();
                            app.pm_confirm_install.set(None);
                            app.install_plugin_entry(papp, picked);
                        },
                    )),
            ))
        },
    )
}

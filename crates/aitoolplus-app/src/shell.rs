//! Main desktop shell: left sidebar + top contextual bar + content viewport + global overlays.

use aitoolplus_core::ToolId;
use nsh_base::{TextViewPart, TextViewParts, button, theme};
use nsh_core::element::desktop::title_bar as window_title_bar;
use nsh_core::platform::Os;
use nsh_core::prelude::*;

use crate::pages;
use crate::store::{AntigravityPageTab, AppStore, ConfirmAction, Page};
use crate::ui::{self, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn shell(app: AppStore) -> impl IntoElement {
    // Global proportional Apple-style Markdown typography for all `ui::app_markdown_view` instances.
    provide_context(
        TextViewParts::new()
            .part(TextViewPart::Heading1, |s| {
                s.text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Heading2, |s| {
                s.text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Heading3, |s| {
                s.text_size(px(13.0))
                    .line_height(px(19.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Heading4, |s| {
                s.text_size(px(13.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Heading5, |s| {
                s.text_size(px(13.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Heading6, |s| {
                s.text_size(px(12.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().secondary)
            })
            .part(TextViewPart::Paragraph, |s| {
                s.text_size(px(13.0))
                    .line_height(px(20.0))
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Code, |s| {
                s.text_size(px(12.0))
                    .px(px(4.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(ut::row_hover)
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::CodeBlock, |s| {
                s.p(px(12.0))
                    .rounded(px(8.0))
                    .bg(move || theme().card)
                    .border_1()
                    .border_color(move || theme().border)
            })
            .part(TextViewPart::CodeBlockCode, |s| {
                s.text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(move || theme().foreground)
            })
            .part(TextViewPart::Link, |s| {
                s.text_color(move || theme().primary)
            })
            .part(TextViewPart::Blockquote, |s| {
                s.pl(px(12.0))
                    .border_l_1()
                    .border_color(move || theme().border)
                    .text_color(move || theme().secondary)
            }),
    );

    // Hydrate active page data on window mount (gateway & usage worker start once in App()).
    if !app.usage_sidebar_today_items.with_untracked(Vec::is_empty) {
        app.refresh_today_usage_summary();
    }
    match untracked(|| app.page()) {
        Page::Usage => app.catch_up_usage_if_due(true),
        Page::Antigravity => app.catch_up_antigravity_if_due(),
        Page::Apps => app.refresh_local_env(),
        Page::Settings => app.refresh_backup_files(),
        _ => {}
    }

    view()
        .flex_1()
        .flex_row()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(when(
            move || !app.sidebar_collapsed.get(),
            move || sidebar(app),
        ))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let in_session = app.open_session.with(Option::is_some);
                    untracked(|| {
                        if in_session {
                            compact_window_bar(app)
                        } else {
                            topbar(app)
                        }
                    })
                }))
                .child(
                    view()
                        .test_id("page-content")
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .child(dynamic(move || {
                            if let Some((_, meta)) = app.open_session.get() {
                                return untracked(|| {
                                    pages::session_detail::render_session_detail(app, meta)
                                        .key("session-detail")
                                });
                            }
                            let page = app.page();
                            untracked(|| pages::render_page(app, page).key(format!("page-{}", page.key())))
                        })),
                ),
        )
        .child(pages::tool_page::provider_dialog_overlay(app))
        .child(pages::tool_page::prompt_dialog_overlay(app))
        .child(pages::tool_page::runtime_edit_overlay(app))
        .child(pages::tool_page::sessions_modals_overlay(app))
        .child(pages::antigravity_page::antigravity_modals_overlay(app))
        .child(pages::usage_page::usage_modals_overlay(app))
        .child(pages::gateway_page::gateway_modals_overlay(app))
        .child(pages::mcp_page::mcp_modals_overlay(app))
        .child(pages::skills_page::skills_modals_overlay(app))
        .child(pages::plugins_page::plugins_modals_overlay(app))
        .child(pages::settings_page::ai_agent_history_modal_overlay(app))
        .child(confirm_dialog_overlay(app))
        .child(when(
            move || app.toast_message().is_some(),
            move || {
                ui::toast_bar(
                    move || {
                        app.toast_message()
                            .map(|t| t.text)
                            .unwrap_or_default()
                    },
                    move || app.toast_message().is_some_and(|t| t.is_error),
                    move || app.dismiss_toast(),
                )
            },
        ))
}

fn sidebar(app: AppStore) -> impl IntoElement {
    let is_macos = os() == Os::MacOs;
    let sb = view()
        .test_id("sidebar")
        .w(px(200.0))
        .flex_shrink_0()
        .border_r_1()
        .border_color(move || theme().sidebar_border);
    #[cfg(target_os = "macos")]
    let sb = sb.bg(move || theme().sidebar.opacity(0.72));
    #[cfg(not(target_os = "macos"))]
    let sb = sb.bg(move || theme().sidebar);
    let sb = if is_macos {
        sb.child(
            view()
                .test_id("sidebar-traffic-bar")
                .h(px(48.0))
                .pl(move || px((window_title_bar().left.0 + 8.0).max(78.0)))
                .pr(px(12.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .justify_end()
                .window_drag(true)
                .child(sidebar_toggle_button(app)),
        )
        .child(
            view()
                .test_id("sidebar-brand")
                .h(px(34.0))
                .px(px(14.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .border_b_1()
                .border_color(move || theme().sidebar_border)
                .window_drag(true)
                .child(
                    image(icons::app_icon())
                        .test_id("sidebar-brand-icon")
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex_shrink_0(),
                )
                .child(
                    text("AI ToolPlus")
                        .test_id("sidebar-brand-text")
                        .text_size(px(14.0))
                        .line_height(ui::safe_line_height(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().sidebar_foreground)
                        .number_of_lines(1),
                ),
        )
    } else {
        sb.child(
            view()
                .test_id("sidebar-brand")
                .h(px(48.0))
                .pl(move || px((window_title_bar().left.0 + 12.0).max(20.0)))
                .pr(px(14.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .border_b_1()
                .border_color(move || theme().sidebar_border)
                .window_drag(true)
                .child(
                    image(icons::app_icon())
                        .test_id("sidebar-brand-icon")
                        .size(px(20.0))
                        .rounded(px(5.0))
                        .flex_shrink_0(),
                )
                .child(
                    text("AI ToolPlus")
                        .test_id("sidebar-brand-text")
                        .text_size(px(16.0))
                        .line_height(ui::safe_line_height(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().sidebar_foreground)
                        .number_of_lines(1),
                ),
        )
    };
    sb
        .child(
            scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
                view()
                    .w_full()
                    .py(px(8.0))
                    .gap(px(2.0))
                    .child(sidebar_group(move || app.tr("layout.coding_tools")))
                    .child(dynamic(move || {
                        app.visible_tools.with(|_| ());
                        untracked(|| build_tool_nav_items(app))
                    }))
                    .child(sidebar_group(move || app.tr("layout.shared_resources")))
                    .child(sidebar_item(app, Page::Gateway))
                    .child(sidebar_item(app, Page::Mcp))
                    .child(sidebar_item(app, Page::Skills))
                    .child(sidebar_item(app, Page::Usage)),
            ),
        )
        .child(when(
            move || !app.usage_sidebar_today_items.with(Vec::is_empty),
            move || sidebar_today_widget(app),
        ))
        .child(
            view()
                .test_id("sidebar-footer")
                .px(px(8.0))
                .py(px(8.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .border_t_1()
                .border_color(move || theme().sidebar_border)
                .child(sidebar_footer_item(
                    app,
                    Page::Apps,
                    icons::LAYOUT_GRID_SVG,
                    move || app.tr("layout.apps"),
                    move || {
                        app.local_env_tools.with(|list| {
                            list.iter().any(|s| {
                                s.version
                                    .as_deref()
                                    .zip(s.latest_version.as_deref())
                                    .is_some_and(|(l, r)| aitoolplus_core::local_env::update_available(l, r))
                            })
                        })
                    },
                ))
                .child(sidebar_footer_item(
                    app,
                    Page::Settings,
                    icons::SETTINGS_SVG,
                    move || app.tr("layout.settings"),
                    move || {
                        app.update_info.with(|u| {
                            u.as_ref().is_some_and(|info| info.update_available)
                        })
                    },
                )),
        )
}

fn build_tool_nav_items(app: AppStore) -> View {
    let mut col = view().w_full().gap(px(2.0));
    let show_ag = app.is_tool_visible("antigravity");
    let mut ag_rendered = false;

    for tool in ToolId::ALL {
        if !app.is_tool_visible(tool.key()) {
            continue;
        }
        col = col.child(sidebar_item(app, Page::Tool(tool)));
        if tool == ToolId::Codex && show_ag {
            col = col.child(sidebar_item(app, Page::Antigravity));
            ag_rendered = true;
        }
    }
    if show_ag && !ag_rendered {
        col = col.child(sidebar_item(app, Page::Antigravity));
    }
    col
}

fn sidebar_group(label: impl Fn() -> SharedString + 'static) -> impl IntoElement {
    view()
        .px(px(16.0))
        .pt(px(16.0))
        .pb(px(4.0))
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(ui::safe_line_height(11.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().muted_foreground)
                .number_of_lines(1),
        )
}

fn sidebar_item(app: AppStore, page: Page) -> impl IntoElement {
    let is_active = move || app.page() == page;
    let icon_markup = match page {
        Page::Tool(tool) => icons::tool_icon(tool),
        Page::Antigravity => icons::GEMINI_SVG,
        Page::Gateway => icons::SERVER_SVG,
        Page::Mcp => icons::MCP_SVG,
        Page::Skills => icons::LAYERS_SVG,
        Page::Usage => icons::BAR_CHART_SVG,
        Page::Apps => icons::LAYOUT_GRID_SVG,
        Page::Settings => icons::SETTINGS_SVG,
    };
    let label_fn = move || match page {
        Page::Tool(tool) => app.tool_name(tool),
        Page::Antigravity => app.tr("layout.antigravity"),
        Page::Gateway => app.raw("本地网关", "Gateway"),
        Page::Mcp => app.tr("layout.mcp_servers"),
        Page::Skills => app.tr("layout.skills"),
        Page::Usage => app.tr("layout.usage"),
        Page::Apps => app.tr("layout.apps"),
        Page::Settings => app.tr("layout.settings"),
    };

    button()
        .test_id(&format!("nav-{}", page.key()))
        .selected(is_active)
        .on_press(move || app.navigate(page))
        .h(px(32.0))
        .mx(px(8.0))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(8.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .bg(move || {
            if is_active() {
                ut::row_selected()
            } else {
                nsh_core::element::AdaptiveColor::TRANSPARENT
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if is_active() {
                    ut::row_selected()
                } else {
                    ut::row_hover()
                }
            })
        })
        .active(|s| s.bg(ut::row_selected).scale(0.985))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(
            view()
                .size(px(20.0))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .child(icons::icon(icon_markup, 16.0, move || {
                    if is_active() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                })),
        )
        .child(
            text(label_fn)
                .test_id(&format!("nav-label-{}", page.key()))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .line_height(ui::safe_line_height(13.0))
                .font_weight(FontWeight::NORMAL)
                .style_when(is_active, |s| s.font_weight(FontWeight::SEMIBOLD))
                .text_color(move || {
                    if is_active() {
                        theme().sidebar_foreground
                    } else {
                        theme().secondary
                    }
                })
                .number_of_lines(1),
        )
}

fn sidebar_footer_item(
    app: AppStore,
    page: Page,
    icon_markup: &'static str,
    label: impl Fn() -> SharedString + 'static,
    has_dot: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let is_active = move || app.page() == page;
    let mut btn = button()
        .test_id(&format!("nav-{}", page.key()))
        .selected(is_active)
        .on_press(move || app.navigate(page))
        .flex_1()
        .min_w(px(0.0))
        .h(px(32.0))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(8.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .bg(move || {
            if is_active() {
                ut::row_selected()
            } else {
                nsh_core::element::AdaptiveColor::TRANSPARENT
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if is_active() {
                    ut::row_selected()
                } else {
                    ut::row_hover()
                }
            })
        })
        .active(|s| s.bg(ut::row_selected).scale(0.985))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(
            view()
                .relative()
                .flex_shrink_0()
                .child(icons::icon(icon_markup, 14.0, move || {
                    if is_active() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                }))
                .child(when(has_dot, move || {
                    view()
                        .absolute()
                        .top(px(-2.0))
                        .right(px(-3.0))
                        .size(px(6.0))
                        .rounded_full()
                        .bg(move || theme().destructive)
                })),
        )
        .child(
            text(label)
                .test_id(&format!("nav-label-{}", page.key()))
                .text_size(px(12.0))
                .line_height(ui::safe_line_height(12.0))
                .font_weight(FontWeight::NORMAL)
                .style_when(is_active, |s| s.font_weight(FontWeight::SEMIBOLD))
                .text_color(move || {
                    if is_active() {
                        theme().sidebar_foreground
                    } else {
                        theme().secondary
                    }
                })
                .number_of_lines(1),
        );
    if page == Page::Apps {
        btn = btn.tooltip(ui::app_tooltip(move || {
            if has_dot() {
                app.raw("有可用 CLI 工具更新", "CLI updates available")
            } else {
                app.tr("layout.apps")
            }
        }));
    } else if page == Page::Settings {
        btn = btn.tooltip(ui::app_tooltip(move || {
            if has_dot() {
                app.raw("发现应用新版本", "App update available")
            } else {
                app.tr("layout.settings")
            }
        }));
    }
    btn
}

fn sidebar_today_widget(app: AppStore) -> impl IntoElement {
    use crate::pages::usage_page::format::{
        currency_and_rate, format_comma_u64, format_hit_rate, format_money_compact,
        format_tokens_locale,
    };

    let rows = dynamic(move || {
        let items = app.usage_sidebar_today_items.get();
        let summary_opt = app.usage_today_summary.get();
        let (meta, rate) = currency_and_rate(app);
        let lang = app.language();

        let mut col = view().w_full().flex_row().items_center().gap(px(8.0));
        for key in items.into_iter().take(2) {
            let (label, value) = match key.as_str() {
                "cost" => {
                    let v = summary_opt
                        .as_ref()
                        .and_then(|s| s.total_cost.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    (
                        app.raw("费用", "Cost"),
                        SharedString::from(format_money_compact(v, meta, rate)),
                    )
                }
                "tokens" => {
                    let v = summary_opt.as_ref().map_or(0, |s| s.real_total_tokens);
                    (
                        SharedString::from("Tokens"),
                        SharedString::from(format_tokens_locale(v, lang)),
                    )
                }
                "requests" => {
                    let v = summary_opt.as_ref().map_or(0, |s| s.total_requests);
                    (
                        app.raw("请求", "Reqs"),
                        SharedString::from(format_comma_u64(v)),
                    )
                }
                "hitRate" => {
                    let v = summary_opt.as_ref().map_or(0.0, |s| {
                        let denom =
                            s.total_input_tokens + s.total_cache_creation_tokens + s.total_cache_read_tokens;
                        if denom == 0 {
                            0.0
                        } else {
                            s.total_cache_read_tokens as f64 / denom as f64
                        }
                    });
                    (
                        app.raw("命中率", "Cache"),
                        SharedString::from(format_hit_rate(v)),
                    )
                }
                _ => continue,
            };
            col = col.child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap(px(1.0))
                    .child(
                        text(label)
                            .text_size(px(11.0))
                            .line_height(ui::safe_line_height(11.0))
                            .text_color(move || theme().muted_foreground)
                            .number_of_lines(1),
                    )
                    .child(
                        text(value)
                            .font_family(ui::mono_font_family())
                            .text_size(px(12.0))
                            .line_height(ui::safe_line_height(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().sidebar_foreground)
                            .number_of_lines(1),
                    ),
            );
        }
        col
    });

    button()
        .test_id("sidebar-today-usage")
        .on_press(move || app.navigate(Page::Usage))
        .mx(px(8.0))
        .mb(px(8.0))
        .px(px(12.0))
        .py(px(8.0))
        .gap(px(4.0))
        .flex_shrink_0()
        .flex_col()
        .items_start()
        .rounded(px(8.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .hover(|s| s.bg(ut::row_hover))
        .active(|s| s.bg(ut::row_selected))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || app.raw("今日用量", "Today"))
                        .text_size(px(11.0))
                        .line_height(ui::safe_line_height(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(icons::icon(icons::CHEVRON_RIGHT_SVG, 11.0, || {
                    theme().muted_foreground
                })),
        )
        .child(rows)
}

fn sidebar_toggle_button(app: AppStore) -> impl IntoElement {
    ui::app_icon_button_tip(
        icons::SIDEBAR_LEFT_SVG,
        "Toggle sidebar",
        move || {
            let k = if os() == Os::MacOs { "⌘B" } else { "Ctrl+B" };
            if app.sidebar_collapsed.get() {
                app.raw(&format!("展开侧边栏 ({k})"), &format!("Show Sidebar ({k})"))
            } else {
                app.raw(&format!("收起侧边栏 ({k})"), &format!("Hide Sidebar ({k})"))
            }
        },
        false,
        move || app.toggle_sidebar(),
    )
    .test_id("sidebar-toggle")
}

fn compact_window_bar(app: AppStore) -> View {
    let is_macos = os() == Os::MacOs;
    let bar = view()
        .test_id("topbar")
        .h(px(48.0))
        .w_full()
        .pl(move || {
            if app.sidebar_collapsed.get() {
                let min_left = if is_macos { 84.0 } else { 16.0 };
                px((window_title_bar().left.0 + 12.0).max(min_left))
            } else {
                px(16.0)
            }
        })
        .pr(move || px(window_title_bar().right.0.max(16.0)))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .bg(move || theme().background)
        .border_b_1()
        .border_color(move || theme().sidebar_border)
        .window_drag(true);
    if is_macos {
        bar.child(when(
            move || app.sidebar_collapsed.get(),
            move || sidebar_toggle_button(app),
        ))
    } else {
        bar.child(sidebar_toggle_button(app))
    }
}

fn topbar(app: AppStore) -> View {
    let is_macos = os() == Os::MacOs;
    let title_fn = move || match app.page() {
        Page::Tool(tool) => app.tool_name(tool),
        Page::Antigravity => match app.ag_tab.get() {
            AntigravityPageTab::Sessions => app.tr("layout.antigravity_sessions"),
            AntigravityPageTab::Plugins => app.raw("Antigravity 插件", "Antigravity Plugins"),
            AntigravityPageTab::Accounts => app.tr("layout.antigravity_accounts"),
        },
        Page::Gateway => app.raw("本地代理网关", "Local Gateway"),
        Page::Mcp => app.tr("layout.mcp_servers"),
        Page::Skills => app.tr("layout.skills"),
        Page::Usage => app.tr("layout.usage"),
        Page::Apps => app.tr("local_env.local_environment"),
        Page::Settings => app.tr("layout.settings"),
    };

    let left_group = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(10.0));
    let left_group = if is_macos {
        left_group.child(when(
            move || app.sidebar_collapsed.get(),
            move || sidebar_toggle_button(app),
        ))
    } else {
        left_group.child(sidebar_toggle_button(app))
    };

    view()
        .test_id("topbar")
        .h(px(48.0))
        .pl(move || {
            if app.sidebar_collapsed.get() {
                let min_left = if is_macos { 84.0 } else { 16.0 };
                px((window_title_bar().left.0 + 12.0).max(min_left))
            } else {
                px(16.0)
            }
        })
        .pr(move || px(window_title_bar().right.0.max(16.0)))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .bg(move || theme().background)
        .border_b_1()
        .border_color(move || theme().sidebar_border)
        .window_drag(true)
        .child(
            left_group
                .child(
                    text(title_fn)
                        .test_id("topbar-title")
                        .text_size(px(15.0))
                        .line_height(ui::safe_line_height(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                )
                .child(when(
                    move || app.proxy_active.get(),
                    move || {
                        ui::status_dot_badge(
                            move || app.tr("layout.proxy_active"),
                            ut::success,
                        )
                    },
                )),
        )
}

fn confirm_dialog_overlay(app: AppStore) -> impl IntoElement {
    when(
        move || app.confirm_modal.with(Option::is_some),
        move || {
            let title = move || {
                app.confirm_modal
                    .with(|c| c.as_ref().map(|m| m.title.clone()).unwrap_or_default())
            };
            let message = move || {
                app.confirm_modal
                    .with(|c| c.as_ref().map(|m| m.message.clone()).unwrap_or_default())
            };
            ui::modal_dialog(
                "confirm-dialog",
                title,
                420.0,
                260.0,
                move || app.dismiss_confirm_modal(),
                text(message)
                    .text_size(px(13.0))
                    .text_color(move || theme().secondary),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.dismiss_confirm_modal(),
                    ))
                    .child(dynamic(move || {
                        let action_kind = app.confirm_modal.with(|c| {
                            c.as_ref().map(|m| match &m.action {
                                ConfirmAction::RestoreBackup(_)
                                | ConfirmAction::RestoreSkillsToPlain => 1u8,
                                ConfirmAction::OverwriteImportSkillDir(_)
                                | ConfirmAction::OverwriteInstallSkillZip(_)
                                | ConfirmAction::OverwriteGitSkills { .. } => 3u8,
                                _ => 0u8,
                            })
                        });
                        let (label, variant) = match action_kind {
                            Some(1) => (app.raw("确认恢复", "Restore"), ButtonVariant::Primary),
                            Some(2) => (app.raw("立即清理", "Clean Up"), ButtonVariant::Danger),
                            Some(3) => (app.raw("确认覆盖", "Overwrite"), ButtonVariant::Primary),
                            _ => (app.raw("确认删除", "Delete"), ButtonVariant::Danger),
                        };
                        untracked(|| {
                            ui::app_button(
                                label,
                                variant,
                                ButtonSize::Md,
                                move || app.execute_confirm(),
                            )
                        })
                    })),
            )
        },
    )
}

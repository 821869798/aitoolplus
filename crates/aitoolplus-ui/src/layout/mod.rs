//! Left sidebar navigation + top contextual bar for the main window.
//! Architectural layout matching Sonora, Pure-Clash and NavOp.

use gpui::{Context, IntoElement, SharedString, div, prelude::*, px};
use gpui_kit::base::InteractiveElementExt as _;

use crate::pages::Page;
use crate::workspace::Workspace;

impl Workspace {
    /// Left sidebar: brand header + coding tools + shared resources + docked settings.
    pub(crate) fn sidebar(&self, window: &gpui::Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = &self.theme;
        let i = &self.i18n;

        // 1. Top Brand Header (draggable titlebar extension)
        let macos_traffic_lights = cfg!(target_os = "macos") && !window.is_fullscreen();
        let linux_csd = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), gpui::Decorations::Client { .. });

        let brand = div()
            .id("sidebar-brand")
            .h(px(48.0))
            .flex()
            .items_center()
            .when(macos_traffic_lights, |s| s.pl(px(80.0)).pr(px(12.0)))
            .when(!macos_traffic_lights, |s| s.px(px(20.0)))
            .border_b_1()
            .border_color(t.sidebar_border)
            .window_control_area(gpui::WindowControlArea::Drag)
            .when(cfg!(target_os = "macos"), |s| {
                s.on_double_click(|_, window, _| window.titlebar_double_click())
            })
            .when(linux_csd, |s| {
                s.on_mouse_down(gpui::MouseButton::Left, |ev, window, _| {
                    if ev.click_count == 1 {
                        window.start_window_move();
                    }
                })
                .on_double_click(|_, window, _| window.zoom_window())
                .on_mouse_down(gpui::MouseButton::Right, move |ev, window, _| {
                    window.show_window_menu(ev.position);
                })
            })
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child("AI ToolPlus"),
            );

        // 2. Scrollable Navigation List
        let mut nav_children: Vec<gpui::AnyElement> = Vec::new();
        let mut active_child_index: Option<usize> = None;

        nav_children.push(self.sidebar_group(i.t("layout.coding_tools")).into_any_element());

        let mut ag_rendered = false;
        let show_ag = self.settings.visible_tools.is_empty()
            || self.settings.visible_tools.iter().any(|key| key == "antigravity");

        for tool in aitoolplus_core::ToolId::ALL {
            if !self.settings.visible_tools.is_empty()
                && !self
                    .settings
                    .visible_tools
                    .iter()
                    .any(|key| key == tool.key())
            {
                continue;
            }
            let page = Page::Tool(tool);
            if self.page == page {
                active_child_index = Some(nav_children.len());
            }
            nav_children.push(self.sidebar_item(cx, page).into_any_element());

            // Right after Codex, show Antigravity if visible
            if tool == aitoolplus_core::ToolId::Codex && show_ag {
                if self.page == Page::Antigravity {
                    active_child_index = Some(nav_children.len());
                }
                nav_children.push(self.sidebar_item(cx, Page::Antigravity).into_any_element());
                ag_rendered = true;
            }
        }

        // If Codex was hidden or not rendered, but Antigravity is enabled, render it in Coding Tools
        if show_ag && !ag_rendered {
            if self.page == Page::Antigravity {
                active_child_index = Some(nav_children.len());
            }
            nav_children.push(self.sidebar_item(cx, Page::Antigravity).into_any_element());
        }

        nav_children.push(self.sidebar_group(i.t("layout.shared_resources")).into_any_element());
        for page in [Page::Gateway, Page::Mcp, Page::Skills, Page::Usage] {
            if self.page == page {
                active_child_index = Some(nav_children.len());
            }
            nav_children.push(self.sidebar_item(cx, page).into_any_element());
        }

        let nav_list = div()
            .id("sidebar-nav")
            .flex_1()
            .overflow_y_scroll()
            .py(px(6.0))
            .child(SlidingSidebarNav {
                active_child_index,
                row_selected: t.row_selected,
                children: nav_children,
            });

        // 3. Docked Apps & Settings at Bottom (parity with cc-switch dual-grid bottom bar)
        let apps_update = self.ui.local_env_tools.iter().any(|t| {
            t.version
                .as_deref()
                .zip(t.latest_version.as_deref())
                .is_some_and(|(local, latest)| {
                    aitoolplus_core::local_env::update_available(local, latest)
                })
        });
        let settings_update = self
            .ui
            .update_info
            .as_ref()
            .map(|u| u.update_available)
            .unwrap_or(false);

        let footer = div()
            .px(px(8.0))
            .py(px(6.0))
            .border_t_1()
            .border_color(t.sidebar_border)
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(self.sidebar_footer_item(
                cx,
                Page::Apps,
                crate::icons::LAYOUT_GRID_SVG,
                i.t("layout.apps"),
                apps_update,
            ))
            .child(self.sidebar_footer_item(
                cx,
                Page::Settings,
                crate::icons::SETTINGS_SVG,
                i.t("layout.settings"),
                settings_update,
            ));

        div()
            .id("sidebar")
            .w(px(200.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .child(brand)
            .child(nav_list)
            .child(footer)
            .into_any_element()
    }

    fn sidebar_footer_item(
        &self,
        cx: &mut Context<Self>,
        page: Page,
        icon_svg: &'static [u8],
        label: SharedString,
        has_dot: bool,
    ) -> impl IntoElement {
        let t = &self.theme;
        let is_active = self.page == page;

        div()
            .id(gpui::ElementId::Name(
                format!("sidebar-footer-{}", page.key()).into(),
            ))
            .cursor_pointer()
            .flex_1()
            .min_w(px(0.0))
            .h(px(34.0))
            .px(px(8.0))
            .rounded(px(7.0))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .when(is_active, |s| {
                s.bg(t.row_selected)
                    .text_color(t.text_primary)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .when(!is_active, |s| s.text_color(t.text_secondary))
            .hover(|h| {
                if is_active {
                    h
                } else {
                    h.bg(t.row_hover).text_color(t.text_primary)
                }
            })
            .active(|a| a.opacity(0.82))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigate(page, cx);
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui::svg()
                            .data(icon_svg)
                            .size(px(14.0))
                            .when(is_active, |s| s.text_color(t.accent))
                            .when(!is_active, |s| s.text_color(t.text_muted))
                            .flex_none(),
                    )
                    .when(has_dot, |s| {
                        s.child(
                            div()
                                .absolute()
                                .top(px(-2.0))
                                .right(px(-3.0))
                                .size(px(6.0))
                                .rounded_full()
                                .bg(t.accent),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .truncate()
                    .child(label),
            )
    }

    fn sidebar_group(&self, label: SharedString) -> impl IntoElement {
        let t = &self.theme;
        div()
            .px(px(16.0))
            .pt(px(14.0))
            .pb(px(4.0))
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(t.text_muted)
            .child(label)
    }

    fn sidebar_item(&self, cx: &mut Context<Self>, page: Page) -> impl IntoElement {
        let t = &self.theme;
        let i = &self.i18n;
        let is_active = self.page == page;

        let (icon_svg, label): (&'static [u8], SharedString) = match page {
            Page::Tool(tool) => (crate::icons::tool_icon(tool), i.raw(tool.name_zh(), tool.name_en())),
            Page::Mcp => (crate::icons::MCP_SVG, i.t("layout.mcp_servers")),
            Page::Skills => (crate::icons::SPARKLES_SVG, i.t("layout.skills")),
            Page::Usage => (crate::icons::BAR_CHART_SVG, i.t("layout.usage")),
            Page::Antigravity => (crate::icons::GEMINI_SVG, i.t("layout.antigravity")),
            Page::Gateway => (crate::icons::SERVER_SVG, i.raw("本地网关", "Gateway")),
            Page::Apps => (crate::icons::LAYOUT_GRID_SVG, i.t("layout.apps")),
            Page::Settings => (crate::icons::SETTINGS_SVG, i.t("layout.settings")),
        };

        div()
            .id(gpui::ElementId::Name(
                format!("sidebar-item-{}", page.key()).into(),
            ))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(10.0))
            .mx(px(8.0))
            .my(px(1.5))
            .px(px(10.0))
            .h(px(34.0))
            .rounded(px(8.0))
            .when(is_active, |s| {
                s.text_color(t.text_primary)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .when(!is_active, |s| s.text_color(t.text_secondary))
            .hover(|h| {
                if is_active {
                    h
                } else {
                    h.bg(t.row_hover).text_color(t.text_primary)
                }
            })
            .active(|a| a.opacity(0.82))
            .on_click(cx.listener(move |this, _ev: &gpui::ClickEvent, _window, cx| {
                this.navigate(page, cx);
            }))
            .child(
                div()
                    .size(px(20.0))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui::svg()
                            .data(icon_svg)
                            .size(px(15.0))
                            .when(is_active, |s| s.text_color(t.accent))
                            .when(!is_active, |s| s.text_color(t.text_muted))
                            .flex_none(),
                    ),
            )
            .child(div().text_size(px(13.0)).child(label).into_any_element())
            .when(
                page == Page::Settings
                    && self
                        .ui
                        .update_info
                        .as_ref()
                        .map(|u| u.update_available)
                        .unwrap_or(false),
                |s| {
                    s.child(
                        div()
                            .ml_auto()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(10.0))
                            .bg(t.accent)
                            .text_color(crate::rgba_const(0xffffffff))
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("NEW"),
                    )
                },
            )
            .into_any_element()
    }

    /// Top bar: active page title + subtitle + proxy status + native window controls.
    pub(crate) fn topbar(&self, window: &gpui::Window, _cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = self.theme.clone();
        let i = self.i18n;
        let page = self.page;
        let linux_csd = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), gpui::Decorations::Client { .. });

        let (page_title, page_subtitle) = match page {
            Page::Tool(tool) => (
                i.raw(tool.name_zh(), tool.name_en()),
                i.t("layout.providers_runtime_configuratio"),
            ),
            Page::Mcp => (
                i.t("layout.mcp_servers"),
                i.t("layout.manage_model_context_protocol"),
            ),
            Page::Skills => (
                i.t("layout.skills"),
                i.t("layout.system_prompts_agent_tool"),
            ),
            Page::Usage => (
                i.t("layout.usage"),
                i.t("usage.complete_parity_with_cc"),
            ),
            Page::Antigravity => {
                if self.ui.antigravity_tab == crate::pages::AntigravityPageTab::Sessions {
                    (
                        i.t("layout.antigravity_sessions"),
                        i.t("layout.browse_resume_and_manage"),
                    )
                } else {
                    (
                        i.t("layout.antigravity_accounts"),
                        i.t("layout.account_quota_inspection_and"),
                    )
                }
            }
            Page::Gateway => (
                i.raw("本地代理网关", "Local Gateway"),
                i.raw("协议转换与自动故障转移", "Protocol translation & automatic failover"),
            ),
            Page::Apps => (
                i.t("local_env.local_environment"),
                i.t("local_env.app_subtitle"),
            ),
            Page::Settings => (
                i.t("layout.settings"),
                i.t("layout.preferences_paths_backups"),
            ),
        };

        let has_proxy = !self.settings.proxy_url.trim().is_empty();

        let drag_region = div()
            .id("top-header-drag")
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .pl(px(24.0))
            .pr(px(12.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .window_control_area(gpui::WindowControlArea::Drag)
            .when(cfg!(target_os = "macos"), |s| {
                s.on_double_click(|_, window, _| window.titlebar_double_click())
            })
            .when(linux_csd, |s| {
                s.on_mouse_down(gpui::MouseButton::Left, |ev, window, _| {
                    if ev.click_count == 1 {
                        window.start_window_move();
                    }
                })
                .on_double_click(|_, window, _| window.zoom_window())
                .on_mouse_down(gpui::MouseButton::Right, move |ev, window, _| {
                    window.show_window_menu(ev.position);
                })
            })
            .child(
                div()
                    .text_size(px(15.5))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child(page_title),
            )
            .child(
                div()
                    .h(px(12.0))
                    .border_l_1()
                    .border_color(t.card_border),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .truncate()
                    .child(page_subtitle),
            )
            .when(has_proxy, |p| {
                p.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(5.0))
                        .px(px(8.0))
                        .py(px(2.5))
                        .rounded(px(6.0))
                        .bg(t.row_hover)
                        .border_1()
                        .border_color(t.card_border)
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_secondary)
                        .child(div().size(px(6.0)).flex_none().rounded_full().bg(t.success))
                        .child(i.t("layout.proxy_active")),
                )
            });

        div()
            .id("top-header")
            .h(px(48.0))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px(px(0.0))
            .bg(t.bg)
            .border_b_1()
            .border_color(t.sidebar_border)
            .child(drag_region)
            .when_some(window_controls(window, &t), |this, ctrls| this.child(ctrls))
            .into_any_element()
    }

    /// Compact draggable strip with native window controls for views without `topbar` (e.g. session detail).
    pub(crate) fn compact_window_bar(&self, window: &gpui::Window) -> Option<gpui::AnyElement> {
        let ctrls = window_controls(window, &self.theme)?;
        let linux_csd = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), gpui::Decorations::Client { .. });

        Some(
            div()
                .id("compact-window-bar")
                .h(px(38.0))
                .w_full()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .bg(self.theme.bg)
                .child(
                    div()
                        .id("compact-window-drag")
                        .flex_1()
                        .h_full()
                        .window_control_area(gpui::WindowControlArea::Drag)
                        .when(linux_csd, |s| {
                            s.on_mouse_down(gpui::MouseButton::Left, |ev, window, _| {
                                if ev.click_count == 1 {
                                    window.start_window_move();
                                }
                            })
                            .on_double_click(|_, window, _| window.zoom_window())
                            .on_mouse_down(gpui::MouseButton::Right, move |ev, window, _| {
                                window.show_window_menu(ev.position);
                            })
                        }),
                )
                .child(ctrls)
                .into_any_element(),
        )
    }
}

fn window_controls(window: &gpui::Window, t: &crate::theme::Theme) -> Option<gpui::AnyElement> {
    if cfg!(target_os = "macos") {
        return None;
    }
    if cfg!(target_os = "linux")
        && !matches!(window.window_decorations(), gpui::Decorations::Client { .. })
    {
        return None;
    }

    let hover_bg = t.hover_overlay;
    let active_bg = t.active_overlay;
    let fg = t.text_secondary;
    let hover_fg = t.text_primary;
    let max_icon = if window.is_maximized() {
        crate::icons::WINDOW_RESTORE_SVG
    } else {
        crate::icons::WINDOW_MAXIMIZE_SVG
    };

    let min_btn = div()
        .id("win-ctrl-min")
        .group("win-ctrl-min")
        .w(px(46.0))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .text_color(fg)
        .hover(move |h| h.bg(hover_bg).text_color(hover_fg))
        .active(move |a| a.bg(active_bg).text_color(hover_fg))
        .when(cfg!(target_os = "windows"), |s| {
            s.window_control_area(gpui::WindowControlArea::Min)
        })
        .when(cfg!(target_os = "linux"), |s| {
            s.on_click(|_, window, cx| {
                cx.stop_propagation();
                window.minimize_window();
            })
        })
        .child(
            gpui::svg()
                .data(crate::icons::WINDOW_MINIMIZE_SVG)
                .size(px(12.0))
                .text_color(fg)
                .group_hover("win-ctrl-min", move |s| s.text_color(hover_fg)),
        );

    let max_btn = div()
        .id("win-ctrl-max")
        .group("win-ctrl-max")
        .w(px(46.0))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .text_color(fg)
        .hover(move |h| h.bg(hover_bg).text_color(hover_fg))
        .active(move |a| a.bg(active_bg).text_color(hover_fg))
        .when(cfg!(target_os = "windows"), |s| {
            s.window_control_area(gpui::WindowControlArea::Max)
        })
        .when(cfg!(target_os = "linux"), |s| {
            s.on_click(|_, window, cx| {
                cx.stop_propagation();
                window.zoom_window();
            })
        })
        .child(
            gpui::svg()
                .data(max_icon)
                .size(px(12.0))
                .text_color(fg)
                .group_hover("win-ctrl-max", move |s| s.text_color(hover_fg)),
        );

    let close_btn = div()
        .id("win-ctrl-close")
        .group("win-ctrl-close")
        .w(px(46.0))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .text_color(fg)
        .hover(|h| {
            h.bg(crate::rgba_const(0xe81123ff))
                .text_color(crate::rgba_const(0xffffffff))
        })
        .active(|a| {
            a.bg(crate::rgba_const(0xc50f1fff))
                .text_color(crate::rgba_const(0xffffffff))
        })
        .when(cfg!(target_os = "windows"), |s| {
            s.window_control_area(gpui::WindowControlArea::Close)
        })
        .when(cfg!(target_os = "linux"), |s| {
            s.on_click(|_, window, cx| {
                cx.stop_propagation();
                window.remove_window();
            })
        })
        .child(
            gpui::svg()
                .data(crate::icons::WINDOW_CLOSE_SVG)
                .size(px(12.0))
                .text_color(fg)
                .group_hover("win-ctrl-close", |s| {
                    s.text_color(crate::rgba_const(0xffffffff))
                }),
        );

    Some(
        div()
            .id("window-controls")
            .h_full()
            .flex()
            .flex_none()
            .items_stretch()
            .child(min_btn)
            .child(max_btn)
            .child(close_btn)
            .into_any_element(),
    )
}

#[derive(IntoElement)]
struct SlidingSidebarNav {
    active_child_index: Option<usize>,
    row_selected: gpui::Rgba,
    children: Vec<gpui::AnyElement>,
}

impl gpui::RenderOnce for SlidingSidebarNav {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let bounds_rc: std::rc::Rc<std::cell::RefCell<Vec<(gpui::Pixels, gpui::Pixels)>>> = window
            .use_keyed_state("sidebar-nav-bounds", cx, |_, _| {
                std::rc::Rc::new(std::cell::RefCell::new(Vec::new()))
            })
            .read(cx)
            .clone();

        let child_count = self.children.len();
        let indicator = {
            let measured = bounds_rc.borrow();
            if measured.len() == child_count {
                self.active_child_index.and_then(|idx| measured.get(idx).copied())
            } else {
                None
            }
        }
        .map(|(target_top, target_height)| {
            let anim_top = gpui_kit::base::spring(
                ("sidebar-nav-pill", "top"),
                target_top,
                crate::motion::spring_indicator(),
                window,
                cx,
            );
            div()
                .absolute()
                .left(px(8.0))
                .right(px(8.0))
                .top(anim_top)
                .h(target_height)
                .rounded(px(8.0))
                .bg(self.row_selected)
        });

        let bounds_writer = bounds_rc;
        let items_col = div()
            .flex()
            .flex_col()
            .w_full()
            .on_children_prepainted(move |bounds, window, _cx| {
                let origin_y = bounds.first().map(|b| b.origin.y).unwrap_or(px(0.0));
                let new_rects: Vec<(gpui::Pixels, gpui::Pixels)> = bounds
                    .iter()
                    .map(|b| (b.origin.y - origin_y, b.size.height))
                    .collect();
                let mut current = bounds_writer.borrow_mut();
                if *current != new_rects {
                    *current = new_rects;
                    window.refresh();
                }
            })
            .children(self.children);

        div()
            .relative()
            .w_full()
            .when_some(indicator, |this, ind| this.child(ind))
            .child(items_col)
    }
}

//! Create / Edit Provider modal dialog achieving 1:1 GPUI parity:
//! - 780x720 modal with pinned subbar tabs (`modal_dialog_with_subbar`)
//! - Quick Presets strip (shown in both Create & Edit; Pi filtered by builtin extensions; Blank preserves fetched models)
//! - Basic Info (exclusive vs additive tool layouts, localized 32px category pills, read-only Provider Key on edit, Website open link)
//! - Connection & Credentials (official direct-mode info box, eye toggle, tool-specific protocol/effort pills & AnyRouter hints)
//! - **Universal per-field searchable vendor-grouped model picker** (`model_picker_input`) wired to EVERY model input once fetched
//!   (no 24-chip wall; supports free-text custom typing, 5-tier relevance ranking, vendor groups, ctx badges, checkmarks, smart side-effects)
//! - Tab 2: Network, Headers & Billing (5 cards, Billing collapsible when disabled, `+ HTTP-Referer` preset)

use aitoolplus_core::ToolId;
use aitoolplus_core::api_hub::FetchedModel;
use aitoolplus_core::pi_runtime;
use aitoolplus_core::presets;
use aitoolplus_core::providers;
use nsh_base::{PopoverEvent, button, popover, theme};
use nsh_core::prelude::*;
use serde_json::Value;

use crate::pages::tool_page::model_helpers as mh;
use crate::store::{
    AppStore, CodexCatalogModelDraft, CustomHeaderDraft, ModelRewriteDraft, PiModelDraft,
    ProviderDialogDraft, ProviderDialogTab,
};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

use super::is_additive_tool;

fn update_draft(app: AppStore, f: impl FnOnce(&mut ProviderDialogDraft)) {
    app.provider_dialog.update(|d| {
        if let Some(x) = d.as_mut() {
            f(x);
        }
    });
}

fn read_draft<R>(app: AppStore, default: R, f: impl FnOnce(&ProviderDialogDraft) -> R) -> R {
    app.provider_dialog
        .with(|d| d.as_ref().map(f).unwrap_or(default))
}

/// Universal per-field model input achieving 1:1 GPUI `render_model_input_with_fetch` parity:
/// - The raw Model ID `app_input` stays completely plain and independent (never replaced, never corrupted by search).
/// - While fetching, a compact spinner sits beside the input.
/// - Once models are fetched, a sibling chevron button opens a wide portaled `nsh_base::popover` (400px)
///   with its own dedicated auto-focused search input (cleared on every open/close), live match count,
///   relevance-ordered vendor groups, single-pass vendor/id filtering, and clean commit ONLY on click.
fn model_picker_input(
    app: AppStore,
    test_id: Option<&'static str>,
    placeholder: &'static str,
    a11y_label: &'static str,
    align_end: bool,
    get_val: impl Fn() -> String + Copy + 'static,
    set_val: impl Fn(&str) + Copy + 'static,
    on_pick: impl Fn(FetchedModel) + Copy + 'static,
) -> View {
    let has_models = computed(move || read_draft(app, false, |x| !x.fetched_models.is_empty()));
    let is_fetching = computed(move || read_draft(app, false, |x| x.is_fetching_models));
    let open_sig = signal(false);
    let search_sig = signal(String::new());
    let search_ref = element_ref();
    let row_ref = element_ref();

    let _ = a11y_label;
    let mut inp = ui::app_input(get_val, placeholder, set_val);
    if let Some(tid) = test_id {
        inp = inp.test_id(tid);
    }

    let suffix = dynamic(move || {
        let fetching = is_fetching.get();
        let has = has_models.get();
        untracked(|| {
            if fetching {
                return view()
                    .size(px(32.0))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(move || theme().radius)
                    .bg(move || theme().card)
                    .border_1()
                    .border_color(move || theme().input)
                    .child(icons::icon(icons::REFRESH_SVG, 13.0, || theme().muted_foreground));
            }
            if !has {
                return view();
            }

            let mut trigger_view = view()
                .role(AccessibilityRole::Button)
                .focusable(true)
                .label("Choose from fetched models")
                .tooltip(ui::app_tooltip(move || {
                    app.raw("从已获取的模型列表中选择", "Choose from fetched models")
                }))
                .size(px(32.0))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(move || theme().radius)
                .cursor(Cursor::Pointer)
                .transition()
                .duration(150.0)
                .ease_out()
                .bg(move || theme().card)
                .border_1()
                .border_color(move || {
                    if open_sig.get() {
                        theme().primary
                    } else {
                        theme().input
                    }
                })
                .hover(|s| s.bg(ut::card_hover).border_color(move || theme().ring))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(icons::icon(icons::CHEVRON_DOWN_SVG, 13.0, move || {
                    if open_sig.get() {
                        theme().primary
                    } else {
                        theme().secondary
                    }
                }));
            if let Some(tid) = test_id {
                trigger_view = trigger_view.test_id(&format!("{tid}-picker"));
            }

            view().flex_shrink_0().child(
                popover()
                    .anchor(row_ref)
                    .open(move || Some(open_sig.get()))
                    .on_open_change(move |ev: &PopoverEvent| {
                        if let PopoverEvent::OpenChange(next, _) = ev {
                            open_sig.set(*next);
                            search_sig.set(String::new());
                        }
                    })
                    .on_open(move || {
                        search_ref.focus();
                    })
                    .placement(Placement::Bottom)
                    .align(if align_end { Align::End } else { Align::Start })
                    .offset(px(4.0))
                    .margin(px(8.0))
                    .close_on_escape(true)
                    .close_on_press_outside(true)
                    .popup_style(|s| {
                        s.w(px(400.0))
                            .max_w(px(440.0))
                            .p(px(8.0))
                            .rounded(px(10.0))
                            .bg(move || theme().popover)
                            .border_1()
                            .border_color(move || theme().border)
                            .shadow_lg()
                    })
                    .trigger(trigger_view)
                    .child(
                        view()
                            .test_id("prov-model-popover")
                            .w_full()
                            .gap(px(6.0))
                            .child(
                                // Dedicated auto-focused search box (never mutates raw model ID!)
                                ui::app_search_input_submit(
                                    Some("prov-picker-search"),
                                    30.0,
                                    move || search_sig.get(),
                                    move || {
                                        app.raw("搜索模型 ID 或厂商…", "Search model ID or vendor…")
                                            .to_string()
                                    },
                                    move |v: &str| search_sig.set(v.to_owned()),
                                    move || search_sig.set(String::new()),
                                    move |q: &str| {
                                        let first = read_draft(app, None, |x| {
                                            mh::grouped_fetched_models(&x.fetched_models, q)
                                                .into_iter()
                                                .flat_map(|(_, ms)| ms)
                                                .next()
                                        });
                                        if let Some(m) = first {
                                            set_val(&m.id);
                                            on_pick(m);
                                            open_sig.set(false);
                                            search_sig.set(String::new());
                                        }
                                    },
                                    Some(&search_ref),
                                ),
                            )
                            .child(dynamic(move || {
                                let q = search_sig.get();
                                let cur = get_val();
                                let cur_trim = cur.trim().to_owned();
                                let (total, groups) = read_draft(app, (0usize, Vec::new()), |x| {
                                    (
                                        x.fetched_models.len(),
                                        mh::grouped_fetched_models(&x.fetched_models, &q),
                                    )
                                });
                                let matched: usize = groups.iter().map(|(_, list)| list.len()).sum();
                                untracked(|| {
                                    let mut list_col = view().w_full().gap(px(4.0));
                                    if groups.is_empty() {
                                        list_col = list_col.child(
                                            view()
                                                .w_full()
                                                .py(px(18.0))
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    text(move || {
                                                        app.raw("未找到匹配模型", "No matching models")
                                                    })
                                                    .text_size(px(12.0))
                                                    .text_color(move || theme().muted_foreground),
                                                ),
                                        );
                                    } else {
                                        for (vendor, models) in groups {
                                            list_col = list_col.child(
                                                text(vendor)
                                                    .px(px(6.0))
                                                    .pt(px(4.0))
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::NORMAL)
                                                    .text_color(move || theme().muted_foreground),
                                            );
                                            for fm in models {
                                                let is_sel = fm.id == cur_trim;
                                                let id_lbl = fm.id.clone();
                                                let dn_opt = fm
                                                    .display_name
                                                    .clone()
                                                    .filter(|s| !s.trim().is_empty() && s != &fm.id);
                                                let ctx_opt = fm
                                                    .context_length
                                                    .filter(|&c| c > 0)
                                                    .map(|c| format!("{}k", c / 1000));
                                                let fm_pick = fm.clone();
                                                list_col = list_col.child(
                                                    button()
                                                        .on_press(move || {
                                                            let picked_id = fm_pick.id.clone();
                                                            on_pick(fm_pick.clone());
                                                            open_sig.set(false);
                                                            search_sig.set(String::new());
                                                            app.show_toast(
                                                                app.raw(
                                                                    &format!("已选择模型：{picked_id}"),
                                                                    &format!("Selected model: {picked_id}"),
                                                                ),
                                                                false,
                                                            );
                                                        })
                                                        .w_full()
                                                        .min_h(px(30.0))
                                                        .px(px(7.0))
                                                        .py(px(4.0))
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(8.0))
                                                        .rounded(px(6.0))
                                                        .bg(move || {
                                                            if is_sel {
                                                                ut::accent_subtle()
                                                            } else {
                                                                AdaptiveColor::new(
                                                                    nsh_core::color::rgba(0),
                                                                    nsh_core::color::rgba(0),
                                                                )
                                                            }
                                                        })
                                                        .hover(move |s| {
                                                            s.bg(move || {
                                                                if is_sel {
                                                                    ut::accent_subtle()
                                                                } else {
                                                                    ut::row_hover()
                                                                }
                                                            })
                                                        })
                                                        .child(
                                                            view()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .child(is_sel.then(|| {
                                                                    icons::icon(
                                                                        icons::CHECK_SVG,
                                                                        12.0,
                                                                        ut::accent_text,
                                                                    )
                                                                }))
                                                                .child(
                                                                    text(id_lbl)
                                                                        .flex_1()
                                                                        .min_w(px(0.0))
                                                                        .text_size(px(12.0))
                                                                        .font_weight(if is_sel {
                                                                            FontWeight::SEMIBOLD
                                                                        } else {
                                                                            FontWeight::NORMAL
                                                                        })
                                                                        .text_color(move || {
                                                                            if is_sel {
                                                                                ut::accent_text()
                                                                            } else {
                                                                                theme().popover_foreground
                                                                            }
                                                                        })
                                                                        .number_of_lines(1),
                                                                )
                                                                .child(dn_opt.map(|dn| {
                                                                    text(format!("({dn})"))
                                                                        .min_w(px(0.0))
                                                                        .text_size(px(11.0))
                                                                        .text_color(move || {
                                                                            theme().muted_foreground
                                                                        })
                                                                        .number_of_lines(1)
                                                                })),
                                                        )
                                                        .child(
                                                            view()
                                                                .flex_row()
                                                                .flex_shrink_0()
                                                                .items_center()
                                                                .gap(px(5.0))
                                                                .child(ctx_opt.map(|ctx| {
                                                                    text(ctx)
                                                                        .text_size(px(10.0))
                                                                        .text_color(move || {
                                                                            theme().muted_foreground
                                                                        })
                                                                }))
                                                                .child(
                                                                    view()
                                                                        .h(px(18.0))
                                                                        .px(px(6.0))
                                                                        .flex_row()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .rounded(px(4.0))
                                                                        .bg(move || {
                                                                            if is_sel {
                                                                                theme().primary
                                                                            } else {
                                                                                ut::accent_subtle()
                                                                            }
                                                                        })
                                                                        .child(
                                                                            text(if is_sel {
                                                                                app.raw("已选择", "Selected")
                                                                            } else {
                                                                                app.raw("选择", "Pick")
                                                                            })
                                                                            .text_size(px(10.0))
                                                                            .font_weight(FontWeight::NORMAL)
                                                                            .text_color(move || {
                                                                                if is_sel {
                                                                                    theme().primary_foreground
                                                                                } else {
                                                                                    theme().primary
                                                                                }
                                                                            }),
                                                                        ),
                                                                ),
                                                        ),
                                                );
                                            }
                                        }
                                    }

                                    view()
                                        .w_full()
                                        .gap(px(4.0))
                                        .child(
                                            text(app.raw(
                                                &format!("已匹配 {matched} / {total} 个模型，点击即可选择"),
                                                &format!("Matched {matched} / {total} models — click to select"),
                                            ))
                                            .px(px(4.0))
                                            .text_size(px(10.5))
                                            .text_color(move || theme().muted_foreground),
                                        )
                                        .child(scroll().w_full().min_w(px(0.0)).min_h(px(0.0)).max_h(px(240.0)).child(list_col))
                                })
                            })),
                    ),
            )
        })
    });

    view()
        .element_ref(&row_ref)
        .w_full()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(view().flex_1().min_w(px(0.0)).child(inp))
        .child(suffix)
}

/// Multi-select quick-pick popover for batch-adding fetched models into Pi / OpenCode / Codex lists.
/// Clicking any model toggles it in/out immediately while keeping the popover open.
fn multi_pick_popover(
    app: AppStore,
    is_selected: impl Fn(&str) -> bool + Copy + 'static,
    on_toggle: impl Fn(FetchedModel) + Copy + 'static,
) -> View {
    let open_sig = signal(false);
    let search_sig = signal(String::new());
    let search_ref = element_ref();

    let trigger_view = view()
        .test_id("prov-multi-pick-btn")
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label("Pick models from fetched list")
        .h(px(26.0))
        .px(px(9.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .rounded(px(6.0))
        .cursor(Cursor::Pointer)
        .transition()
        .duration(150.0)
        .ease_out()
        .bg(move || theme().card)
        .border_1()
        .border_color(move || {
            if open_sig.get() {
                theme().primary
            } else {
                theme().border
            }
        })
        .hover(|s| s.bg(ut::card_hover))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(icons::icon(icons::PLUS_SVG, 12.0, || theme().primary))
        .child(
            text(move || app.raw("选择添加", "Pick Models"))
                .text_size(px(11.5))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().foreground),
        );

    view().flex_shrink_0().child(
        popover()
            .open(move || Some(open_sig.get()))
            .on_open_change(move |ev: &PopoverEvent| {
                if let PopoverEvent::OpenChange(next, _) = ev {
                    open_sig.set(*next);
                    search_sig.set(String::new());
                }
            })
            .on_open(move || search_ref.focus())
            .placement(Placement::Bottom)
            .align(Align::End)
            .offset(px(4.0))
            .close_on_escape(true)
            .close_on_press_outside(true)
            .popup_style(|s| {
                s.w(px(420.0))
                    .max_w(px(460.0))
                    .p(px(8.0))
                    .rounded(px(10.0))
                    .bg(move || theme().popover)
                    .border_1()
                    .border_color(move || theme().border)
                    .shadow_lg()
            })
            .trigger(trigger_view)
            .child(
                view()
                    .test_id("prov-multi-pick-popover")
                    .w_full()
                    .gap(px(6.0))
                    .child(ui::app_search_input(
                        Some("prov-multi-pick-search"),
                        30.0,
                        move || search_sig.get(),
                        move || {
                            app.raw("搜索模型 ID 或厂商，点击勾选添加/移除…", "Search to toggle models…")
                                .to_string()
                        },
                        move |v: &str| search_sig.set(v.to_owned()),
                        move || search_sig.set(String::new()),
                        Some(&search_ref),
                    ))
                    .child(dynamic(move || {
                        let q = search_sig.get();
                        let (total, groups) = read_draft(app, (0usize, Vec::new()), |x| {
                            (
                                x.fetched_models.len(),
                                mh::grouped_fetched_models(&x.fetched_models, &q),
                            )
                        });
                        let matched: usize = groups.iter().map(|(_, list)| list.len()).sum();
                        untracked(|| {
                            let mut list_col = view().w_full().gap(px(4.0));
                            for (vendor, models) in groups {
                                list_col = list_col.child(
                                    text(vendor)
                                        .px(px(6.0))
                                        .pt(px(4.0))
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().muted_foreground),
                                );
                                for fm in models {
                                    let id_for_check = fm.id.clone();
                                    let id_lbl = fm.id.clone();
                                    let dn_opt = fm
                                        .display_name
                                        .clone()
                                        .filter(|s| !s.trim().is_empty() && s != &fm.id);
                                    let ctx_opt = fm
                                        .context_length
                                        .filter(|&c| c > 0)
                                        .map(|c| format!("{}k", c / 1000));
                                    let fm_t = fm.clone();
                                    let checked_sig = computed(move || is_selected(&id_for_check));
                                    let checked = move || checked_sig.get();
                                    list_col = list_col.child(
                                        button()
                                            .on_press(move || on_toggle(fm_t.clone()))
                                            .w_full()
                                            .min_h(px(30.0))
                                            .px(px(7.0))
                                            .py(px(4.0))
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .rounded(px(6.0))
                                            .hover(|s| s.bg(ut::row_hover))
                                            .child(
                                                view()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(7.0))
                                                    .child(
                                                        view()
                                                            .size(px(16.0))
                                                            .flex_shrink_0()
                                                            .items_center()
                                                            .justify_center()
                                                            .rounded(px(4.0))
                                                            .border_1()
                                                            .border_color(move || {
                                                                if checked() {
                                                                    theme().primary
                                                                } else {
                                                                    theme().input
                                                                }
                                                            })
                                                            .bg(move || {
                                                                if checked() {
                                                                    theme().primary
                                                                } else {
                                                                    theme().card
                                                                }
                                                            })
                                                            .child(when(checked, move || {
                                                                icons::icon(
                                                                    icons::CHECK_SVG,
                                                                    10.5,
                                                                    || theme().primary_foreground,
                                                                )
                                                            })),
                                                    )
                                                    .child(
                                                        text(id_lbl)
                                                            .flex_shrink_0()
                                                            .text_size(px(12.0))
                                                            .font_weight(FontWeight::NORMAL)
                                                            .text_color(move || theme().popover_foreground)
                                                            .number_of_lines(1),
                                                    )
                                                    .child(dn_opt.map(|dn| {
                                                        text(format!("({dn})"))
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .text_size(px(11.0))
                                                            .text_color(move || theme().muted_foreground)
                                                            .number_of_lines(1)
                                                    })),
                                            )
                                            .child(ctx_opt.map(|ctx| {
                                                text(ctx)
                                                    .flex_shrink_0()
                                                    .text_size(px(10.0))
                                                    .text_color(move || theme().muted_foreground)
                                            })),
                                    );
                                }
                            }
                            view()
                                .w_full()
                                .gap(px(4.0))
                                .child(
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .px(px(4.0))
                                        .child(
                                            text(app.raw(
                                                &format!("匹配 {matched} / {total}（可连续勾选）"),
                                                &format!("Matched {matched} / {total} (multi-select)"),
                                            ))
                                            .text_size(px(10.5))
                                            .text_color(move || theme().muted_foreground),
                                        )
                                        .child(ui::app_chip_button(
                                            move || app.raw("完成", "Done"),
                                            move || open_sig.set(false),
                                        )),
                                )
                                .child(scroll().w_full().min_w(px(0.0)).min_h(px(0.0)).max_h(px(260.0)).child(list_col))
                        })
                    })),
            ),
    )
}

fn fetch_error_strip(app: AppStore) -> impl IntoElement {
    let err_sig = computed(move || read_draft(app, None, |x| x.fetch_error.clone()));
    when(
        move || err_sig.get().is_some(),
        move || {
            view()
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(ut::danger_subtle)
                .border_1()
                .border_color(move || theme().border)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || err_sig.get().unwrap_or_default())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.5))
                        .text_color(move || theme().destructive),
                )
                .child(ui::app_icon_button(
                    icons::X_SVG,
                    "Dismiss error",
                    true,
                    move || update_draft(app, |x| x.fetch_error = None),
                ))
        },
    )
}

fn fetch_models_button(app: AppStore) -> impl IntoElement {
    let fetching_sig = computed(move || read_draft(app, false, |x| x.is_fetching_models));
    let has_sig = computed(move || read_draft(app, false, |x| !x.fetched_models.is_empty()));
    // Keep a SINGLE stable button (never wrap in outer `dynamic`) so clicking cannot
    // tear down the owner mid-click. `fetch_dialog_upstream_models` also spawns on root_owner.
    button()
        .test_id("prov-fetch-models")
        .disabled(move || fetching_sig.get())
        .on_press(move || app.fetch_dialog_upstream_models())
        .h(px(26.0))
        .px(px(10.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .rounded(px(7.0))
        .cursor(Cursor::Pointer)
        .transition()
        .duration(150.0)
        .ease_out()
        .bg(ut::btn_secondary)
        .border_1()
        .border_color(move || theme().border)
        .hover(|s| s.bg(ut::btn_secondary_hover).border_color(ut::card_border_hover))
        .active(|s| s.bg(ut::btn_secondary_active).scale(0.97))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.55))
        .child(dynamic(move || {
            if fetching_sig.get() {
                icons::spinner(12.0, move || theme().foreground).into_element()
            } else {
                let icon = if has_sig.get() {
                    icons::REFRESH_SVG
                } else {
                    icons::DOWNLOAD_SVG
                };
                icons::icon(icon, 12.0, move || theme().foreground).into_element()
            }
        }))
        .child(
            text(move || {
                if fetching_sig.get() {
                    app.raw("获取中…", "Fetching…")
                } else if has_sig.get() {
                    app.raw("刷新", "Refresh")
                } else {
                    app.raw("获取模型", "Fetch Models")
                }
            })
            .text_size(px(11.5))
            .font_weight(FontWeight::NORMAL)
            .text_color(move || theme().foreground)
            .number_of_lines(1),
        )
}

pub fn provider_dialog_overlay(app: AppStore) -> impl IntoElement {
    when(
        move || app.provider_dialog.with(Option::is_some),
        move || {
            let tab_sig = computed(move || read_draft(app, ProviderDialogTab::Connection, |x| x.tab));
            let tool_sig = computed(move || read_draft(app, ToolId::ClaudeCode, |x| x.tool));

            let title = move || {
                app.provider_dialog.with(|d| match d.as_ref() {
                    Some(draft) => {
                        let tool_name = app.tool_name(draft.tool);
                        if draft.editing_id.is_some() {
                            app.raw(
                                &format!("编辑供应商 · {tool_name}"),
                                &format!("Edit Provider · {tool_name}"),
                            )
                        } else {
                            app.raw(
                                &format!("新增供应商 · {tool_name}"),
                                &format!("Add Provider · {tool_name}"),
                            )
                        }
                    }
                    None => app.raw("供应商配置", "Provider Configuration"),
                })
            };

            let subbar = ui::segmented_tabs(
                "prov-dlg",
                vec![
                    (
                        ProviderDialogTab::Connection,
                        app.raw("核心连接与模型", "Connection & Models"),
                    ),
                    (
                        ProviderDialogTab::Advanced,
                        app.raw("网络、请求头与计费", "Network, Headers & Billing"),
                    ),
                ],
                move || tab_sig.get(),
                move |tab| update_draft(app, |x| x.tab = tab),
            );

            let footer = view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    text(move || {
                        app.provider_dialog.with(|d| {
                            let Some(x) = d.as_ref() else {
                                return SharedString::from("");
                            };
                            if let Some(pidx) = x.preset_index {
                                let list = presets::presets_for(x.tool);
                                if let Some(preset) = list.get(pidx) {
                                    return app.raw(
                                        &format!("已选用预设: {}", preset.name),
                                        &format!("Preset: {}", preset.name),
                                    );
                                }
                            }
                            let tool_name = app.tool_name(x.tool);
                            let cat_lbl = match x.category.as_str() {
                                "official" => category_label(app, "official"),
                                "custom" => category_label(app, "custom"),
                                "proxy" => category_label(app, "proxy"),
                                "subscription" => category_label(app, "subscription"),
                                _ => category_label(app, "other"),
                            };
                            SharedString::from(format!("{tool_name} · {cat_lbl}"))
                        })
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground)
                    .number_of_lines(1),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            ui::app_button(
                                move || app.raw("取消", "Cancel"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || app.provider_dialog.set(None),
                            )
                            .test_id("prov-dlg-cancel"),
                        )
                        .child(
                            ui::app_button_icon(
                                icons::CHECK_SVG,
                                move || app.raw("保存配置", "Save Configuration"),
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || app.save_provider_draft(),
                            )
                            .test_id("prov-dlg-save"),
                        ),
                );

            ui::modal_dialog_with_subbar(
                "provider-dialog",
                title,
                780.0,
                720.0,
                move || app.provider_dialog.set(None),
                subbar,
                dynamic(move || {
                    let tab = tab_sig.get();
                    let tool = tool_sig.get();
                    untracked(|| match tab {
                        ProviderDialogTab::Connection => connection_tab(app, tool),
                        ProviderDialogTab::Advanced => advanced_tab(app),
                    })
                }),
                footer,
            )
        },
    )
}

// ---------------------------------------------------------------------------
// Tab 1: Connection & Models
// ---------------------------------------------------------------------------

fn connection_tab(app: AppStore, tool: ToolId) -> View {
    let official_sig = computed(move || {
        providers::official_provider_id(tool).is_some()
            && read_draft(app, false, |x| {
                x.editing_id
                    .as_deref()
                    .is_some_and(|id| providers::is_official_provider(tool, id))
                    || (x.editing_id.is_none() && x.category == "official")
            })
    });

    view()
        .w_full()
        .gap(px(10.0))
        .child(presets_strip(app, tool))
        .child(basic_info_card(app, tool))
        .child(dynamic(move || {
            let is_official = official_sig.get();
            untracked(|| credentials_card(app, tool, is_official))
        }))
        .child(models_section(app, tool))
}

fn presets_strip(app: AppStore, tool: ToolId) -> View {
    let enabled_exts = app.with_settings(|s| s.enabled_builtin_extensions.clone());
    let all_presets = presets::presets_for(tool);
    let visible: Vec<(usize, presets::ProviderPreset)> = all_presets
        .into_iter()
        .enumerate()
        .filter(|(_, p)| {
            if tool == ToolId::Pi {
                pi_runtime::is_pi_preset_allowed(p.name, &enabled_exts)
            } else {
                true
            }
        })
        .collect();

    if visible.is_empty() {
        return view();
    }

    let expanded_sig = computed(move || read_draft(app, true, |x| x.presets_expanded));
    let is_editing = read_draft(app, false, |x| x.editing_id.is_some());
    let preset_count = visible.len();

    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            button()
                .test_id("prov-presets-toggle")
                .on_press(move || update_draft(app, |x| x.presets_expanded = !x.presets_expanded))
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(dynamic(move || {
                    let icon = if expanded_sig.get() {
                        icons::CHEVRON_DOWN_SVG
                    } else {
                        icons::CHEVRON_RIGHT_SVG
                    };
                    icons::icon(icon, 12.0, move || theme().muted_foreground)
                }))
                .child(
                    text(move || {
                        if is_editing && !expanded_sig.get() {
                            app.raw("快速预设模板 (点击展开)", "Quick Presets (click to expand)")
                        } else {
                            app.raw("快速预设模板", "Quick Presets")
                        }
                    })
                    .text_size(px(11.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().secondary),
                ),
        )
        .child(when(
            move || is_editing && !expanded_sig.get(),
            move || {
                text(move || {
                    app.raw(
                        &format!("共 {preset_count} 个预设"),
                        &format!("{preset_count} presets"),
                    )
                })
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground)
            },
        ));

    // Borderless compact layout matching GPUI; collapsed by default in Edit mode!
    view()
        .w_full()
        .gap(px(6.0))
        .child(header)
        .child(when(move || expanded_sig.get(), move || {
            let mut pills = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(5.0))
                .child(
                    ui::app_pill_button(
                        move || app.raw("空白 / Blank", "Blank"),
                        move || read_draft(app, true, |x| x.preset_index.is_none()),
                        move || {
                            // Only clear preset_index so fetched_models and user input stay intact!
                            update_draft(app, |x| x.preset_index = None);
                        },
                    )
                    .into_element(),
                );

            for (orig_idx, preset) in &visible {
                let orig_idx = *orig_idx;
                let name = preset.name;
                let preset_clone = preset.clone();
                pills = pills.child(ui::app_pill_button(
                    name,
                    move || read_draft(app, false, |x| x.preset_index == Some(orig_idx)),
                    move || {
                        let p = preset_clone.clone();
                        update_draft(app, |x| x.apply_preset(orig_idx, &p));
                        let synced = read_draft(app, String::new(), |x| x.raw_settings.clone());
                        app.provider_raw_json.set(synced);
                    },
                ));
            }
            pills
        }))
}

fn category_label(app: AppStore, cat: &'static str) -> SharedString {
    match cat {
        "official" => app.raw("官方", "Official"),
        "custom" => app.raw("自定义", "Custom"),
        "proxy" => app.raw("代理", "Proxy"),
        "subscription" => app.raw("订阅", "Subscription"),
        _ => app.raw("其他", "Other"),
    }
}

fn category_pills(app: AppStore) -> View {
    let mut row = view()
        .min_h(px(32.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(5.0));
    for cat in ["official", "custom", "proxy", "subscription", "other"] {
        row = row.child(
            ui::app_pill_button(
                move || category_label(app, cat),
                move || read_draft(app, false, |x| x.category == cat),
                move || update_draft(app, |x| x.category = cat.to_owned()),
            )
            .h(px(32.0)),
        );
    }
    row
}

fn basic_info_card(app: AppStore, tool: ToolId) -> View {
    let is_editing = read_draft(app, false, |x| x.editing_id.is_some());

    let name_field = ui::field_group(
        move || app.raw("供应商名称", "Provider Name"),
        ui::app_input(
            move || read_draft(app, String::new(), |x| x.name.clone()),
            move || match tool {
                ToolId::Pi | ToolId::OpenCode | ToolId::OpenClaw | ToolId::Mcode => {
                    app.raw("例如：OpenRouter / 智谱 GLM", "e.g. OpenRouter / Zhipu GLM").to_string()
                }
                _ => app.raw("例如：Anthropic 官方 / 公益中转", "e.g. Anthropic Official").to_string(),
            },
            move |val| update_draft(app, |x| x.name = val.to_owned()),
        )
        .test_id("prov-input-name"),
    );

    let key_field = view()
        .w_full()
        .gap(px(6.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(is_editing.then(|| icons::icon(icons::LOCK_SVG, 11.5, || theme().muted_foreground)))
                .child(
                    text(move || {
                        if is_editing {
                            app.raw("供应商标识 Key（编辑时锁定）", "Provider Key (locked)")
                        } else {
                            app.raw("供应商标识 Key（唯一标识）", "Provider Key")
                        }
                    })
                    .text_size(px(12.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().secondary),
                ),
        )
        .child(
            ui::app_input(
                move || read_draft(app, String::new(), |x| x.pi_provider_key.clone()),
                "my-relay",
                move |val| {
                    if !is_editing {
                        update_draft(app, |x| x.pi_provider_key = val.to_owned());
                    }
                },
            )
            .disabled(move || is_editing)
            .style_when(is_editing, |s| {
                s.bg(move || theme().sidebar)
                    .text_color(move || theme().secondary)
            }),
        );

    let website_field = view()
        .w_full()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || app.raw("官网链接", "Website URL"))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().secondary),
                )
                .child(when(
                    move || read_draft(app, false, |x| !x.website.trim().is_empty()),
                    move || {
                        ui::app_link_button(
                            move || app.raw("打开", "Open"),
                            move || {
                                let raw = read_draft(app, String::new(), |x| x.website.trim().to_owned());
                                if !raw.is_empty() {
                                    let url = if raw.starts_with("http://") || raw.starts_with("https://") {
                                        raw
                                    } else {
                                        format!("https://{raw}")
                                    };
                                    let _ = nsh_core::prelude::open_url(&url);
                                }
                            },
                        )
                    },
                )),
        )
        .child(ui::app_input(
            move || read_draft(app, String::new(), |x| x.website.clone()),
            match tool {
                ToolId::Pi | ToolId::OpenCode | ToolId::OpenClaw | ToolId::Mcode => "https://openrouter.ai",
                ToolId::Codex => "https://platform.openai.com",
                _ => "https://console.anthropic.com",
            },
            move |val| update_draft(app, |x| x.website = val.to_owned()),
        ));

    let notes_field = ui::field_group(
        move || app.raw("备注", "Notes"),
        ui::app_input(
            move || read_draft(app, String::new(), |x| x.notes.clone()),
            move || app.raw("可选备注信息", "Optional notes").to_string(),
            move |val| update_draft(app, |x| x.notes = val.to_owned()),
        ),
    );

    let cat_field = ui::field_group(move || app.raw("分类", "Category"), category_pills(app));

    let body = if is_additive_tool(tool) {
        view()
            .w_full()
            .gap(px(10.0))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .child(view().flex_1().min_w(px(220.0)).child(name_field))
                    .child(view().flex_1().min_w(px(220.0)).child(key_field)),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .child(view().flex_1().min_w(px(240.0)).child(cat_field))
                    .child(view().flex_1().min_w(px(220.0)).child(website_field)),
            )
            .child(notes_field)
    } else {
        view()
            .w_full()
            .gap(px(10.0))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .child(view().flex_1().min_w(px(220.0)).child(name_field))
                    .child(view().flex_1().min_w(px(240.0)).child(cat_field)),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .child(view().flex_1().min_w(px(220.0)).child(website_field))
                    .child(view().flex_1().min_w(px(220.0)).child(notes_field)),
            )
    };

    ui::section_card(move || app.raw("基础信息", "Basic Information"), body)
}

fn credentials_card(app: AppStore, tool: ToolId, is_official: bool) -> View {
    if is_official {
        return ui::section_card(
            move || app.raw("连接与鉴权", "Connection & Credentials"),
            view()
                .w_full()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(ut::accent_subtle)
                .border_1()
                .border_color(ut::accent_border)
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(icons::icon(icons::INFO_SVG, 15.0, ut::accent_text))
                .child(
                    text(move || {
                        app.raw(
                            "官方直连模式：无需填写 Base URL 与 API Key，客户端将使用内置登录态与官方端点。",
                            "Official direct mode: Base URL and API Key are omitted; the client uses its native login session.",
                        )
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground),
                ),
        );
    }

    let api_key_header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            text("API Key")
                .text_size(px(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().secondary),
        )
        .child(when(
            move || read_draft(app, false, |x| !x.website.trim().is_empty()),
            move || {
                ui::app_link_button(
                    move || app.raw("获取 API Key", "Get API Key"),
                    move || {
                        let url = read_draft(app, String::new(), |x| x.website.trim().to_owned());
                        if !url.is_empty() {
                            let _ = nsh_core::prelude::open_url(&url);
                        }
                    },
                )
            },
        ));

    let show_key_sig = computed(move || read_draft(app, false, |x| x.show_api_key));

    let mut content = view()
        .w_full()
        .gap(px(10.0))
        .child(ui::field_group(
            move || app.raw("接口地址 (Base URL)", "Base URL"),
            ui::app_input(
                move || read_draft(app, String::new(), |x| x.base_url.clone()),
                "https://api.example.com",
                move |val| update_draft(app, |x| x.base_url = val.to_owned()),
            )
            .test_id("prov-input-url"),
        ))
        .child(
            view()
                .w_full()
                .gap(px(6.0))
                .child(api_key_header)
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            ui::app_input(
                                move || read_draft(app, String::new(), |x| x.api_key.clone()),
                                "sk-...",
                                move |val| update_draft(app, |x| x.api_key = val.to_owned()),
                            )
                            .masked(move || !show_key_sig.get())
                            .flex_1()
                            .min_w(px(0.0))
                            .test_id("prov-input-key"),
                        )
                        .child(dynamic(move || {
                            let shown = show_key_sig.get();
                            let icon = if shown { icons::EYE_OFF_SVG } else { icons::EYE_SVG };
                            ui::app_icon_button(icon, "Toggle API key visibility", false, move || {
                                update_draft(app, |x| x.show_api_key = !x.show_api_key);
                            })
                        })),
                ),
        );

    let proto = tool_protocol_controls(app, tool);
    content = content.child(proto);

    ui::section_card(move || app.raw("连接与鉴权", "Connection & Credentials"), content)
}

fn pi_format_pills(app: AppStore, allow_filter: bool) -> View {
    let enabled_exts = app.with_settings(|s| s.enabled_builtin_extensions.clone());
    let all_formats: [(&'static str, &'static str); 8] = [
        ("openai-completions", "OpenAI Chat"),
        ("openai-responses", "OpenAI Responses"),
        ("openai-codex-responses", "Codex Responses"),
        ("anthropic-messages", "Anthropic"),
        ("google-generative-ai", "Gemini"),
        ("bedrock-converse-stream", "Bedrock"),
        ("anyrouter-claude", "AnyRouter Claude"),
        ("anyrouter-codex", "AnyRouter Codex"),
    ];
    let mut row = view().flex_row().flex_wrap().items_center().gap(px(5.0));
    for (val, label) in all_formats {
        if allow_filter && !pi_runtime::is_pi_api_format_allowed(val, &enabled_exts) {
            continue;
        }
        row = row.child(ui::app_pill_button(
            label,
            move || read_draft(app, false, |x| x.pi_api_format == val),
            move || {
                update_draft(app, |x| {
                    x.pi_api_format = val.to_owned();
                    x.api_format = match val {
                        "anyrouter-claude" | "anthropic-messages" => "anthropic".into(),
                        "anyrouter-codex" | "openai-responses" | "openai-codex-responses" => {
                            "openai_responses".into()
                        }
                        _ => "openai_chat".into(),
                    };
                    if val == "anyrouter-claude" {
                        if x.base_url.trim().is_empty()
                            || x.base_url.trim() == "https://anyrouter.top/v1"
                        {
                            x.base_url = "https://anyrouter.top".into();
                        }
                        if x.website.trim().is_empty() {
                            x.website = "https://anyrouter.top".into();
                        }
                    } else if val == "anyrouter-codex" {
                        if x.base_url.trim().is_empty()
                            || x.base_url.trim() == "https://anyrouter.top"
                        {
                            x.base_url = "https://anyrouter.top/v1".into();
                        }
                        if x.website.trim().is_empty() {
                            x.website = "https://anyrouter.top".into();
                        }
                    }
                });
            },
        ));
    }
    row
}

fn tool_protocol_controls(app: AppStore, tool: ToolId) -> View {
    match tool {
        // GPUI does NOT render an API format selector for Claude Code / Desktop.
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => view(),
        ToolId::Pi => {
            let hint_sig = computed(move || read_draft(app, String::new(), |x| x.pi_api_format.clone()));
            view()
                .w_full()
                .gap(px(8.0))
                .child(ui::field_group(
                    move || app.raw("Pi API 格式", "Pi API Format"),
                    pi_format_pills(app, true),
                ))
                .child(when(
                    move || {
                        let f = hint_sig.get();
                        f == "anyrouter-claude" || f == "anyrouter-codex"
                    },
                    move || {
                        ui::callout_banner(
                            BadgeTone::Success,
                            icons::CHECK_SVG,
                            move || {
                                if hint_sig.get() == "anyrouter-claude" {
                                    app.raw(
                                        "已选 AnyRouter Claude Code 协议（/v1/messages?beta=true，自动注入 Claude Code 指纹与工具映射）",
                                        "AnyRouter Claude Code selected (/v1/messages?beta=true with Claude Code fingerprint)",
                                    )
                                } else {
                                    app.raw(
                                        "已选 AnyRouter Codex 协议（/v1/responses，自动注入 Codex 请求指纹）",
                                        "AnyRouter Codex selected (/v1/responses with Codex fingerprint)",
                                    )
                                }
                            },
                        )
                    },
                ))
                .child(
                    view()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    text(move || app.raw("启用 authHeader", "Enable authHeader"))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(move || {
                                        app.raw(
                                            "自动以 Authorization: Bearer 发送 API Key",
                                            "Send API Key via Authorization: Bearer",
                                        )
                                    })
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1),
                                ),
                        )
                        .child(ui::app_switch(
                            move || read_draft(app, false, |x| x.pi_auth_header),
                            "Enable authHeader",
                            move |v| update_draft(app, |x| x.pi_auth_header = v),
                        )),
                )
        }
        ToolId::OpenCode => {
            let mut row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
            for (val, label) in [
                ("@ai-sdk/openai-compatible", "OpenAI Compatible"),
                ("@ai-sdk/anthropic", "Anthropic"),
                ("@ai-sdk/openai", "OpenAI"),
                ("@ai-sdk/google", "Google"),
                ("@ai-sdk/amazon-bedrock", "Amazon Bedrock"),
            ] {
                row = row.child(ui::app_pill_button(
                    label,
                    move || read_draft(app, false, |x| x.pi_api_format == val),
                    move || update_draft(app, |x| x.pi_api_format = val.to_owned()),
                ));
            }
            view()
                .w_full()
                .gap(px(10.0))
                .child(ui::field_group(move || app.raw("SDK 包 (npm)", "SDK Package (npm)"), row))
                .child(ui::field_group(
                    move || app.raw("请求超时 (ms，或填 false 禁用)", "Timeout (ms, or 'false')"),
                    ui::app_input(
                        move || read_draft(app, String::new(), |x| x.opencode_timeout.clone()),
                        "120000",
                        move |v| update_draft(app, |x| x.opencode_timeout = v.to_owned()),
                    ),
                ))
        }
        ToolId::Codex => {
            let mut wire_row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
            for (val, wire_val, api_fmt, zh, en) in [
                ("responses", "responses", "openai_responses", "Responses（原生直连）", "Responses (Native)"),
                ("openai_chat", "chat", "openai", "Chat Completions（需开启路由）", "Chat Completions (Routed)"),
                ("anthropic", "responses", "anthropic", "Anthropic Messages", "Anthropic Messages"),
            ] {
                wire_row = wire_row.child(ui::app_pill_button(
                    move || app.raw(zh, en),
                    move || {
                        read_draft(app, false, |x| match val {
                            "openai_chat" => {
                                x.api_format == "openai" || x.codex_wire_api == "chat"
                            }
                            "anthropic" => x.api_format == "anthropic",
                            _ => {
                                x.api_format != "openai"
                                    && x.api_format != "anthropic"
                                    && x.codex_wire_api != "chat"
                            }
                        })
                    },
                    move || {
                        update_draft(app, |x| {
                            x.codex_wire_api = wire_val.to_owned();
                            x.api_format = api_fmt.to_owned();
                        })
                    },
                ));
            }
            let mut eff_row = view().flex_row().flex_wrap().items_center().gap(px(5.0));
            for (val, zh, en) in [
                ("default", "默认", "Default"),
                ("minimal", "minimal", "minimal"),
                ("low", "low", "low"),
                ("medium", "medium", "medium"),
                ("high", "high", "high"),
                ("xhigh", "xhigh", "xhigh"),
                ("max", "max", "max"),
                ("none", "none", "none"),
            ] {
                eff_row = eff_row.child(ui::app_pill_button(
                    move || app.raw(zh, en),
                    move || read_draft(app, false, |x| x.codex_reasoning_effort == val),
                    move || update_draft(app, |x| x.codex_reasoning_effort = val.to_owned()),
                ));
            }
            view()
                .w_full()
                .gap(px(10.0))
                .child(ui::field_group(
                    move || app.raw("接口协议 (Wire API)", "Wire API"),
                    wire_row,
                ))
                .child(ui::field_group(
                    move || app.raw("默认推理强度", "Reasoning Effort"),
                    eff_row,
                ))
        }
        ToolId::Dsh => {
            let mut api_row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
            for (val, label) in [
                ("openai-completions", "OpenAI Completions"),
                ("openai-responses", "OpenAI Responses"),
                ("anthropic-messages", "Anthropic Messages"),
            ] {
                api_row = api_row.child(ui::app_pill_button(
                    label,
                    move || read_draft(app, false, |x| x.pi_api_format == val),
                    move || update_draft(app, |x| x.pi_api_format = val.to_owned()),
                ));
            }
            let mut eff_row = view().flex_row().flex_wrap().items_center().gap(px(5.0));
            for val in ["default", "off", "minimal", "low", "medium", "high", "xhigh", "max"] {
                eff_row = eff_row.child(ui::app_pill_button(
                    val,
                    move || read_draft(app, false, |x| x.codex_reasoning_effort == val),
                    move || update_draft(app, |x| x.codex_reasoning_effort = val.to_owned()),
                ));
            }
            view()
                .w_full()
                .gap(px(10.0))
                .child(ui::field_group(
                    move || app.raw("API 格式", "API Format"),
                    api_row,
                ))
                .child(ui::field_group(
                    move || app.raw("推理强度", "Reasoning Effort"),
                    eff_row,
                ))
        }
        ToolId::Hermes => {
            let mut row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
            for (val, label) in [
                ("chat_completions", "chat_completions"),
                ("anthropic_messages", "anthropic_messages"),
                ("codex_responses", "codex_responses"),
                ("bedrock_converse", "bedrock_converse"),
            ] {
                row = row.child(ui::app_pill_button(
                    label,
                    move || read_draft(app, false, |x| x.pi_api_format == val),
                    move || update_draft(app, |x| x.pi_api_format = val.to_owned()),
                ));
            }
            ui::field_group(move || app.raw("API 模式 (api_mode)", "API Mode"), row)
        }
        ToolId::OpenClaw => {
            let mut row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
            for (val, label) in [
                ("openai-completions", "OpenAI Completions"),
                ("openai-responses", "OpenAI Responses"),
                ("anthropic-messages", "Anthropic Messages"),
                ("google-generative-ai", "Google Generative AI"),
                ("bedrock-converse-stream", "Bedrock Converse"),
            ] {
                row = row.child(ui::app_pill_button(
                    label,
                    move || read_draft(app, false, |x| x.pi_api_format == val),
                    move || update_draft(app, |x| x.pi_api_format = val.to_owned()),
                ));
            }
            ui::field_group(move || app.raw("API 格式", "API Format"), row)
        }
        ToolId::Mcode => {
            let mut row = view().flex_row().flex_wrap().items_center().gap(px(6.0));
            for (val, label) in [
                ("anthropic-messages", "Anthropic Messages"),
                ("openai-completions", "OpenAI Completions"),
                ("openai-responses", "OpenAI Responses"),
            ] {
                row = row.child(ui::app_pill_button(
                    label,
                    move || read_draft(app, false, |x| x.pi_api_format == val),
                    move || update_draft(app, |x| x.pi_api_format = val.to_owned()),
                ));
            }
            ui::field_group(move || app.raw("API 格式", "API Format"), row)
        }
        _ => view(),
    }
}

// ---------------------------------------------------------------------------
// Model Configuration Sections
// ---------------------------------------------------------------------------

fn models_section(app: AppStore, tool: ToolId) -> View {
    match tool {
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => claude_models_card(app),
        ToolId::Codex => codex_models_cards(app),
        ToolId::Pi
        | ToolId::Mcode
        | ToolId::OpenCode
        | ToolId::OpenClaw
        | ToolId::Hermes
        | ToolId::Dsh => multi_models_card(app, tool),
        _ => single_model_card(app),
    }
}

fn fetched_count_badge(app: AppStore) -> impl IntoElement {
    let count_sig = computed(move || read_draft(app, 0usize, |x| x.fetched_models.len()));
    when(
        move || count_sig.get() > 0,
        move || {
            ui::badge(
                move || {
                    let n = count_sig.get();
                    app.raw(&format!("已获取 {n} 个模型"), &format!("{n} fetched"))
                },
                BadgeTone::Accent,
            )
        },
    )
}

fn single_model_card(app: AppStore) -> View {
    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || app.raw("模型配置", "Model Configuration"))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(fetched_count_badge(app)),
        )
        .child(fetch_models_button(app));

    ui::section_card_header(
        header,
        view()
            .w_full()
            .gap(px(8.0))
            .child(fetch_error_strip(app))
            .child(ui::field_group(
                move || app.raw("默认模型", "Default Model"),
                model_picker_input(
                    app,
                    Some("prov-input-model"),
                    "model-name",
                    "Default model",
                    false,
                    move || read_draft(app, String::new(), |x| x.model.clone()),
                    move |v| update_draft(app, |x| x.model = v.to_owned()),
                    move |fm| update_draft(app, |x| x.model = fm.id),
                ),
            )),
    )
}

fn claude_models_card(app: AppStore) -> View {
    let header = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(move || app.raw("模型角色映射", "Model Role Mapping"))
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                )
                                .child(fetched_count_badge(app)),
                        )
                        .child(
                            text(move || {
                                app.raw(
                                    "为 Sonnet / Opus / Haiku / Subagent / Fable 指定实际请求模型与菜单显示名",
                                    "Map Sonnet, Opus, Haiku, Subagent, and Fable roles to upstream models",
                                )
                            })
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(ui::app_button_icon(
                    icons::WAND_SVG,
                    move || app.raw("一键设置", "Quick Set"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || {
                        let mut applied = false;
                        update_draft(app, |x| {
                            let base = [
                                x.model.trim(),
                                x.sonnet_model.trim(),
                                x.opus_model.trim(),
                                x.haiku_model.trim(),
                            ]
                            .into_iter()
                            .find(|s| !s.is_empty())
                            .map(str::to_owned);
                            let Some(base) = base else {
                                return;
                            };
                            x.model = base.clone();
                            x.sonnet_model = base.clone();
                            x.opus_model = base.clone();
                            x.haiku_model = base.clone();
                            x.subagent_model = base.clone();
                            x.fable_model = base.clone();
                            if x.sonnet_name.trim().is_empty() {
                                x.sonnet_name = base.clone();
                            }
                            if x.opus_name.trim().is_empty() {
                                x.opus_name = base.clone();
                            }
                            if x.haiku_name.trim().is_empty() {
                                x.haiku_name = base.clone();
                            }
                            if x.fable_name.trim().is_empty() {
                                x.fable_name = base;
                            }
                            applied = true;
                        });
                        if applied {
                            app.show_toast(app.raw("已应用到所有角色", "Applied to all roles"), false);
                        } else {
                            app.show_toast(
                                app.raw("请先填写或选择一个模型", "Enter or select a model first"),
                                true,
                            );
                        }
                    },
                ))
                .child(fetch_models_button(app)),
        );

    let role_row = |label: &'static str,
                    has_name: bool,
                    get_name: fn(&ProviderDialogDraft) -> String,
                    set_name: fn(&mut ProviderDialogDraft, String),
                    get_model: fn(&ProviderDialogDraft) -> String,
                    set_model: fn(&mut ProviderDialogDraft, String),
                    get_1m: fn(&ProviderDialogDraft) -> bool,
                    set_1m: fn(&mut ProviderDialogDraft, bool),
                    placeholder: &'static str| {
        let is_1m = move || read_draft(app, false, get_1m);
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                text(label)
                    .w(px(72.0))
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().foreground),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(120.0))
                    .child(if has_name {
                        ui::app_input(
                            move || read_draft(app, String::new(), get_name),
                            move || app.raw("显示名称", "Display Name").to_string(),
                            move |v| update_draft(app, |x| set_name(x, v.to_owned())),
                        )
                        .into_element()
                    } else {
                        view()
                            .w_full()
                            .h(px(32.0))
                            .px(px(10.0))
                            .flex_row()
                            .items_center()
                            .rounded(move || theme().radius)
                            .bg(ut::table_header)
                            .border_1()
                            .border_color(move || theme().border)
                            .child(
                                text(move || {
                                    app.raw("Subagent 不显示在菜单中", "Not shown in menu")
                                })
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1),
                            )
                            .into_element()
                    }),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(150.0))
                    .child(model_picker_input(
                        app,
                        None,
                        placeholder,
                        label,
                        true,
                        move || read_draft(app, String::new(), get_model),
                        move |v| update_draft(app, |x| set_model(x, v.to_owned())),
                        move |fm| {
                            update_draft(app, |x| {
                                set_model(x, fm.id.clone());
                                if has_name {
                                    let dn = fm
                                        .display_name
                                        .as_deref()
                                        .filter(|s| !s.trim().is_empty())
                                        .unwrap_or(&fm.id);
                                    set_name(x, dn.to_owned());
                                }
                            });
                        },
                    )),
            )
            .child(
                ui::app_pill_button(
                    "1M",
                    is_1m,
                    move || {
                        update_draft(app, |x| {
                            let next = !get_1m(x);
                            set_1m(x, next);
                        })
                    },
                )
                .w(px(46.0))
                .h(px(32.0))
                .flex_shrink_0(),
            )
    };

    let col_headers = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .pb(px(2.0))
        .child(
            text(move || app.raw("角色", "Role"))
                .w(px(72.0))
                .text_size(px(10.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || app.raw("显示名称", "Display Name"))
                .flex_1()
                .min_w(px(120.0))
                .text_size(px(10.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || app.raw("请求模型 ID", "Request Model"))
                .flex_1()
                .min_w(px(150.0))
                .text_size(px(10.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            view()
                .w(px(46.0))
                .flex_shrink_0()
                .flex_row()
                .justify_center()
                .child(
                    text("1M")
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                ),
        );

    ui::section_card_header(
        header,
        view()
            .w_full()
            .gap(px(8.0))
            .child(fetch_error_strip(app))
            .child(col_headers)
            .child(role_row(
                "Sonnet",
                true,
                |x| x.sonnet_name.clone(),
                |x, v| x.sonnet_name = v,
                |x| x.sonnet_model.clone(),
                |x, v| x.sonnet_model = v,
                |x| x.sonnet_1m,
                |x, v| x.sonnet_1m = v,
                "claude-sonnet-4-5",
            ))
            .child(role_row(
                "Opus",
                true,
                |x| x.opus_name.clone(),
                |x, v| x.opus_name = v,
                |x| x.opus_model.clone(),
                |x, v| x.opus_model = v,
                |x| x.opus_1m,
                |x, v| x.opus_1m = v,
                "claude-opus-4-6",
            ))
            .child(role_row(
                "Haiku",
                true,
                |x| x.haiku_name.clone(),
                |x, v| x.haiku_name = v,
                |x| x.haiku_model.clone(),
                |x, v| x.haiku_model = v,
                |x| x.haiku_1m,
                |x, v| x.haiku_1m = v,
                "claude-haiku-4-5",
            ))
            .child(role_row(
                "Subagent",
                false,
                |_| String::new(),
                |_, _| {},
                |x| x.subagent_model.clone(),
                |x, v| x.subagent_model = v,
                |x| x.subagent_1m,
                |x, v| x.subagent_1m = v,
                "claude-sonnet-4-5",
            ))
            .child(role_row(
                "Fable",
                true,
                |x| x.fable_name.clone(),
                |x, v| x.fable_name = v,
                |x| x.fable_model.clone(),
                |x, v| x.fable_model = v,
                |x| x.fable_1m,
                |x, v| x.fable_1m = v,
                "claude-fable",
            ))
            .child(
                view()
                    .w_full()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(move || theme().border)
                    .gap(px(5.0))
                    .child(
                        text(move || app.raw("兜底默认模型 (ANTHROPIC_MODEL)", "Fallback Default Model"))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().secondary),
                    )
                    .child(model_picker_input(
                        app,
                        Some("prov-input-model"),
                        "claude-sonnet-4-5",
                        "Fallback default model",
                        false,
                        move || read_draft(app, String::new(), |x| x.model.clone()),
                        move |v| update_draft(app, |x| x.model = v.to_owned()),
                        move |fm| update_draft(app, |x| x.model = fm.id),
                    ))
                    .child(
                        text(move || {
                            app.raw(
                                "当角色未单独指定时使用；点击「一键设置」可同步填充全部 5 个角色。",
                                "Used when a role is unset. Click Quick Set to fill all 5 roles.",
                            )
                        })
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            ),
    )
}

fn codex_models_cards(app: AppStore) -> View {
    let default_header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || app.raw("默认模型", "Default Model"))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(fetched_count_badge(app)),
        )
        .child(fetch_models_button(app));

    let default_card = ui::section_card_header(
        default_header,
        view()
            .w_full()
            .gap(px(8.0))
            .child(fetch_error_strip(app))
            .child(model_picker_input(
                app,
                Some("prov-input-model"),
                "gpt-5-codex",
                "Codex default model",
                false,
                move || read_draft(app, String::new(), |x| x.model.clone()),
                move |v| update_draft(app, |x| x.model = v.to_owned()),
                move |fm| update_draft(app, |x| x.model = fm.id),
            )),
    );

    let len_sig = computed(move || read_draft(app, 0usize, |x| x.codex_catalog_models.len()));
    let fetched_count_sig = computed(move || read_draft(app, 0usize, |x| x.fetched_models.len()));
    let uids_sig = computed(move || {
        read_draft(app, Vec::<u64>::new(), |x| {
            x.codex_catalog_models.iter().map(|m| m.uid).collect()
        })
    });
    let catalog_header = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || app.raw("模型映射列表 (modelCatalog)", "Model Mapping (modelCatalog)"))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(ui::badge(move || format!("{}", len_sig.get()), BadgeTone::Neutral)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(fetch_models_button(app))
                .child(when(
                    move || fetched_count_sig.get() > 0,
                    move || {
                        multi_pick_popover(
                            app,
                            move |id| {
                                read_draft(app, false, |x| {
                                    x.codex_catalog_models.iter().any(|m| m.model == id)
                                })
                            },
                            move |fm| {
                                let mut added = false;
                                update_draft(app, |x| {
                                    if let Some(pos) = x
                                        .codex_catalog_models
                                        .iter()
                                        .position(|m| m.model == fm.id)
                                    {
                                        x.codex_catalog_models.remove(pos);
                                    } else {
                                        let mut item = CodexCatalogModelDraft::new_default();
                                        item.model = fm.id.clone();
                                        item.display_name = fm
                                            .display_name
                                            .as_deref()
                                            .filter(|s| !s.trim().is_empty())
                                            .unwrap_or(&fm.id)
                                            .to_owned();
                                        if let Some(ctx) = fm.context_length
                                            && ctx > 0
                                        {
                                            item.context_window = ctx.to_string();
                                        }
                                        item.reasoning_levels =
                                            mh::infer_codex_reasoning_levels(&fm.id);
                                        x.codex_catalog_models.push(item);
                                        added = true;
                                    }
                                });
                                app.show_toast(
                                    if added {
                                        app.raw(&format!("已添加 {}", fm.id), &format!("Added {}", fm.id))
                                    } else {
                                        app.raw(&format!("已移除 {}", fm.id), &format!("Removed {}", fm.id))
                                    },
                                    false,
                                );
                            },
                        )
                    },
                ))
                .child(ui::app_button_icon(
                    icons::PLUS_SVG,
                    move || app.raw("添加映射", "Add Model"),
                    ButtonVariant::Primary,
                    ButtonSize::Sm,
                    move || {
                        update_draft(app, |x| {
                            x.codex_catalog_models.push(CodexCatalogModelDraft::new_default());
                        });
                        app.show_toast(app.raw("已添加模型行", "Model row added"), false);
                    },
                )),
        );

    let catalog_card = ui::section_card_header(
        catalog_header,
        view()
            .w_full()
            .gap(px(8.0))
            .child(fetch_error_strip(app))
            .child(when(
                move || len_sig.get() == 0,
                move || {
                    view().child(
                        text(move || {
                            app.raw(
                                "暂无自定义模型映射，点击右上角「选择添加」或「添加映射」。",
                                "No catalog models yet. Click Pick Models or Add Model above.",
                            )
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    )
                },
            ))
            .child(when(
                move || len_sig.get() > 0,
                move || {
                    let catalog_headers = view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(10.0))
                        .child(
                            text(move || app.raw("菜单显示名", "Menu Display Name"))
                                .w(px(150.0))
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(move || app.raw("实际请求模型", "Actual Request Model"))
                                .flex_1()
                                .min_w(px(140.0))
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(move || app.raw("上下文窗口", "Context Window"))
                                .w(px(108.0))
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(view().size(px(28.0)).flex_shrink_0());
                    view()
                        .w_full()
                        .gap(px(6.0))
                        .child(catalog_headers)
                        .child(each(
                            move || uids_sig.get(),
                            |uid| *uid,
                            move |uid_sig, _idx_sig| {
                                let find_idx = move |x: &ProviderDialogDraft| -> Option<usize> {
                                    let target = uid_sig.get_untracked();
                                    x.codex_catalog_models.iter().position(|m| m.uid == target)
                                };
                                let mut eff_pills = view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        text(move || app.raw("推理档位:", "Efforts:"))
                                            .text_size(px(10.5))
                                            .text_color(move || theme().muted_foreground)
                                            .pr(px(2.0)),
                                    );
                                for lvl in mh::CODEX_CATALOG_EFFORTS {
                                    let has_lvl = move || {
                                        read_draft(app, false, |x| {
                                            find_idx(x)
                                                .and_then(|i| x.codex_catalog_models.get(i))
                                                .is_some_and(|m| {
                                                    m.reasoning_levels
                                                        .split(',')
                                                        .any(|s| s.trim() == *lvl)
                                                })
                                        })
                                    };
                                    eff_pills = eff_pills.child(ui::app_pill_button(*lvl, has_lvl, move || {
                                        update_draft(app, |x| {
                                            if let Some(i) = find_idx(x)
                                                && let Some(m) = x.codex_catalog_models.get_mut(i)
                                            {
                                                let mut parts: Vec<String> = m
                                                    .reasoning_levels
                                                    .split(',')
                                                    .map(str::trim)
                                                    .filter(|s| !s.is_empty())
                                                    .map(str::to_owned)
                                                    .collect();
                                                if let Some(pos) = parts.iter().position(|p| p == *lvl) {
                                                    parts.remove(pos);
                                                } else {
                                                    parts.push((*lvl).to_owned());
                                                }
                                                m.reasoning_levels =
                                                    mh::parse_codex_reasoning_levels(&parts.join(","))
                                                        .join(",");
                                            }
                                        });
                                    }));
                                }
                                let has_any_lvl = move || {
                                    read_draft(app, false, |x| {
                                        find_idx(x)
                                            .and_then(|i| x.codex_catalog_models.get(i))
                                            .is_some_and(|m| !m.reasoning_levels.trim().is_empty())
                                    })
                                };

                                view()
                                    .w_full()
                                    .p(px(10.0))
                                    .gap(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(move || theme().card)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                ui::app_input(
                                                    move || {
                                                        read_draft(app, String::new(), |x| {
                                                            find_idx(x)
                                                                .and_then(|i| x.codex_catalog_models.get(i))
                                                                .map(|m| m.display_name.clone())
                                                                .unwrap_or_default()
                                                        })
                                                    },
                                                    move || app.raw("显示名称", "Display Name").to_string(),
                                                    move |v| {
                                                        update_draft(app, |x| {
                                                            if let Some(i) = find_idx(x)
                                                                && let Some(m) = x.codex_catalog_models.get_mut(i)
                                                            {
                                                                m.display_name = v.to_owned();
                                                            }
                                                        });
                                                    },
                                                )
                                                .w(px(150.0)),
                                            )
                                            .child(
                                                view().flex_1().min_w(px(140.0)).child(
                                                    model_picker_input(
                                                        app,
                                                        None,
                                                        "model-id",
                                                        "Codex catalog model",
                                                        false,
                                                        move || {
                                                            read_draft(app, String::new(), |x| {
                                                                find_idx(x)
                                                                    .and_then(|i| x.codex_catalog_models.get(i))
                                                                    .map(|m| m.model.clone())
                                                                    .unwrap_or_default()
                                                            })
                                                        },
                                                        move |v| {
                                                            update_draft(app, |x| {
                                                                if let Some(i) = find_idx(x)
                                                                    && let Some(m) = x.codex_catalog_models.get_mut(i)
                                                                {
                                                                    m.model = v.to_owned();
                                                                }
                                                            });
                                                        },
                                                        move |fm| {
                                                            update_draft(app, |x| {
                                                                if let Some(i) = find_idx(x)
                                                                    && let Some(m) = x.codex_catalog_models.get_mut(i)
                                                                {
                                                                    m.model = fm.id.clone();
                                                                    m.display_name = fm
                                                                        .display_name
                                                                        .unwrap_or_else(|| fm.id.clone());
                                                                    if let Some(ctx) = fm.context_length
                                                                        && ctx > 0
                                                                    {
                                                                        m.context_window = ctx.to_string();
                                                                    }
                                                                    if m.reasoning_levels.trim().is_empty() {
                                                                        m.reasoning_levels =
                                                                            mh::infer_codex_reasoning_levels(&fm.id);
                                                                    }
                                                                }
                                                            });
                                                        },
                                                    ),
                                                ),
                                            )
                                            .child(
                                                ui::app_input(
                                                    move || {
                                                        read_draft(app, String::new(), |x| {
                                                            find_idx(x)
                                                                .and_then(|i| x.codex_catalog_models.get(i))
                                                                .map(|m| m.context_window.clone())
                                                                .unwrap_or_default()
                                                        })
                                                    },
                                                    "128000",
                                                    move |v| {
                                                        update_draft(app, |x| {
                                                            if let Some(i) = find_idx(x)
                                                                && let Some(m) = x.codex_catalog_models.get_mut(i)
                                                            {
                                                                m.context_window = v.to_owned();
                                                            }
                                                        });
                                                    },
                                                )
                                                .w(px(108.0)),
                                            )
                                            .child(ui::app_icon_button(
                                                icons::TRASH_SVG,
                                                "Remove model",
                                                true,
                                                move || {
                                                    update_draft(app, |x| {
                                                        if let Some(i) = find_idx(x) {
                                                            x.codex_catalog_models.remove(i);
                                                        }
                                                    });
                                                    app.show_toast(
                                                        app.raw("模型已移除", "Model removed"),
                                                        false,
                                                    );
                                                },
                                            )),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(6.0))
                                            .child(eff_pills)
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .child(ui::app_chip_button(
                                                        move || app.raw("开启 XHigh & Max", "Enable XHigh & Max"),
                                                        move || {
                                                            update_draft(app, |x| {
                                                                if let Some(i) = find_idx(x)
                                                                    && let Some(m) = x.codex_catalog_models.get_mut(i)
                                                                {
                                                                    m.reasoning_levels = mh::merge_codex_reasoning_levels(
                                                                        &m.reasoning_levels,
                                                                        &["low", "medium", "high", "xhigh", "max"],
                                                                    );
                                                                }
                                                            });
                                                        },
                                                    ))
                                                    .child(when(has_any_lvl, move || {
                                                        ui::app_chip_button(
                                                            move || app.raw("清空", "Clear"),
                                                            move || {
                                                                update_draft(app, |x| {
                                                                    if let Some(i) = find_idx(x)
                                                                        && let Some(m) = x.codex_catalog_models.get_mut(i)
                                                                    {
                                                                        m.reasoning_levels.clear();
                                                                    }
                                                                });
                                                            },
                                                        )
                                                    })),
                                            ),
                                    )
                            },
                        ))
                },
            )),
    );

    view().w_full().gap(px(12.0)).child(default_card).child(catalog_card)
}

fn multi_models_card(app: AppStore, tool: ToolId) -> View {
    let count_sig = computed(move || read_draft(app, 0usize, |x| x.pi_models.len()));
    let fetched_count_sig = computed(move || read_draft(app, 0usize, |x| x.fetched_models.len()));
    let uids_sig = computed(move || {
        read_draft(app, Vec::<u64>::new(), |x| {
            x.pi_models.iter().map(|m| m.uid).collect()
        })
    });

    let header = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || app.raw("模型配置与列表", "Models Configuration"))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(ui::badge(move || format!("{}", count_sig.get()), BadgeTone::Neutral))
                .child(fetched_count_badge(app)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(fetch_models_button(app))
                .child(when(
                    move || fetched_count_sig.get() > 0,
                    move || {
                        multi_pick_popover(
                            app,
                            move |id| {
                                read_draft(app, false, |x| x.pi_models.iter().any(|m| m.id == id))
                            },
                            move |fm| {
                                let mut added = false;
                                update_draft(app, |x| {
                                    if let Some(pos) = x.pi_models.iter().position(|m| m.id == fm.id) {
                                        let min_rows = if matches!(x.tool, ToolId::Pi | ToolId::OpenClaw | ToolId::Mcode) {
                                            1
                                        } else {
                                            0
                                        };
                                        if x.pi_models.len() > min_rows {
                                            x.pi_models.remove(pos);
                                        }
                                    } else {
                                        let opt_limits = mh::is_optional_limits_tool(x.tool);
                                        let mut item = PiModelDraft::new_default(x.tool);
                                        item.id = fm.id.clone();
                                        item.name = fm
                                            .display_name
                                            .as_deref()
                                            .filter(|s| !s.trim().is_empty())
                                            .unwrap_or(&fm.id)
                                            .to_owned();
                                        if let Some(ctx) = fm.context_length
                                            && ctx > 0
                                        {
                                            item.context_window = ctx.to_string();
                                        } else if opt_limits {
                                            item.context_window.clear();
                                        }
                                        if opt_limits {
                                            item.max_tokens.clear();
                                        }
                                        let lower = fm.id.to_ascii_lowercase();
                                        if let Some((mut tmap, adaptive)) =
                                            mh::infer_pi_thinking_profile(&fm.id, &x.pi_api_format)
                                        {
                                            item.reasoning = true;
                                            if x.tool != ToolId::OpenCode {
                                                item.force_adaptive_thinking = adaptive;
                                            } else {
                                                tmap.retain(|_, v| !v.is_null());
                                            }
                                            if !tmap.is_empty() {
                                                item.raw_thinking_level_map = Some(tmap);
                                            }
                                        } else if lower.contains("reasoner")
                                            || lower.contains("-r1")
                                            || lower.contains("claude")
                                            || lower.starts_with("o1")
                                            || lower.starts_with("o3")
                                        {
                                            item.reasoning = true;
                                        }
                                        item.is_expanded = false;
                                        if x.pi_models.len() == 1 && x.pi_models[0].id.trim().is_empty() {
                                            x.pi_models[0] = item;
                                        } else {
                                            x.pi_models.push(item);
                                        }
                                        added = true;
                                    }
                                });
                                app.show_toast(
                                    if added {
                                        app.raw(&format!("已添加模型 {}", fm.id), &format!("Added {}", fm.id))
                                    } else {
                                        app.raw(&format!("已移除模型 {}", fm.id), &format!("Removed {}", fm.id))
                                    },
                                    false,
                                );
                            },
                        )
                    },
                ))
                .child(when(
                    move || fetched_count_sig.get() > 0,
                    move || {
                        ui::app_button_icon(
                            icons::DOWNLOAD_SVG,
                            move || app.raw("全部导入", "Import All"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || {
                                let mut added = 0usize;
                                update_draft(app, |x| {
                                    let opt_limits = mh::is_optional_limits_tool(x.tool);
                                    if x.pi_models.len() == 1 && x.pi_models[0].id.trim().is_empty() {
                                        x.pi_models.clear();
                                    }
                                    for fm in &x.fetched_models {
                                        if x.pi_models.iter().any(|m| m.id == fm.id) {
                                            continue;
                                        }
                                        let mut item = PiModelDraft::new_default(x.tool);
                                        item.id = fm.id.clone();
                                        item.name = fm
                                            .display_name
                                            .as_deref()
                                            .filter(|s| !s.trim().is_empty())
                                            .unwrap_or(&fm.id)
                                            .to_owned();
                                        if let Some(ctx) = fm.context_length
                                            && ctx > 0
                                        {
                                            item.context_window = ctx.to_string();
                                        } else if opt_limits {
                                            item.context_window.clear();
                                        }
                                        if opt_limits {
                                            item.max_tokens.clear();
                                        }
                                        let lower = fm.id.to_ascii_lowercase();
                                        let inferred =
                                            mh::infer_pi_thinking_profile(&fm.id, &x.pi_api_format);
                                        if let Some((mut tmap, adaptive)) = inferred {
                                            item.reasoning = true;
                                            if x.tool != ToolId::OpenCode {
                                                item.force_adaptive_thinking = adaptive;
                                            } else {
                                                tmap.retain(|_, v| !v.is_null());
                                            }
                                            if !tmap.is_empty() {
                                                item.raw_thinking_level_map = Some(tmap);
                                            }
                                        } else if lower.contains("reasoner")
                                            || lower.contains("-r1")
                                            || lower.contains("claude")
                                            || lower.starts_with("o1")
                                            || lower.starts_with("o3")
                                        {
                                            item.reasoning = true;
                                        }
                                        item.is_expanded = false;
                                        x.pi_models.push(item);
                                        added += 1;
                                    }
                                });
                                app.show_toast(
                                    app.raw(
                                        &format!("已导入 {added} 个模型"),
                                        &format!("Imported {added} model(s)"),
                                    ),
                                    false,
                                );
                            },
                        )
                    },
                ))
                .child(ui::app_button_icon(
                    icons::PLUS_SVG,
                    move || app.raw("添加模型", "Add Model"),
                    ButtonVariant::Primary,
                    ButtonSize::Sm,
                    move || {
                        update_draft(app, |x| {
                            let m = PiModelDraft::new_default(x.tool);
                            x.pi_models.push(m);
                        });
                        app.show_toast(app.raw("已添加模型行", "Model row added"), false);
                    },
                )),
        );

    ui::section_card_header(
        header,
        view()
            .w_full()
            .gap(px(6.0))
            .child(fetch_error_strip(app))
            .child(when(
                move || count_sig.get() == 0,
                move || {
                    view().child(
                        text(move || {
                            app.raw(
                                "尚未配置模型。点击「获取模型」或「添加模型」开始。",
                                "No models configured yet. Fetch upstream models or click Add Model.",
                            )
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    )
                },
            ))
            .child(when(
                move || count_sig.get() > 0,
                move || {
                    let col_headers = view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .child(view().size(px(28.0)).flex_shrink_0())
                        .child(
                            text(move || app.raw("模型 ID (Model ID)", "Model ID"))
                                .flex_1()
                                .min_w(px(140.0))
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(move || app.raw("显示名称 (Display Name)", "Display Name"))
                                .flex_1()
                                .min_w(px(120.0))
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(view().size(px(28.0)).flex_shrink_0());
                    view()
                        .w_full()
                        .gap(px(6.0))
                        .child(col_headers)
                        .child(each(
                            move || uids_sig.get(),
                            |uid| *uid,
                            move |uid_sig, _idx_sig| pi_model_row(app, tool, uid_sig),
                        ))
                },
            )),
    )
}

fn pi_model_row(app: AppStore, tool: ToolId, uid_sig: ReadSignal<u64>) -> View {
    let find_idx = move |x: &ProviderDialogDraft| -> Option<usize> {
        let target = uid_sig.get_untracked();
        x.pi_models.iter().position(|m| m.uid == target)
    };
    let expanded_sig = computed(move || {
        read_draft(app, false, |x| {
            find_idx(x).and_then(|i| x.pi_models.get(i)).is_some_and(|m| m.is_expanded)
        })
    });
    let reasoning_sig = computed(move || {
        read_draft(app, false, |x| {
            find_idx(x).and_then(|i| x.pi_models.get(i)).is_some_and(|m| m.reasoning)
        })
    });
    let thinking_exp_sig = computed(move || {
        read_draft(app, false, |x| {
            find_idx(x)
                .and_then(|i| x.pi_models.get(i))
                .is_some_and(|m| m.is_thinking_map_expanded)
        })
    });
    let min_rows: usize = if matches!(tool, ToolId::Pi | ToolId::OpenClaw | ToolId::Mcode) {
        1
    } else {
        0
    };
    let opt_limits = mh::is_optional_limits_tool(tool);

    let header_bar = view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(dynamic(move || {
            let exp = expanded_sig.get();
            let icon = if exp { icons::CHEVRON_DOWN_SVG } else { icons::CHEVRON_RIGHT_SVG };
            ui::app_icon_button(icon, "Toggle model details", false, move || {
                update_draft(app, |x| {
                    if let Some(i) = find_idx(x)
                        && let Some(m) = x.pi_models.get_mut(i)
                    {
                        m.is_expanded = !m.is_expanded;
                    }
                });
            })
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(140.0))
                .child(model_picker_input(
                    app,
                    None,
                    "model-id",
                    "Model ID",
                    false,
                    move || {
                        read_draft(app, String::new(), |x| {
                            find_idx(x)
                                .and_then(|i| x.pi_models.get(i))
                                .map(|m| m.id.clone())
                                .unwrap_or_default()
                        })
                    },
                    move |v| {
                        update_draft(app, |x| {
                            if let Some(i) = find_idx(x)
                                && let Some(m) = x.pi_models.get_mut(i)
                            {
                                m.id = v.to_owned();
                            }
                        });
                    },
                    move |fm| {
                        update_draft(app, |x| {
                            let api_fmt = x.pi_api_format.clone();
                            let t = x.tool;
                            if let Some(i) = find_idx(x)
                                && let Some(m) = x.pi_models.get_mut(i)
                            {
                                m.id = fm.id.clone();
                                m.name = fm
                                    .display_name
                                    .unwrap_or_else(|| fm.id.clone());
                                if let Some(ctx) = fm.context_length
                                    && ctx > 0
                                {
                                    m.context_window = ctx.to_string();
                                }
                                if let Some((mut tmap, adaptive)) =
                                    mh::infer_pi_thinking_profile(&fm.id, &api_fmt)
                                {
                                    m.reasoning = true;
                                    if t != ToolId::OpenCode {
                                        m.force_adaptive_thinking = adaptive;
                                    } else {
                                        tmap.retain(|_, v| !v.is_null());
                                    }
                                    if m.raw_thinking_level_map.as_ref().is_none_or(|c| c.is_empty())
                                        && !tmap.is_empty()
                                    {
                                        m.raw_thinking_level_map = Some(tmap);
                                    }
                                }
                            }
                        });
                    },
                )),
        )
        .child(
            view().flex_1().min_w(px(120.0)).child(ui::app_input(
                move || {
                    read_draft(app, String::new(), |x| {
                        find_idx(x)
                            .and_then(|i| x.pi_models.get(i))
                            .map(|m| m.name.clone())
                            .unwrap_or_default()
                    })
                },
                move || app.raw("显示名（可选）", "Display Name").to_string(),
                move |v| {
                    update_draft(app, |x| {
                        if let Some(i) = find_idx(x)
                            && let Some(m) = x.pi_models.get_mut(i)
                        {
                            m.name = v.to_owned();
                        }
                    });
                },
            )),
        )
        .child(ui::app_icon_button(icons::TRASH_SVG, "Remove model", true, move || {
            let mut removed = false;
            update_draft(app, |x| {
                if x.pi_models.len() > min_rows
                    && let Some(i) = find_idx(x)
                {
                    x.pi_models.remove(i);
                    removed = true;
                }
            });
            if removed {
                app.show_toast(app.raw("模型已移除", "Model removed"), false);
            } else {
                app.show_toast(
                    app.raw("至少保留一个模型", "At least one model is required"),
                    true,
                );
            }
        }));

    view()
        .w_full()
        .p(px(8.0))
        .gap(px(6.0))
        .rounded(px(8.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(header_bar)
        .child(dynamic(move || {
            if !expanded_sig.get() {
                return view();
            }
            let fmt_sig = computed(move || read_draft(app, String::new(), |x| x.pi_api_format.clone()));
            let adaptive_sig = computed(move || {
                read_draft(app, false, |x| {
                    find_idx(x)
                        .and_then(|i| x.pi_models.get(i))
                        .is_some_and(|m| m.force_adaptive_thinking)
                })
            });

            untracked(|| {
                let desc_toggle_row = |title: SharedString,
                                       desc: SharedString,
                                       checked: Box<dyn Fn() -> bool>,
                                       on_change: Box<dyn Fn(bool)>| {
                    view()
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .rounded(px(7.0))
                        .bg(ut::table_header)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(1.0))
                                .child(
                                    text(title)
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(desc)
                                        .text_size(px(10.5))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child(ui::app_switch_sm(
                            move || checked(),
                            "Toggle option",
                            move |v| on_change(v),
                        ))
                };

                let mut detail = view()
                    .w_full()
                    .ml(px(12.0))
                    .pl(px(14.0))
                    .pt(px(4.0))
                    .pb(px(2.0))
                    .gap(px(6.0))
                    .border_l(px(2.0))
                    .border_color(move || theme().border)
                    .child(desc_toggle_row(
                        app.raw("推理 / 思考能力 (Reasoning)", "Reasoning"),
                        app.raw(
                            "开启后可配置思考档位与推理参数",
                            "Enable thinking levels and reasoning parameters",
                        ),
                        Box::new(move || {
                            read_draft(app, false, |x| {
                                find_idx(x).and_then(|i| x.pi_models.get(i)).is_some_and(|m| m.reasoning)
                            })
                        }),
                        Box::new(move |v| {
                            update_draft(app, |x| {
                                let fmt = x.pi_api_format.clone();
                                let t = x.tool;
                                if let Some(i) = find_idx(x)
                                    && let Some(m) = x.pi_models.get_mut(i)
                                {
                                    m.reasoning = v;
                                    if v && m.raw_thinking_level_map.is_none()
                                        && let Some((mut tm, ad)) = mh::infer_pi_thinking_profile(&m.id, &fmt)
                                    {
                                        if t == ToolId::OpenCode {
                                            tm.retain(|_, val| !val.is_null());
                                        } else {
                                            m.force_adaptive_thinking = ad;
                                        }
                                        if !tm.is_empty() {
                                            m.raw_thinking_level_map = Some(tm);
                                        }
                                    }
                                }
                            });
                        }),
                    ))
                    .child(desc_toggle_row(
                        app.raw("图片输入 (Image Input)", "Image Input"),
                        app.raw(
                            "允许向该模型发送图片/多模态内容",
                            "Allow sending images to this model",
                        ),
                        Box::new(move || {
                            read_draft(app, false, |x| {
                                find_idx(x).and_then(|i| x.pi_models.get(i)).is_some_and(|m| m.image_input)
                            })
                        }),
                        Box::new(move |v| {
                            update_draft(app, |x| {
                                if let Some(i) = find_idx(x)
                                    && let Some(m) = x.pi_models.get_mut(i)
                                {
                                    m.image_input = v;
                                }
                            });
                        }),
                    ));

                if tool == ToolId::Pi {
                    detail = detail.child(when(
                        move || {
                            let fmt = fmt_sig.get();
                            let is_anth = fmt == "anthropic-messages"
                                || fmt == "anyrouter-claude"
                                || fmt == "bedrock-converse-stream";
                            is_anth || adaptive_sig.get()
                        },
                        move || {
                            view()
                                .w_full()
                                .px(px(10.0))
                                .py(px(7.0))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .rounded(px(7.0))
                                .bg(ut::table_header)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .gap(px(1.0))
                                        .child(
                                            text(move || {
                                                app.raw(
                                                    "自适应思考 (Adaptive Thinking)",
                                                    "Adaptive Thinking (compat)",
                                                )
                                            })
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(
                                            text(move || {
                                                app.raw(
                                                    "为 Anthropic 协议强制启用自适应思考（开启时自动启用 Reasoning）",
                                                    "Force adaptive thinking on Anthropic protocol (auto-enables Reasoning)",
                                                )
                                            })
                                            .text_size(px(10.5))
                                            .text_color(move || theme().muted_foreground),
                                        ),
                                )
                                .child(ui::app_switch_sm(
                                    move || adaptive_sig.get(),
                                    "Adaptive Thinking",
                                    move |v| {
                                        update_draft(app, |x| {
                                            let fmt = x.pi_api_format.clone();
                                            if let Some(i) = find_idx(x)
                                                && let Some(m) = x.pi_models.get_mut(i)
                                            {
                                                m.force_adaptive_thinking = v;
                                                if v {
                                                    m.reasoning = true;
                                                    if m.raw_thinking_level_map.is_none()
                                                        && let Some((tm, _)) = mh::infer_pi_thinking_profile(&m.id, &fmt)
                                                        && !tm.is_empty()
                                                    {
                                                        m.raw_thinking_level_map = Some(tm);
                                                    }
                                                }
                                            }
                                        });
                                    },
                                ))
                        },
                    ));
                }

                if matches!(tool, ToolId::Pi | ToolId::OpenCode) {
                    let is_opencode = tool == ToolId::OpenCode;
                    detail = detail.child(when(
                        move || reasoning_sig.get(),
                        move || {
                            let has_xhigh_max = move || {
                                read_draft(app, false, |x| {
                                    find_idx(x)
                                        .and_then(|i| x.pi_models.get(i))
                                        .and_then(|m| m.raw_thinking_level_map.as_ref())
                                        .is_some_and(|mp| {
                                            mp.get("xhigh").and_then(Value::as_str).is_some()
                                                && mp.get("max").and_then(Value::as_str).is_some()
                                        })
                                })
                            };
                            let tmap_summary = move || {
                                read_draft(app, app.raw("默认未覆盖", "Default"), |x| {
                                    let Some(map) = find_idx(x)
                                        .and_then(|i| x.pi_models.get(i))
                                        .and_then(|m| m.raw_thinking_level_map.as_ref())
                                    else {
                                        return app.raw("默认未覆盖", "Default");
                                    };
                                    if map.is_empty() {
                                        return app.raw("默认未覆盖", "Default");
                                    }
                                    let mut parts = Vec::new();
                                    for k in ["off", "minimal", "low", "medium", "high", "xhigh", "max"] {
                                        if let Some(v) = map.get(k) {
                                            if let Some(s) = v.as_str() {
                                                parts.push(format!("{k}→{s}"));
                                            } else if v.is_null() {
                                                parts.push(format!("{k}: {}", app.raw("禁用", "off")));
                                            }
                                        }
                                    }
                                    if parts.is_empty() {
                                        app.raw("默认未覆盖", "Default")
                                    } else {
                                        SharedString::from(parts.join(" · "))
                                    }
                                })
                            };
                            view()
                                .w_full()
                                .p(px(8.0))
                                .gap(px(6.0))
                                .rounded(px(7.0))
                                .bg(ut::table_header)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .child(
                                            view()
                                                .flex_1()
                                                .min_w(px(140.0))
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    text(move || app.raw("思考档位:", "Levels:"))
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::NORMAL)
                                                        .text_color(move || theme().foreground),
                                                )
                                                .child(
                                                    text(tmap_summary)
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .text_size(px(10.5))
                                                        .text_color(move || theme().muted_foreground)
                                                        .number_of_lines(1),
                                                ),
                                        )
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(4.0))
                                                .child(ui::app_pill_button(
                                                    move || app.raw("开启 XHigh & Max", "XHigh & Max"),
                                                    has_xhigh_max,
                                                    move || {
                                                        update_draft(app, |x| {
                                                            if let Some(i) = find_idx(x)
                                                                && let Some(m) = x.pi_models.get_mut(i)
                                                            {
                                                                let mp = m
                                                                    .raw_thinking_level_map
                                                                    .get_or_insert_with(serde_json::Map::new);
                                                                let active = mp.get("xhigh").and_then(Value::as_str).is_some()
                                                                    && mp.get("max").and_then(Value::as_str).is_some();
                                                                if active {
                                                                    mp.remove("xhigh");
                                                                    mp.remove("max");
                                                                    if mp.is_empty() {
                                                                        m.raw_thinking_level_map = None;
                                                                    }
                                                                } else {
                                                                    mp.insert("xhigh".into(), Value::String("xhigh".into()));
                                                                    mp.insert("max".into(), Value::String("max".into()));
                                                                    m.is_thinking_map_expanded = true;
                                                                }
                                                            }
                                                        });
                                                    },
                                                ))
                                                .child(ui::app_chip_button(
                                                    move || app.raw("重置默认", "Reset"),
                                                    move || {
                                                        update_draft(app, |x| {
                                                            if let Some(i) = find_idx(x)
                                                                && let Some(m) = x.pi_models.get_mut(i)
                                                            {
                                                                m.raw_thinking_level_map = None;
                                                            }
                                                        });
                                                    },
                                                ))
                                                .child(ui::app_chip_button(
                                                    move || {
                                                        if thinking_exp_sig.get() {
                                                            app.raw("收起", "Hide")
                                                        } else {
                                                            app.raw("展开档位", "Edit Levels")
                                                        }
                                                    },
                                                    move || {
                                                        update_draft(app, |x| {
                                                            if let Some(i) = find_idx(x)
                                                                && let Some(m) = x.pi_models.get_mut(i)
                                                            {
                                                                m.is_thinking_map_expanded = !m.is_thinking_map_expanded;
                                                            }
                                                        });
                                                    },
                                                )),
                                        ),
                                )
                                .child(when(
                                    move || thinking_exp_sig.get(),
                                    move || {
                                        let mut table = view()
                                            .w_full()
                                            .pt(px(4.0))
                                            .gap(px(4.0))
                                            .border_t_1()
                                            .border_color(move || theme().border);
                                        for lvl in ["off", "minimal", "low", "medium", "high", "xhigh", "max"] {
                                            let is_default = move || {
                                                read_draft(app, true, |x| {
                                                    find_idx(x)
                                                        .and_then(|i| x.pi_models.get(i))
                                                        .and_then(|m| m.raw_thinking_level_map.as_ref())
                                                        .and_then(|mp| mp.get(lvl))
                                                        .is_none()
                                                })
                                            };
                                            let is_mapped = move || {
                                                read_draft(app, false, |x| {
                                                    find_idx(x)
                                                        .and_then(|i| x.pi_models.get(i))
                                                        .and_then(|m| m.raw_thinking_level_map.as_ref())
                                                        .and_then(|mp| mp.get(lvl))
                                                        .is_some_and(Value::is_string)
                                                })
                                            };
                                            let is_null = move || {
                                                read_draft(app, false, |x| {
                                                    find_idx(x)
                                                        .and_then(|i| x.pi_models.get(i))
                                                        .and_then(|m| m.raw_thinking_level_map.as_ref())
                                                        .and_then(|mp| mp.get(lvl))
                                                        .is_some_and(Value::is_null)
                                                })
                                            };
                                            table = table.child(
                                                view()
                                                    .w_full()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        text(lvl)
                                                            .w(px(62.0))
                                                            .flex_shrink_0()
                                                            .text_size(px(11.0))
                                                            .font_weight(FontWeight::NORMAL)
                                                            .text_color(move || theme().foreground),
                                                    )
                                                    .child(ui::app_pill_button(
                                                        move || app.raw("默认", "Default"),
                                                        is_default,
                                                        move || {
                                                            update_draft(app, |x| {
                                                                if let Some(i) = find_idx(x)
                                                                    && let Some(m) = x.pi_models.get_mut(i)
                                                                    && let Some(mp) = m.raw_thinking_level_map.as_mut()
                                                                {
                                                                    mp.remove(lvl);
                                                                    if mp.is_empty() {
                                                                        m.raw_thinking_level_map = None;
                                                                    }
                                                                }
                                                            });
                                                        },
                                                    ))
                                                    .child(ui::app_pill_button(
                                                        move || app.raw("映射为", "Map"),
                                                        is_mapped,
                                                        move || {
                                                            update_draft(app, |x| {
                                                                if let Some(i) = find_idx(x)
                                                                    && let Some(m) = x.pi_models.get_mut(i)
                                                                {
                                                                    let mp = m
                                                                        .raw_thinking_level_map
                                                                        .get_or_insert_with(serde_json::Map::new);
                                                                    if !mp.get(lvl).is_some_and(Value::is_string) {
                                                                        let dv = if lvl == "off" { "none" } else { lvl };
                                                                        mp.insert(lvl.into(), Value::String(dv.into()));
                                                                    }
                                                                }
                                                            });
                                                        },
                                                    ))
                                                    .child(when(is_mapped, move || {
                                                        ui::app_input(
                                                            move || {
                                                                read_draft(app, String::new(), |x| {
                                                                    find_idx(x)
                                                                        .and_then(|i| x.pi_models.get(i))
                                                                        .and_then(|m| m.raw_thinking_level_map.as_ref())
                                                                        .and_then(|mp| mp.get(lvl))
                                                                        .and_then(Value::as_str)
                                                                        .unwrap_or("")
                                                                        .to_owned()
                                                                })
                                                            },
                                                            lvl,
                                                            move |v| {
                                                                update_draft(app, |x| {
                                                                    if let Some(i) = find_idx(x)
                                                                        && let Some(m) = x.pi_models.get_mut(i)
                                                                    {
                                                                        let mp = m
                                                                            .raw_thinking_level_map
                                                                            .get_or_insert_with(serde_json::Map::new);
                                                                        mp.insert(lvl.into(), Value::String(v.trim().into()));
                                                                    }
                                                                });
                                                            },
                                                        )
                                                        .w(px(108.0))
                                                    }))
                                                    .child((!is_opencode).then(|| {
                                                        ui::app_pill_button(
                                                            move || app.raw("不可用", "Disabled"),
                                                            is_null,
                                                            move || {
                                                                update_draft(app, |x| {
                                                                    if let Some(i) = find_idx(x)
                                                                        && let Some(m) = x.pi_models.get_mut(i)
                                                                    {
                                                                        let mp = m
                                                                            .raw_thinking_level_map
                                                                            .get_or_insert_with(serde_json::Map::new);
                                                                        mp.insert(lvl.into(), Value::Null);
                                                                    }
                                                                });
                                                            },
                                                        )
                                                    })),
                                            );
                                        }
                                        table
                                    },
                                ))
                        },
                    ));
                }

                if tool == ToolId::Pi {
                    detail = detail.child(dynamic(move || {
                        let fmt = fmt_sig.get();
                        let is_resp = fmt == "openai-responses"
                            || fmt == "openai-codex-responses"
                            || fmt == "anyrouter-codex";
                        let is_anth = fmt == "anthropic-messages"
                            || fmt == "anyrouter-claude";
                        let is_comp = fmt == "openai-completions";
                        if !is_resp && !is_anth && !is_comp {
                            return view();
                        }
                        untracked(|| {
                            let mut box_v = view()
                                .w_full()
                                .p(px(9.0))
                                .gap(px(7.0))
                                .rounded(px(7.0))
                                .bg(ut::table_header)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.0))
                                        .child(icons::icon(icons::SLIDERS_SVG, 12.0, || theme().muted_foreground))
                                        .child(
                                            text(move || {
                                                app.raw("协议兼容选项 (compat)", "Protocol Compatibility (compat)")
                                            })
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(move || theme().foreground),
                                        ),
                                );
                            if is_resp {
                                let mut mo_row = view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        text(move || {
                                            app.raw(
                                                "最大输出上限字段 (max_output_tokens):",
                                                "Max Output Tokens (max_output_tokens):",
                                            )
                                        })
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                    );
                                for (send, zh, en) in [
                                    (true, "默认 (发送)", "Default (Send)"),
                                    (false, "禁用 (false)", "Disable (false)"),
                                ] {
                                    mo_row = mo_row.child(ui::app_pill_button(
                                        move || app.raw(zh, en),
                                        move || {
                                            read_draft(app, true, |x| {
                                                find_idx(x)
                                                    .and_then(|i| x.pi_models.get(i))
                                                    .and_then(|m| m.raw_compat.as_ref())
                                                    .and_then(|c| c.get("supportsMaxOutputTokens"))
                                                    .and_then(Value::as_bool)
                                                    .unwrap_or(true)
                                                    == send
                                            })
                                        },
                                        move || {
                                            update_draft(app, |x| {
                                                if let Some(i) = find_idx(x)
                                                    && let Some(m) = x.pi_models.get_mut(i)
                                                {
                                                    let map = m.raw_compat.get_or_insert_with(serde_json::Map::new);
                                                    if send {
                                                        map.remove("supportsMaxOutputTokens");
                                                    } else {
                                                        map.insert("supportsMaxOutputTokens".into(), Value::Bool(false));
                                                    }
                                                }
                                            });
                                        },
                                    ));
                                }
                                box_v = box_v.child(mo_row);
                            }
                            if is_anth {
                                let mut t_row = view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        text(move || {
                                            app.raw("温度参数支持 (temperature):", "Temperature Support:")
                                        })
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                    );
                                for (opt, zh, en) in [
                                    (None, "默认", "Default"),
                                    (Some(true), "支持 (true)", "Supported (true)"),
                                    (Some(false), "禁用 (false)", "Disabled (false)"),
                                ] {
                                    t_row = t_row.child(ui::app_pill_button(
                                        move || app.raw(zh, en),
                                        move || {
                                            read_draft(app, false, |x| {
                                                find_idx(x)
                                                    .and_then(|i| x.pi_models.get(i))
                                                    .and_then(|m| m.raw_compat.as_ref())
                                                    .and_then(|c| c.get("supportsTemperature"))
                                                    .and_then(Value::as_bool)
                                                    == opt
                                            })
                                        },
                                        move || {
                                            update_draft(app, |x| {
                                                if let Some(i) = find_idx(x)
                                                    && let Some(m) = x.pi_models.get_mut(i)
                                                {
                                                    let map = m.raw_compat.get_or_insert_with(serde_json::Map::new);
                                                    match opt {
                                                        None => { map.remove("supportsTemperature"); }
                                                        Some(b) => { map.insert("supportsTemperature".into(), Value::Bool(b)); }
                                                    }
                                                }
                                            });
                                        },
                                    ));
                                }
                                box_v = box_v.child(t_row);
                            }
                            if is_comp {
                                let mut tf_row = view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        text(move || {
                                            app.raw("思考参数格式 (thinkingFormat):", "Thinking Format:")
                                        })
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                    );
                                for tf in ["auto", "openai", "openrouter", "deepseek", "qwen", "zai", "together"] {
                                    tf_row = tf_row.child(ui::app_pill_button(
                                        move || {
                                            if tf == "auto" {
                                                app.raw("默认 (自动)", "Auto")
                                            } else {
                                                SharedString::from(tf)
                                            }
                                        },
                                        move || {
                                            read_draft(app, false, |x| {
                                                let cur = find_idx(x)
                                                    .and_then(|i| x.pi_models.get(i))
                                                    .and_then(|m| m.raw_compat.as_ref())
                                                    .and_then(|c| c.get("thinkingFormat"))
                                                    .and_then(Value::as_str)
                                                    .unwrap_or("auto");
                                                cur == tf
                                            })
                                        },
                                        move || {
                                            update_draft(app, |x| {
                                                if let Some(i) = find_idx(x)
                                                    && let Some(m) = x.pi_models.get_mut(i)
                                                {
                                                    let map = m.raw_compat.get_or_insert_with(serde_json::Map::new);
                                                    if tf == "auto" {
                                                        map.remove("thinkingFormat");
                                                    } else {
                                                        map.insert("thinkingFormat".into(), Value::String(tf.into()));
                                                    }
                                                }
                                            });
                                        },
                                    ));
                                }
                                box_v = box_v.child(tf_row);
                            }
                            if is_resp || is_comp {
                                let mut pc_row = view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        text(move || {
                                            app.raw(
                                                "提示词缓存键模式 (promptCacheKeyMode):",
                                                "Prompt Cache Key Mode:",
                                            )
                                        })
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                    );
                                for (pm, zh, en) in [
                                    ("default", "默认", "Default"),
                                    ("auto", "自动 (auto)", "Auto"),
                                    ("enabled", "启用 (enabled)", "Enabled"),
                                    ("disabled", "禁用 (disabled)", "Disabled"),
                                ] {
                                    pc_row = pc_row.child(ui::app_pill_button(
                                        move || app.raw(zh, en),
                                        move || {
                                            read_draft(app, false, |x| {
                                                let cur = find_idx(x)
                                                    .and_then(|i| x.pi_models.get(i))
                                                    .and_then(|m| m.raw_compat.as_ref())
                                                    .and_then(|c| c.get("promptCacheKeyMode"))
                                                    .and_then(Value::as_str)
                                                    .unwrap_or("default");
                                                cur == pm
                                            })
                                        },
                                        move || {
                                            update_draft(app, |x| {
                                                if let Some(i) = find_idx(x)
                                                    && let Some(m) = x.pi_models.get_mut(i)
                                                {
                                                    let map = m.raw_compat.get_or_insert_with(serde_json::Map::new);
                                                    if pm == "default" {
                                                        map.remove("promptCacheKeyMode");
                                                    } else {
                                                        map.insert("promptCacheKeyMode".into(), Value::String(pm.into()));
                                                    }
                                                }
                                            });
                                        },
                                    ));
                                }
                                box_v = box_v.child(pc_row);
                            }
                            box_v
                        })
                    }));
                }

                detail = detail.child(
                    view()
                        .w_full()
                        .gap(px(4.0))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(160.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            text(move || {
                                                if opt_limits {
                                                    app.raw("上下文 (可选)", "Context (opt)")
                                                } else {
                                                    app.raw("上下文窗口", "Context")
                                                }
                                            })
                                            .flex_shrink_0()
                                            .text_size(px(11.0))
                                            .text_color(move || theme().muted_foreground),
                                        )
                                        .child(
                                            view().flex_1().min_w(px(72.0)).child(ui::app_input(
                                                move || {
                                                    read_draft(app, String::new(), |x| {
                                                        find_idx(x)
                                                            .and_then(|i| x.pi_models.get(i))
                                                            .map(|m| m.context_window.clone())
                                                            .unwrap_or_default()
                                                    })
                                                },
                                                if opt_limits { "可选，留空自动" } else { "1000000" },
                                                move |v| {
                                                    update_draft(app, |x| {
                                                        if let Some(i) = find_idx(x)
                                                            && let Some(m) = x.pi_models.get_mut(i)
                                                        {
                                                            m.context_window = v.to_owned();
                                                        }
                                                    });
                                                },
                                            )),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(160.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            text(move || {
                                                if opt_limits {
                                                    app.raw("最大输出 (可选)", "Max Out (opt)")
                                                } else {
                                                    app.raw("最大输出", "Max Out")
                                                }
                                            })
                                            .flex_shrink_0()
                                            .text_size(px(11.0))
                                            .text_color(move || theme().muted_foreground),
                                        )
                                        .child(
                                            view().flex_1().min_w(px(72.0)).child(ui::app_input(
                                                move || {
                                                    read_draft(app, String::new(), |x| {
                                                        find_idx(x)
                                                            .and_then(|i| x.pi_models.get(i))
                                                            .map(|m| m.max_tokens.clone())
                                                            .unwrap_or_default()
                                                    })
                                                },
                                                if opt_limits { "可选，留空自动" } else { "128000" },
                                                move |v| {
                                                    update_draft(app, |x| {
                                                        if let Some(i) = find_idx(x)
                                                            && let Some(m) = x.pi_models.get_mut(i)
                                                        {
                                                            m.max_tokens = v.to_owned();
                                                        }
                                                    });
                                                },
                                            )),
                                        ),
                                ),
                        )
                        .child(opt_limits.then(|| {
                            text(move || {
                                app.raw(
                                    "提示：上下文与输出上限可留空，由客户端按模型 ID 自动匹配。",
                                    "Tip: Leave limits blank for automatic detection by model ID.",
                                )
                            })
                            .text_size(px(10.5))
                            .text_color(move || theme().muted_foreground)
                        })),
                );

                detail
            })
        }))
}

// ---------------------------------------------------------------------------
// Tab 2: Network, Headers & Billing (5 cards)
// ---------------------------------------------------------------------------

fn advanced_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(12.0))
        .child(user_agent_card(app))
        .child(custom_headers_card(app))
        .child(billing_card(app))
        .child(model_rewrites_card(app))
        .child(raw_json_card(app))
}

fn ensure_header(d: &mut ProviderDialogDraft, key: &str, value: &str) {
    if !d.custom_headers_list.iter().any(|h| h.key.trim().eq_ignore_ascii_case(key)) {
        d.custom_headers_list.push(CustomHeaderDraft {
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
}

fn user_agent_card(app: AppStore) -> View {
    ui::section_card(
        move || app.raw("客户端 User-Agent", "Client User-Agent"),
        view()
            .w_full()
            .gap(px(8.0))
            .child(ui::app_input(
                move || read_draft(app, String::new(), |x| x.custom_user_agent.clone()),
                "e.g. claude-cli/2.1.322 (external, cli)",
                move |v| update_draft(app, |x| x.custom_user_agent = v.to_owned()),
            ))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        text(move || app.raw("快捷预设:", "Quick Presets:"))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(ui::app_chip_button(
                        move || app.raw("Claude Code 官方指纹", "Claude Code Official"),
                        move || {
                            update_draft(app, |x| {
                                x.custom_user_agent = "claude-cli/2.1.322 (external, cli)".into();
                                ensure_header(x, "anthropic-version", "2023-06-01");
                            });
                        },
                    ))
                    .child(ui::app_chip_button(
                        move || app.raw("Codex 官方指纹", "Codex Official"),
                        move || {
                            update_draft(app, |x| {
                                x.custom_user_agent = "codex_exec/0.167.0 (Linux; x86_64) (codex_exec; 0.167.0)".into();
                                ensure_header(x, "originator", "codex_exec");
                            });
                        },
                    ))
                    .child(ui::app_chip_button("Kilo-Code", move || {
                        update_draft(app, |x| x.custom_user_agent = "Kilo-Code/1.0".into());
                    }))
                    .child(ui::app_chip_button(
                        move || app.raw("清空", "Clear"),
                        move || update_draft(app, |x| x.custom_user_agent.clear()),
                    )),
            ),
    )
}

fn custom_headers_card(app: AppStore) -> View {
    let count_sig = computed(move || read_draft(app, 0usize, |x| x.custom_headers_list.len()));

    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || app.raw("自定义 HTTP 请求头", "Custom HTTP Headers"))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(ui::badge(move || format!("{}", count_sig.get()), BadgeTone::Neutral)),
        )
        .child(ui::app_button_icon(
            icons::PLUS_SVG,
            move || app.raw("添加请求头", "Add Header"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            move || {
                update_draft(app, |x| x.custom_headers_list.push(CustomHeaderDraft::default()));
            },
        ));

    ui::section_card_header(
        header,
        view()
            .w_full()
            .gap(px(8.0))
            .child(dynamic(move || {
                let count = count_sig.get();
                untracked(|| {
                    if count == 0 {
                        return view().child(
                            text(move || {
                                app.raw(
                                    "暂无自定义请求头，可点击「+ 添加请求头」或下方快捷模板。",
                                    "No custom headers yet. Click Add Header or a preset chip below.",
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                        );
                    }
                    let mut col = view().w_full().gap(px(6.0));
                    for idx in 0..count {
                        col = col.child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    ui::app_input(
                                        move || {
                                            read_draft(app, String::new(), |x| {
                                                x.custom_headers_list
                                                    .get(idx)
                                                    .map(|h| h.key.clone())
                                                    .unwrap_or_default()
                                            })
                                        },
                                        move || app.raw("请求头名称", "Header Name").to_string(),
                                        move |v| {
                                            update_draft(app, |x| {
                                                if let Some(h) = x.custom_headers_list.get_mut(idx) {
                                                    h.key = v.to_owned();
                                                }
                                            });
                                        },
                                    )
                                    .w(px(200.0)),
                                )
                                .child(
                                    ui::app_input(
                                        move || {
                                            read_draft(app, String::new(), |x| {
                                                x.custom_headers_list
                                                    .get(idx)
                                                    .map(|h| h.value.clone())
                                                    .unwrap_or_default()
                                            })
                                        },
                                        move || app.raw("请求头值", "Header Value").to_string(),
                                        move |v| {
                                            update_draft(app, |x| {
                                                if let Some(h) = x.custom_headers_list.get_mut(idx) {
                                                    h.value = v.to_owned();
                                                }
                                            });
                                        },
                                    )
                                    .flex_1()
                                    .min_w(px(120.0)),
                                )
                                .child(ui::app_icon_button(
                                    icons::TRASH_SVG,
                                    "Remove header",
                                    true,
                                    move || {
                                        update_draft(app, |x| {
                                            if idx < x.custom_headers_list.len() {
                                                x.custom_headers_list.remove(idx);
                                            }
                                        });
                                    },
                                )),
                        );
                    }
                    col
                })
            }))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(ui::app_chip_button("+ HTTP-Referer", move || {
                        update_draft(app, |x| ensure_header(x, "HTTP-Referer", "https://github.com/aitoolplus"));
                    }))
                    .child(ui::app_chip_button("+ X-Title", move || {
                        update_draft(app, |x| ensure_header(x, "X-Title", "AIToolPlus"));
                    }))
                    .child(ui::app_chip_button("+ originator: codex_exec", move || {
                        update_draft(app, |x| ensure_header(x, "originator", "codex_exec"));
                    }))
                    .child(ui::app_chip_button("+ anthropic-version", move || {
                        update_draft(app, |x| ensure_header(x, "anthropic-version", "2023-06-01"));
                    })),
            )
            .child(
                text(move || {
                    app.raw(
                        "注：保存时会自动同步写入供应商配置及本地网关转发请求头。",
                        "Note: Saved headers are automatically applied to provider configs and gateway requests.",
                    )
                })
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground),
            ),
    )
}

fn billing_card(app: AppStore) -> View {
    let billing_on = computed(move || read_draft(app, false, |x| x.billing_enabled));

    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(move || app.raw("计费与倍率", "Billing & Cost Multiplier"))
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(move || app.raw("启用独立计费", "Custom Billing"))
                        .text_size(px(11.5))
                        .text_color(move || theme().secondary),
                )
                .child(ui::app_switch_sm(
                    move || billing_on.get(),
                    "Enable billing",
                    move |v| update_draft(app, |x| x.billing_enabled = v),
                )),
        );

    ui::section_card_header(
        header,
        dynamic(move || {
            if !billing_on.get() {
                return view().child(
                    text(move || {
                        app.raw(
                            "已关闭独立计费：用量统计将使用全局计费默认配置。",
                            "Custom billing disabled: usage analytics uses global app defaults.",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                );
            }
            untracked(|| {
                let mut mult_pills = view().flex_row().flex_wrap().items_center().gap(px(5.0));
                for m in ["1.0", "0.7", "1.5", "2.0"] {
                    mult_pills = mult_pills.child(ui::app_pill_button(
                        format!("{m}x"),
                        move || read_draft(app, false, |x| x.cost_multiplier.trim() == m),
                        move || update_draft(app, |x| x.cost_multiplier = m.to_owned()),
                    ));
                }

                let mut src_pills = view().flex_row().flex_wrap().items_center().gap(px(5.0));
                for (val, zh, en) in [
                    ("inherit", "继承默认 (inherit)", "Inherit Default"),
                    ("request", "请求模型 (request)", "Request Model"),
                    ("response", "响应模型 (response)", "Response Model"),
                ] {
                    src_pills = src_pills.child(ui::app_pill_button(
                        move || app.raw(zh, en),
                        move || read_draft(app, false, |x| x.pricing_model_source == val),
                        move || update_draft(app, |x| x.pricing_model_source = val.to_owned()),
                    ));
                }

                view()
                    .w_full()
                    .gap(px(10.0))
                    .child(ui::field_group(
                        move || app.raw("费用倍率", "Cost Multiplier"),
                        view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                ui::app_input(
                                    move || read_draft(app, "1.0".into(), |x| x.cost_multiplier.clone()),
                                    "1.0",
                                    move |v| update_draft(app, |x| x.cost_multiplier = v.to_owned()),
                                )
                                .w(px(120.0)),
                            )
                            .child(mult_pills),
                    ))
                    .child(ui::field_group(
                        move || app.raw("计价模型来源", "Pricing Model Source"),
                        src_pills,
                    ))
            })
        }),
    )
}

fn model_rewrites_card(app: AppStore) -> View {
    let count_sig = computed(move || read_draft(app, 0usize, |x| x.model_rewrites.len()));

    let header = view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || {
                        app.raw(
                            "模型名重写规则 (原模型 → 目标模型)",
                            "Model Rewrites (From → To)",
                        )
                    })
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(ui::badge(move || format!("{}", count_sig.get()), BadgeTone::Neutral)),
        )
        .child(ui::app_button_icon(
            icons::PLUS_SVG,
            move || app.raw("添加规则", "Add Rule"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            move || update_draft(app, |x| x.model_rewrites.push(ModelRewriteDraft::default())),
        ));

    ui::section_card_header(
        header,
        dynamic(move || {
            let count = count_sig.get();
            untracked(|| {
                if count == 0 {
                    return view().child(
                        text(move || {
                            app.raw(
                                "暂无重写规则，本地网关将透传原始模型名。",
                                "No rewrite rules; gateway forwards model names unchanged.",
                            )
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    );
                }
                let mut col = view().w_full().gap(px(6.0));
                for idx in 0..count {
                    col = col.child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                ui::app_input(
                                    move || {
                                        read_draft(app, String::new(), |x| {
                                            x.model_rewrites
                                                .get(idx)
                                                .map(|r| r.from.clone())
                                                .unwrap_or_default()
                                        })
                                    },
                                    "claude-sonnet-4-5",
                                    move |v| {
                                        update_draft(app, |x| {
                                            if let Some(r) = x.model_rewrites.get_mut(idx) {
                                                r.from = v.to_owned();
                                            }
                                        });
                                    },
                                )
                                .flex_1()
                                .min_w(px(120.0)),
                            )
                            .child(icons::icon(icons::ARROW_RIGHT_SVG, 13.0, || theme().muted_foreground))
                            .child(
                                ui::app_input(
                                    move || {
                                        read_draft(app, String::new(), |x| {
                                            x.model_rewrites
                                                .get(idx)
                                                .map(|r| r.to.clone())
                                                .unwrap_or_default()
                                        })
                                    },
                                    "upstream-model-id",
                                    move |v| {
                                        update_draft(app, |x| {
                                            if let Some(r) = x.model_rewrites.get_mut(idx) {
                                                r.to = v.to_owned();
                                            }
                                        });
                                    },
                                )
                                .flex_1()
                                .min_w(px(120.0)),
                            )
                            .child(ui::app_icon_button(
                                icons::TRASH_SVG,
                                "Remove rule",
                                true,
                                move || {
                                    update_draft(app, |x| {
                                        if idx < x.model_rewrites.len() {
                                            x.model_rewrites.remove(idx);
                                        }
                                    });
                                },
                            )),
                    );
                }
                col
            })
        }),
    )
}

fn raw_json_card(app: AppStore) -> View {
    ui::section_card(
        move || app.raw("原始 JSON 配置", "Raw JSON Settings"),
        ui::app_textarea(
            move || app.provider_raw_json.get(),
            "{}",
            200.0,
            move |val| app.provider_raw_json.set(val.to_owned()),
        )
        .font_family("Consolas"),
    )
}

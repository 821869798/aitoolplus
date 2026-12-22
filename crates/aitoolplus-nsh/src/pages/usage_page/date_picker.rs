//! Date range picker popover matching cc-switch v4:
//! - Left preset column (Today, 24h, 7d, 14d, 30d, All)
//! - Right custom month calendar grid + start/end YYYY-MM-DD inputs + Apply button

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use nsh_base::{PopoverEvent, button, popover, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, UsageRangeSelection};
use crate::ui::{self, ButtonSize, ButtonVariant, icons, theme as ut};

use super::range_label;

fn day_boundary_ts(day: NaiveDate, end: bool) -> i64 {
    let hms = if end { (23, 59, 59) } else { (0, 0, 0) };
    day.and_hms_opt(hms.0, hms.1, hms.2)
        .and_then(|n| {
            if end {
                Local.from_local_datetime(&n).latest()
            } else {
                Local.from_local_datetime(&n).earliest()
            }
        })
        .map(|dt| dt.timestamp())
        .unwrap_or(0)
}

fn month_first(year: i32, month: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_else(|| Local::now().date_naive())
}

fn shift_month(base: NaiveDate, delta: i32) -> NaiveDate {
    let total = base.year() * 12 + (base.month() as i32 - 1) + delta;
    let y = total.div_euclid(12);
    let m = (total.rem_euclid(12) + 1) as u32;
    month_first(y, m)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next = shift_month(month_first(year, month), 1);
    next.pred_opt().map(|d| d.day()).unwrap_or(30)
}

fn parse_ymd(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    if trimmed.len() != 10 {
        return None;
    }
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").ok()?;
    if date.year() < 1000 {
        return None;
    }
    Some(date)
}

pub fn usage_date_range_picker(app: AppStore) -> View {
    let open = signal(false);
    let today = Local::now().date_naive();
    let view_month = signal(month_first(today.year(), today.month()));
    let draft_start = signal(Some(today));
    let draft_end = signal(Some(today));
    let draft_start_str = signal(today.format("%Y-%m-%d").to_string());
    let draft_end_str = signal(today.format("%Y-%m-%d").to_string());

    let sync_draft_from_selection = move || {
        let now = Local::now().date_naive();
        let (s, e) = match app.usage_range.get_untracked() {
            UsageRangeSelection::Today => (now, now),
            UsageRangeSelection::Hours24 => (now - chrono::Duration::days(1), now),
            UsageRangeSelection::Days7 => (now - chrono::Duration::days(6), now),
            UsageRangeSelection::Days14 => (now - chrono::Duration::days(13), now),
            UsageRangeSelection::Days30 => (now - chrono::Duration::days(29), now),
            UsageRangeSelection::All => (now, now),
            UsageRangeSelection::Custom { start_ts, end_ts } => {
                let s = Local
                    .timestamp_opt(start_ts, 0)
                    .earliest()
                    .map(|d| d.date_naive())
                    .unwrap_or(now);
                let e = Local
                    .timestamp_opt(end_ts, 0)
                    .earliest()
                    .map(|d| d.date_naive())
                    .unwrap_or(s);
                (s, e)
            }
        };
        draft_start.set(Some(s));
        draft_end.set(Some(e));
        draft_start_str.set(s.format("%Y-%m-%d").to_string());
        draft_end_str.set(e.format("%Y-%m-%d").to_string());
        view_month.set(month_first(e.year(), e.month()));
    };

    let apply_range = move |sel: UsageRangeSelection| {
        app.usage_range.set(sel);
        app.usage_page_num.set(0);
        app.usage_hovered_idx.set(None);
        app.usage_heatmap_selection.set(None);
        open.set(false);
        app.refresh_usage();
    };

    let presets: &[(UsageRangeSelection, &str, &str)] = &[
        (UsageRangeSelection::Today, "今天", "Today"),
        (UsageRangeSelection::Hours24, "近 24 小时", "Last 24 Hours"),
        (UsageRangeSelection::Days7, "近 7 天", "Last 7 Days"),
        (UsageRangeSelection::Days14, "近 14 天", "Last 14 Days"),
        (UsageRangeSelection::Days30, "近 30 天", "Last 30 Days"),
        (UsageRangeSelection::All, "全部", "All Time"),
    ];

    let trigger = button()
        .test_id("usage-range-select")
        .accessibility_label("Date range")
        .h(px(30.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(7.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || {
            if open.get() {
                theme().primary
            } else {
                theme().border
            }
        })
        .hover(|s| s.bg(ut::card_hover))
        .child(icons::icon(icons::CALENDAR_SVG, 13.0, || {
            theme().muted_foreground
        }))
        .child(
            text(move || range_label(app, app.usage_range.get()))
                .text_size(px(12.0))
                .line_height(ui::safe_line_height(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().foreground)
                .number_of_lines(1),
        )
        .child(icons::icon(icons::CHEVRON_DOWN_SVG, 12.0, || {
            theme().muted_foreground
        }));

    let build_popover_body = move || {
        let mut presets_col = view()
            .w(px(136.0))
            .flex_shrink_0()
            .p(px(8.0))
            .gap(px(2.0))
            .border_r_1()
            .border_color(move || theme().border);
    for &(sel, zh, en) in presets {
        let is_on = move || app.usage_range.get() == sel;
        presets_col = presets_col.child(
            button()
                .selected(is_on)
                .on_press(move || apply_range(sel))
                .w_full()
                .h(px(30.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .justify_between()
                .rounded(px(6.0))
                .bg(move || {
                    if is_on() {
                        ut::accent_subtle()
                    } else {
                        nsh_core::element::AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(move |s| {
                    s.bg(move || {
                        if is_on() {
                            ut::accent_subtle()
                        } else {
                            ut::row_hover()
                        }
                    })
                })
                .child(
                    text(move || app.raw(zh, en))
                        .text_size(px(12.0))
                        .line_height(ui::safe_line_height(12.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || {
                            if is_on() {
                                ut::accent_text()
                            } else {
                                theme().foreground
                            }
                        })
                        .number_of_lines(1),
                )
                .child(when(is_on, move || {
                    icons::icon(icons::CHECK_SVG, 12.0, ut::accent_text)
                })),
        );
    }

    let calendar_col = view()
        .flex_1()
        .min_w(px(0.0))
        .p(px(12.0))
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(ui::app_icon_button(
                    icons::CHEVRON_LEFT_SVG,
                    "Previous month",
                    false,
                    move || view_month.update(|m| *m = shift_month(*m, -1)),
                ))
                .child(
                    text(move || {
                        let m = view_month.get();
                        if crate::i18n::is_zh(app.language()) {
                            format!("{} 年 {} 月", m.year(), m.month())
                        } else {
                            m.format("%B %Y").to_string()
                        }
                    })
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(
                    ui::app_icon_button(
                        icons::CHEVRON_RIGHT_SVG,
                        "Next month",
                        false,
                        move || {
                            let next = shift_month(view_month.get_untracked(), 1);
                            let now = Local::now().date_naive();
                            if next <= month_first(now.year(), now.month()) {
                                view_month.set(next);
                            }
                        },
                    )
                    .disabled(move || {
                        let next = shift_month(view_month.get(), 1);
                        let now = Local::now().date_naive();
                        next > month_first(now.year(), now.month())
                    }),
                ),
        )
        .child({
            let zh = crate::i18n::is_zh(app.language());
            let labels: &[&str] = if zh {
                &["一", "二", "三", "四", "五", "六", "日"]
            } else {
                &["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            };
            let mut row = view().w_full().flex_row().gap(px(2.0));
            for lbl in labels {
                row = row.child(
                    view().flex_1().h(px(20.0)).items_center().justify_center().child(
                        text(*lbl)
                            .text_size(px(10.5))
                            .text_color(move || theme().muted_foreground),
                    ),
                );
            }
            row
        })
        .child(dynamic(move || {
            let ym = view_month.get();
            let now = Local::now().date_naive();
            let first = month_first(ym.year(), ym.month());
            let leading = first.weekday().num_days_from_monday() as usize;
            let total_days = days_in_month(ym.year(), ym.month()) as usize;
            let cells = (leading + total_days).div_ceil(7) * 7;

            untracked(|| {
                let mut grid = view().w_full().gap(px(2.0));
                for week in 0..(cells / 7) {
                    let mut row = view().w_full().flex_row().gap(px(2.0));
                    for dow in 0..7 {
                        let idx = week * 7 + dow;
                        if idx < leading || idx >= leading + total_days {
                            row = row.child(view().flex_1().h(px(28.0)));
                            continue;
                        }
                        let day_num = (idx - leading + 1) as u32;
                        let Some(day) = NaiveDate::from_ymd_opt(ym.year(), ym.month(), day_num)
                        else {
                            row = row.child(view().flex_1().h(px(28.0)));
                            continue;
                        };
                        let is_future = day > now;
                        let is_today = day == now;
                        let is_edge = move || {
                            let s = draft_start.get();
                            let e = draft_end.get();
                            s == Some(day) || e == Some(day)
                        };
                        let is_in_range = move || {
                            let (Some(s), Some(e)) = (draft_start.get(), draft_end.get()) else {
                                return false;
                            };
                            let (lo, hi) = if s <= e { (s, e) } else { (e, s) };
                            day > lo && day < hi
                        };

                        let btn = button()
                            .disabled(is_future)
                            .on_press(move || {
                                let (cur_s, cur_e) =
                                    (draft_start.get_untracked(), draft_end.get_untracked());
                                match (cur_s, cur_e) {
                                    (Some(s), None) => {
                                        let (lo, hi) = if s <= day { (s, day) } else { (day, s) };
                                        draft_start.set(Some(lo));
                                        draft_end.set(Some(hi));
                                        draft_start_str.set(lo.format("%Y-%m-%d").to_string());
                                        draft_end_str.set(hi.format("%Y-%m-%d").to_string());
                                    }
                                    _ => {
                                        draft_start.set(Some(day));
                                        draft_end.set(None);
                                        let ds = day.format("%Y-%m-%d").to_string();
                                        draft_start_str.set(ds.clone());
                                        draft_end_str.set(ds);
                                    }
                                }
                            })
                            .flex_1()
                            .h(px(28.0))
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .bg(move || {
                                if is_edge() {
                                    theme().primary
                                } else if is_in_range() {
                                    ut::accent_subtle()
                                } else {
                                    nsh_core::element::AdaptiveColor::TRANSPARENT
                                }
                            })
                            .style_when(move || is_today && !is_edge(), |s| {
                                s.border_1().border_color(move || theme().primary)
                            })
                            .hover(move |s| {
                                s.bg(move || {
                                    if is_edge() {
                                        ut::primary_hover()
                                    } else {
                                        ut::row_hover()
                                    }
                                })
                            })
                            .child(
                                text(format!("{day_num}"))
                                    .text_size(px(11.5))
                                    .line_height(ui::safe_line_height(11.5))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(move || {
                                        if is_edge() {
                                            theme().primary_foreground
                                        } else if is_future {
                                            theme().muted_foreground
                                        } else {
                                            theme().foreground
                                        }
                                    }),
                            );
                        row = row.child(btn);
                    }
                    grid = grid.child(row);
                }
                grid
            })
        }))
        .child(
            view()
                .w_full()
                .pt(px(8.0))
                .border_t_1()
                .border_color(move || theme().border)
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    ui::app_input(
                        move || draft_start_str.get(),
                        "YYYY-MM-DD",
                        move |v| {
                            draft_start_str.set(v.to_owned());
                            if let Some(d) = parse_ymd(v) {
                                draft_start.set(Some(d));
                            }
                        },
                    )
                    .h(px(28.0))
                    .flex_1()
                    .min_w(px(0.0)),
                )
                .child(
                    text("–")
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    ui::app_input(
                        move || draft_end_str.get(),
                        "YYYY-MM-DD",
                        move |v| {
                            draft_end_str.set(v.to_owned());
                            if let Some(d) = parse_ymd(v) {
                                draft_end.set(Some(d));
                            }
                        },
                    )
                    .h(px(28.0))
                    .flex_1()
                    .min_w(px(0.0)),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .justify_end()
                .gap(px(6.0))
                .child(ui::app_button(
                    move || app.raw("取消", "Cancel"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || open.set(false),
                ))
                .child(ui::app_button(
                    move || app.raw("应用", "Apply"),
                    ButtonVariant::Primary,
                    ButtonSize::Sm,
                    move || {
                        let s = draft_start
                            .get_untracked()
                            .or_else(|| parse_ymd(&draft_start_str.get_untracked()));
                        let e = draft_end
                            .get_untracked()
                            .or_else(|| parse_ymd(&draft_end_str.get_untracked()))
                            .or(s);
                        if let (Some(a), Some(b)) = (s, e) {
                            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                            apply_range(UsageRangeSelection::Custom {
                                start_ts: day_boundary_ts(lo, false),
                                end_ts: day_boundary_ts(hi, true),
                            });
                        }
                    },
                )),
        );

        view()
            .test_id("usage-date-picker-popover")
            .w_full()
            .flex_row()
            .items_stretch()
            .child(presets_col)
            .child(calendar_col)
    };

    view().flex_shrink_0().child(
        popover()
            .open(move || Some(open.get()))
            .on_open_change(move |ev: &PopoverEvent| {
                if let PopoverEvent::OpenChange(next, _) = ev {
                    if *next {
                        sync_draft_from_selection();
                    }
                    open.set(*next);
                }
            })
            .placement(Placement::Bottom)
            .align(Align::Start)
            .offset(px(6.0))
            .margin(px(8.0))
            .close_on_escape(true)
            .close_on_press_outside(true)
            .popup_style(|s| {
                s.w(px(456.0))
                    .rounded(px(12.0))
                    .bg(move || theme().popover)
                    .border_1()
                    .border_color(move || theme().border)
                    .shadow_lg()
                    .overflow_hidden()
            })
            .trigger(trigger)
            .child(when(move || open.get(), build_popover_body)),
    )
}

//! Formatting, currency conversion, and chart tick helpers for the Usage Dashboard.

use aitoolplus_core::settings::{AppSettings, Language};
use aitoolplus_core::usage::DailyStats;

use crate::store::{UsageChartMetric, UsageRangeSelection};

#[derive(Debug, Clone, Copy)]
pub struct CurrencyMeta {
    pub code: &'static str,
    pub symbol: &'static str,
    pub label_zh: &'static str,
    pub label_en: &'static str,
    pub fallback_rate: f64,
}

pub const CURRENCIES: &[CurrencyMeta] = &[
    CurrencyMeta {
        code: "USD",
        symbol: "$",
        label_zh: "美元 (USD)",
        label_en: "US Dollar (USD)",
        fallback_rate: 1.0,
    },
    CurrencyMeta {
        code: "CNY",
        symbol: "¥",
        label_zh: "人民币 (CNY)",
        label_en: "Chinese Yuan (CNY)",
        fallback_rate: 7.25,
    },
    CurrencyMeta {
        code: "EUR",
        symbol: "€",
        label_zh: "欧元 (EUR)",
        label_en: "Euro (EUR)",
        fallback_rate: 0.92,
    },
    CurrencyMeta {
        code: "GBP",
        symbol: "£",
        label_zh: "英镑 (GBP)",
        label_en: "British Pound (GBP)",
        fallback_rate: 0.79,
    },
    CurrencyMeta {
        code: "JPY",
        symbol: "¥",
        label_zh: "日元 (JPY)",
        label_en: "Japanese Yen (JPY)",
        fallback_rate: 154.0,
    },
    CurrencyMeta {
        code: "HKD",
        symbol: "HK$",
        label_zh: "港币 (HKD)",
        label_en: "Hong Kong Dollar (HKD)",
        fallback_rate: 7.78,
    },
    CurrencyMeta {
        code: "TWD",
        symbol: "NT$",
        label_zh: "新台币 (TWD)",
        label_en: "New Taiwan Dollar (TWD)",
        fallback_rate: 32.0,
    },
    CurrencyMeta {
        code: "KRW",
        symbol: "₩",
        label_zh: "韩元 (KRW)",
        label_en: "South Korean Won (KRW)",
        fallback_rate: 1380.0,
    },
    CurrencyMeta {
        code: "SGD",
        symbol: "S$",
        label_zh: "新加坡元 (SGD)",
        label_en: "Singapore Dollar (SGD)",
        fallback_rate: 1.34,
    },
];

pub fn currency_meta(code: &str) -> &'static CurrencyMeta {
    CURRENCIES
        .iter()
        .find(|c| c.code.eq_ignore_ascii_case(code))
        .unwrap_or(&CURRENCIES[0])
}

pub fn resolve_currency_rate(settings: &AppSettings) -> (&'static CurrencyMeta, f64) {
    let meta = currency_meta(&settings.usage_currency);
    if meta.code == "USD" {
        return (meta, 1.0);
    }
    let rate = if settings.usage_rate_source == "manual" {
        settings
            .usage_manual_rates
            .get(meta.code)
            .copied()
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(meta.fallback_rate)
    } else {
        settings
            .usage_auto_rates
            .get(meta.code)
            .copied()
            .filter(|r| r.is_finite() && *r > 0.0)
            .or_else(|| {
                settings
                    .usage_manual_rates
                    .get(meta.code)
                    .copied()
                    .filter(|r| r.is_finite() && *r > 0.0)
            })
            .unwrap_or(meta.fallback_rate)
    };
    (meta, rate)
}

pub fn currency_and_rate(app: crate::store::AppStore) -> (&'static CurrencyMeta, f64) {
    app.usage_currency_rate
        .with(|(code, bits)| (currency_meta(code), f64::from_bits(*bits)))
}

pub fn format_money(usd: f64, digits: usize, meta: &CurrencyMeta, rate: f64) -> String {
    let v = if usd.is_finite() { usd * rate } else { 0.0 };
    let sym = meta.symbol;
    if v == 0.0 {
        return if meta.code == "JPY" || meta.code == "KRW" {
            format!("{sym}0")
        } else {
            format!("{sym}{:.*}", digits.min(2), 0.0)
        };
    }
    if meta.code == "JPY" || meta.code == "KRW" {
        if v.abs() >= 1.0 {
            format!("{sym}{}", format_comma_u64(v.round().max(0.0) as u64))
        } else {
            format!("{sym}{v:.2}")
        }
    } else {
        format!("{sym}{v:.digits$}")
    }
}

pub fn format_money_compact(usd: f64, meta: &CurrencyMeta, rate: f64) -> String {
    let converted = if usd.is_finite() { usd * rate } else { 0.0 };
    if converted.abs() >= 0.01 || converted == 0.0 {
        format_money(usd, 2, meta, rate)
    } else {
        format_money(usd, 4, meta, rate)
    }
}

pub fn format_money_tooltip(usd: f64, meta: &CurrencyMeta, rate: f64) -> String {
    let safe = if usd.is_finite() { usd } else { 0.0 };
    if meta.code == "USD" {
        format!("${safe:.6}")
    } else {
        format!("{} (${safe:.6} USD)", format_money(safe, 4, meta, rate))
    }
}

pub fn format_comma_u64(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn format_tokens_locale(n: u64, lang: Language) -> String {
    if crate::i18n::is_zh(lang) {
        if n >= 100_000_000 {
            format!("{:.2} 亿", n as f64 / 100_000_000.0)
        } else if n >= 10_000 {
            format!("{:.1} 万", n as f64 / 10_000.0)
        } else {
            format_comma_u64(n)
        }
    } else if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        format_comma_u64(n)
    }
}

pub fn format_hit_rate(rate: f64) -> String {
    let pct = (rate * 100.0).clamp(0.0, 100.0);
    if pct >= 99.95 {
        "100%".into()
    } else {
        format!("{pct:.1}%")
    }
}

pub fn format_speed_tok_s(output_tokens: u64, duration_ms: u64, is_estimated: bool) -> Option<String> {
    if output_tokens == 0 || duration_ms == 0 {
        return None;
    }
    let tps = (output_tokens as f64) * 1000.0 / (duration_ms as f64);
    if !tps.is_finite() || tps <= 0.0 || tps > 10_000.0 {
        return None;
    }
    let prefix = if is_estimated { "≈" } else { "" };
    if tps >= 100.0 {
        Some(format!("{prefix}{tps:.0} tok/s"))
    } else {
        Some(format!("{prefix}{tps:.1} tok/s"))
    }
}

pub fn format_ttft_ms(ms: Option<u64>) -> String {
    let Some(v) = ms.filter(|&x| x > 0) else {
        return "—".into();
    };
    if v >= 1000 {
        format!("{:.2}s", v as f64 / 1000.0)
    } else {
        format!("{v}ms")
    }
}

pub fn format_latency_ms(ms: u64) -> String {
    if ms == 0 {
        "—".into()
    } else if ms >= 1000 {
        format!("{:.2}s", ms as f64 / 1000.0)
    } else {
        format!("{ms}ms")
    }
}

pub fn format_price_cell(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('$').trim();
    let Ok(val) = trimmed.parse::<f64>() else {
        return "$0.00".into();
    };
    if !val.is_finite() || val <= 0.0 {
        return "$0.00".into();
    }
    let s4 = format!("{val:.4}");
    let trimmed4 = s4.trim_end_matches('0');
    let out = if let Some((int_p, dec_p)) = trimmed4.split_once('.') {
        if dec_p.len() < 2 {
            format!("{int_p}.{dec_p:0<2}")
        } else {
            format!("{int_p}.{dec_p}")
        }
    } else {
        format!("{trimmed4}.00")
    };
    format!("${out}")
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PricingMarks {
    pub fast: bool,
    pub long_context: bool,
    /// `Some(true)` = DeepSeek V4 peak pricing, `Some(false)` = off-peak pricing, `None` = N/A.
    pub deepseek_peak: Option<bool>,
}

pub fn detect_pricing_marks(log: &aitoolplus_core::usage::RequestLogDetail) -> PricingMarks {
    let mult = log.cost_multiplier.trim().parse::<f64>().unwrap_or(1.0);
    let fast = log
        .service_tier
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("fast") || s.eq_ignore_ascii_case("priority"))
        || (log.app_type == "codex" && mult >= 1.99);

    let total_input =
        log.input_tokens as u64 + log.cache_read_tokens as u64 + log.cache_creation_tokens as u64;
    let long_context = log.app_type == "codex" && total_input > 272_000;

    let model_lower = log.model.to_ascii_lowercase();
    let req_lower = log
        .request_model
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_ds_v4 = model_lower.contains("deepseek-v4") || req_lower.contains("deepseek-v4");
    let deepseek_peak = if is_ds_v4 {
        use chrono::{Datelike, Timelike};
        let bj_offset = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
        chrono::DateTime::from_timestamp(log.created_at, 0).map(|dt| {
            let bj = dt.with_timezone(&bj_offset);
            let is_weekday = matches!(
                bj.weekday(),
                chrono::Weekday::Mon
                    | chrono::Weekday::Tue
                    | chrono::Weekday::Wed
                    | chrono::Weekday::Thu
                    | chrono::Weekday::Fri
            );
            let hr = bj.hour();
            is_weekday && ((9..12).contains(&hr) || (14..18).contains(&hr))
        })
    } else {
        None
    };

    PricingMarks {
        fast,
        long_context,
        deepseek_peak,
    }
}

pub fn format_reasoning_effort(effort: &str, lang: Language) -> String {
    let zh = crate::i18n::is_zh(lang);
    match effort.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => if zh { "关闭 (off)".into() } else { "Off".into() },
        "minimal" => if zh { "极低 (minimal)".into() } else { "Minimal".into() },
        "low" => if zh { "低 (low)".into() } else { "Low".into() },
        "medium" => if zh { "中 (medium)".into() } else { "Medium".into() },
        "high" => if zh { "高 (high)".into() } else { "High".into() },
        "xhigh" => if zh { "极高 (xhigh)".into() } else { "X-High".into() },
        "max" => if zh { "最高 (max)".into() } else { "Max".into() },
        other => other.to_string(),
    }
}

pub fn format_relative_sync_time(epoch: Option<i64>, lang: Language) -> String {
    let zh = crate::i18n::is_zh(lang);
    let Some(ts) = epoch else {
        return if zh {
            "立即同步".into()
        } else {
            "Sync Now".into()
        };
    };
    let diff = (chrono::Local::now().timestamp() - ts).max(0);
    if diff < 60 {
        if zh {
            "刚刚同步".into()
        } else {
            "Synced just now".into()
        }
    } else if diff < 3600 {
        let mins = diff / 60;
        if zh {
            format!("{mins} 分钟前同步")
        } else {
            format!("Synced {mins}m ago")
        }
    } else {
        let hrs = diff / 3600;
        if zh {
            format!("{hrs} 小时前同步")
        } else {
            format!("Synced {hrs}h ago")
        }
    }
}

pub fn daily_hit_rate_pct(d: &DailyStats) -> Option<f64> {
    let denom = d.total_input_tokens + d.total_cache_creation_tokens + d.total_cache_read_tokens;
    if denom == 0 {
        None
    } else {
        Some((d.total_cache_read_tokens as f64 / denom as f64) * 100.0)
    }
}

pub fn detect_date_spans(trends: &[DailyStats]) -> (bool, bool) {
    let mut first_day: Option<String> = None;
    let mut first_year: Option<String> = None;
    let mut multi_day = false;
    let mut multi_year = false;

    for d in trends {
        let base = d.date.split("..").next().unwrap_or(&d.date);
        let day_part = base.split(['T', ' ']).next().unwrap_or(base);
        if day_part.len() >= 10 {
            let day = &day_part[..10];
            let yr = &day_part[..4];
            if let Some(ref fd) = first_day {
                if fd != day {
                    multi_day = true;
                }
            } else {
                first_day = Some(day.to_owned());
            }
            if let Some(ref fy) = first_year {
                if fy != yr {
                    multi_year = true;
                }
            } else {
                first_year = Some(yr.to_owned());
            }
        }
        if let Some((_, end)) = d.date.split_once("..")
            && end.len() >= 4
            && let Some(ref fy) = first_year
            && fy != &end[..4]
        {
            multi_year = true;
        }
    }
    (multi_day, multi_year)
}

pub fn format_x_tick_date(
    raw: &str,
    range: UsageRangeSelection,
    spans_multi_days: bool,
    spans_multi_years: bool,
) -> String {
    let start = raw.split("..").next().unwrap_or(raw);
    let is_hourly_range = matches!(range, UsageRangeSelection::Today | UsageRangeSelection::Hours24)
        || matches!(range, UsageRangeSelection::Custom { start_ts, end_ts } if end_ts - start_ts <= 86_400);
    if is_hourly_range
        && let Some((date_part, time_part)) = start.split_once('T').or_else(|| start.split_once(' '))
    {
        let hhmm: String = time_part.chars().take(5).collect();
        if spans_multi_days && date_part.len() >= 10 {
            return format!("{}/{} {hhmm}", &date_part[5..7], &date_part[8..10]);
        }
        return hhmm;
    }
    if start.len() >= 10 {
        if spans_multi_years {
            return format!("{}/{}/{}", &start[2..4], &start[5..7], &start[8..10]);
        }
        return format!("{}/{}", &start[5..7], &start[8..10]);
    }
    start.to_owned()
}

pub fn format_tooltip_date(raw: &str) -> String {
    if let Some((s, e)) = raw.split_once("..") {
        let s_fmt = s.replace('-', "/");
        let e_fmt = if e.len() >= 10 {
            if s.len() >= 4 && &s[..4] != &e[..4] {
                e.replace('-', "/")
            } else {
                format!("{}/{}", &e[5..7], &e[8..10])
            }
        } else {
            e.replace('-', "/")
        };
        return format!("{s_fmt} - {e_fmt}");
    }
    if let Some((d, t)) = raw.split_once('T').or_else(|| raw.split_once(' ')) {
        let hhmm: String = t.chars().take(5).collect();
        return format!("{} {hhmm}", d.replace('-', "/"));
    }
    raw.replace('-', "/")
}

pub fn compute_x_tick_indices(len: usize, plot_width: f32, multi_year: bool) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    if len <= 2 {
        return (0..len).collect();
    }
    let min_px_per_tick = if multi_year { 110.0 } else { 85.0 };
    let width_cap = ((plot_width / min_px_per_tick).floor() as usize).clamp(3, 8);
    if len <= width_cap {
        return (0..len).collect();
    }
    let step = ((len - 1) as f32 / (width_cap - 1) as f32).ceil() as usize;
    let step = step.max(1);
    let mut idxs = Vec::new();
    let mut i = 0;
    while i < len {
        idxs.push(i);
        i += step;
    }
    let last = len - 1;
    let min_tail_gap = ((step as f32) * 0.75).ceil() as usize;
    if let Some(&prev) = idxs.last()
        && prev != last
        && last.saturating_sub(prev) >= min_tail_gap
    {
        idxs.push(last);
    }
    idxs
}

pub fn format_y_axis_value(
    val: f64,
    metric: UsageChartMetric,
    lang: Language,
    meta: &CurrencyMeta,
    rate: f64,
) -> String {
    if val <= 0.0 {
        return match metric {
            UsageChartMetric::Cost => format!("{}0", meta.symbol),
            UsageChartMetric::HitRate => "0%".into(),
            _ => "0".into(),
        };
    }
    match metric {
        UsageChartMetric::Cost => {
            let conv = val * rate;
            if conv >= 10.0 {
                format!("{}{conv:.0}", meta.symbol)
            } else if conv >= 1.0 {
                format!("{}{conv:.1}", meta.symbol)
            } else {
                format!("{}{conv:.2}", meta.symbol)
            }
        }
        UsageChartMetric::HitRate => format!("{:.0}%", val.clamp(0.0, 100.0)),
        UsageChartMetric::Tokens => format_tokens_locale(val.round() as u64, lang),
        UsageChartMetric::Requests => {
            let n = val.round() as u64;
            if crate::i18n::is_zh(lang) && n >= 10_000 {
                format!("{:.1}万", n as f64 / 10_000.0)
            } else if !crate::i18n::is_zh(lang) && n >= 1_000 {
                format!("{:.1}K", n as f64 / 1_000.0)
            } else {
                format_comma_u64(n)
            }
        }
    }
}

pub fn nice_ceil(max_val: f64) -> f64 {
    if !max_val.is_finite() || max_val <= 0.0 {
        return 1.0;
    }
    let exp = max_val.log10().floor();
    let mag = 10.0_f64.powf(exp);
    let norm = max_val / mag;
    let nice = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 4.0 {
        4.0
    } else if norm <= 6.0 {
        6.0
    } else if norm <= 8.0 {
        8.0
    } else {
        10.0
    };
    nice * mag
}

/// Display labels for usage provider names mirroring `cc-switch`'s `providerLabel.ts`.
pub struct UsageProviderLabel {
    pub label: String,
    /// Short label for Request Logs where the `App` column sits right beside `Provider`.
    pub short_label: String,
    /// Optional tooltip explanation for session-log placeholder names.
    pub hint: Option<String>,
}

pub fn format_usage_provider_label(raw: Option<&str>, lang: Language) -> UsageProviderLabel {
    let zh = crate::i18n::is_zh(lang);
    let trimmed = raw.map(str::trim).unwrap_or("");
    if trimmed.is_empty() {
        let label = if zh { "未知供应商" } else { "Unknown Provider" }.to_string();
        return UsageProviderLabel {
            short_label: label.clone(),
            label,
            hint: None,
        };
    }
    if let Some(app_prefix) = trimmed.strip_suffix(" (Session)") {
        let label = if zh {
            format!("{app_prefix} · 会话日志")
        } else {
            format!("{app_prefix} · Session Log")
        };
        let short_label = if zh { "会话日志" } else { "Session Log" }.to_string();
        let hint = Some(
            if zh {
                "没开路由时从客户端的会话日志读取，分不出具体是哪家供应商"
            } else {
                "Imported from local client session logs without gateway routing; exact API provider cannot be identified."
            }
            .to_string(),
        );
        return UsageProviderLabel {
            label,
            short_label,
            hint,
        };
    }
    if let Some(app_prefix) = trimmed.strip_suffix(" (OAuth)") {
        let label = if zh {
            format!("{app_prefix} · 账号登录（OAuth）")
        } else {
            format!("{app_prefix} · Account (OAuth)")
        };
        let short_label = if zh { "账号登录" } else { "OAuth" }.to_string();
        let hint = Some(
            if zh {
                "从会话日志读取，使用客户端官方账号登录"
            } else {
                "Imported from session logs using official account OAuth."
            }
            .to_string(),
        );
        return UsageProviderLabel {
            label,
            short_label,
            hint,
        };
    }
    UsageProviderLabel {
        label: trimmed.to_string(),
        short_label: trimmed.to_string(),
        hint: None,
    }
}

pub fn usage_provider_tooltip(p: &UsageProviderLabel) -> String {
    match p.hint.as_deref() {
        Some(h) => format!("{}\n{h}", p.label),
        None => p.label.clone(),
    }
}

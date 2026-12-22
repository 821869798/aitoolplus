//! Multi-agent session usage ingestion engine.
//!
//! Synchronizes token usage and cost records from local CLI/IDE session stores into
//! `proxy_request_logs` with deterministic SHA-256 request IDs, cross-tool deduplication,
//! incremental mtime+byte cursors, fork-replay protection, and cache-inclusive billing.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::paths::Paths;
use crate::tools::ToolId;
use crate::usage::SessionSyncResult;

pub(crate) const INPUT_TOKEN_SEMANTICS_FRESH: i64 = 2;
const SESSION_PROXY_DEDUP_WINDOW_SECONDS: i64 = 120;
const MAX_LABEL_BYTES: usize = 256;
const DEFAULT_MAX_DEPTH: usize = 10;

// ---------------------------------------------------------------------------
// Pricing & Cost Calculation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct ModelPrice {
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_read_per_m: f64,
    pub cache_creation_per_m: f64,
}

pub(crate) struct PricingTable {
    exact: HashMap<String, ModelPrice>,
    sorted_keys: Vec<(String, ModelPrice)>,
    app_multipliers: HashMap<String, f64>,
    app_sources: HashMap<String, String>,
    has_any_proxy_logs: bool,
    pi_parent_cache: std::cell::RefCell<HashMap<PathBuf, HashSet<String>>>,
    codex_parent_cache: std::cell::RefCell<HashMap<PathBuf, Vec<(i64, CodexTokenSig)>>>,
}

impl PricingTable {
    pub(crate) fn load(conn: &Connection) -> Self {
        let mut exact = HashMap::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT model_id, input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    ModelPrice {
                        input_per_m: r.get::<_, String>(1)?.parse::<f64>().unwrap_or(0.0),
                        output_per_m: r.get::<_, String>(2)?.parse::<f64>().unwrap_or(0.0),
                        cache_read_per_m: r.get::<_, String>(3)?.parse::<f64>().unwrap_or(0.0),
                        cache_creation_per_m: r.get::<_, String>(4)?.parse::<f64>().unwrap_or(0.0),
                    },
                ))
            }) {
                for (id, price) in rows.flatten() {
                    exact.insert(id.to_ascii_lowercase(), price);
                }
            }
        }

        let mut sorted_keys: Vec<(String, ModelPrice)> =
            exact.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        // Longest keys first for deterministic specificity during prefix/substring fallback
        sorted_keys.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));

        let mut app_multipliers = HashMap::new();
        let mut app_sources = HashMap::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT app_type, cost_multiplier, COALESCE(pricing_model_source, 'response') FROM app_pricing_config",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?.to_ascii_lowercase(),
                    r.get::<_, String>(1)?.parse::<f64>().unwrap_or(1.0),
                    r.get::<_, String>(2)?.trim().to_ascii_lowercase(),
                ))
            }) {
                for (app, mult, src) in rows.flatten() {
                    if mult.is_finite() && mult >= 0.0 {
                        app_multipliers.insert(app.clone(), mult);
                    }
                    if !src.is_empty() {
                        app_sources.insert(app, src);
                    }
                }
            }
        }

        let has_any_proxy_logs: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE COALESCE(data_source, 'proxy') = 'proxy')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false);

        Self {
            exact,
            sorted_keys,
            app_multipliers,
            app_sources,
            has_any_proxy_logs,
            pi_parent_cache: std::cell::RefCell::new(HashMap::new()),
            codex_parent_cache: std::cell::RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn pricing_model_for<'a>(
        &self,
        app_type: &str,
        model: &'a str,
        request_model: &'a str,
    ) -> &'a str {
        let prefer_request = self
            .app_sources
            .get(&app_type.to_ascii_lowercase())
            .is_some_and(|s| s == "request");
        if prefer_request {
            if !is_placeholder_pricing_model(request_model) {
                return request_model;
            }
            return model;
        }
        if !is_placeholder_pricing_model(model) && !model_needs_repair(model) {
            return model;
        }
        if !is_placeholder_pricing_model(request_model) && !model_needs_repair(request_model) {
            return request_model;
        }
        model
    }

    pub(crate) fn find_price(&self, model: &str) -> Option<&ModelPrice> {
        let candidates = model_pricing_candidates(model);
        for c in &candidates {
            if let Some(p) = self.exact.get(c) {
                return Some(p);
            }
        }
        // Prefix match (`stored_model` starts with `candidate-` or `candidate` starts with `stored-`)
        for c in &candidates {
            if c.len() < 4 {
                continue;
            }
            for (k, p) in &self.sorted_keys {
                if k.strip_prefix(c.as_str()).is_some_and(|rest| rest.starts_with('-'))
                    || c.strip_prefix(k.as_str()).is_some_and(|rest| rest.starts_with('-'))
                {
                    return Some(p);
                }
            }
        }
        // Deterministic longest substring fallback
        for c in &candidates {
            if c.len() < 4 {
                continue;
            }
            for (k, p) in &self.sorted_keys {
                if k.len() >= 4 && (c.contains(k.as_str()) || k.contains(c.as_str())) {
                    return Some(p);
                }
            }
        }
        None
    }

    pub(crate) fn calculate_costs(
        &self,
        app_type: &str,
        model: &str,
        fresh_input: u32,
        output: u32,
        cache_read: u32,
        cache_creation: u32,
        cache_creation_1h: u32,
        explicit_cost: Option<CostBreakdown>,
    ) -> CostBreakdown {
        if let Some(mut c) = explicit_cost {
            if c.authoritative_zero {
                return CostBreakdown::default();
            }
            if c.total > 0.0 {
                let mult = self.app_multiplier(app_type);
                if (mult - 1.0).abs() > f64::EPSILON {
                    c.input *= mult;
                    c.output *= mult;
                    c.cache_read *= mult;
                    c.cache_creation *= mult;
                    c.total *= mult;
                }
                return c;
            }
        }
        let Some(p) = self.find_price(model) else {
            return CostBreakdown::default();
        };
        let mult = self.app_multiplier(app_type);
        let input_cost = (fresh_input as f64 * p.input_per_m) / 1_000_000.0;
        let output_cost = (output as f64 * p.output_per_m) / 1_000_000.0;
        let cache_read_cost = (cache_read as f64 * p.cache_read_per_m) / 1_000_000.0;
        let cc_1h = cache_creation_1h.min(cache_creation);
        let cc_5m = cache_creation - cc_1h;
        // 5m cache write uses base `cache_creation_per_m`; 1h Anthropic write is 1.6x (2.0 / 1.25)
        let cache_creation_cost =
            ((cc_5m as f64 + cc_1h as f64 * 1.6) * p.cache_creation_per_m) / 1_000_000.0;
        let base_total = input_cost + output_cost + cache_read_cost + cache_creation_cost;
        CostBreakdown {
            input: input_cost * mult,
            output: output_cost * mult,
            cache_read: cache_read_cost * mult,
            cache_creation: cache_creation_cost * mult,
            total: base_total * mult,
            authoritative_zero: false,
        }
    }

    fn app_multiplier(&self, app_type: &str) -> f64 {
        self.app_multipliers
            .get(&app_type.to_ascii_lowercase())
            .copied()
            .unwrap_or(1.0)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CostBreakdown {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_creation: f64,
    pub total: f64,
    pub authoritative_zero: bool,
}

fn is_placeholder_pricing_model(model: &str) -> bool {
    let norm = model.trim().to_ascii_lowercase();
    norm.is_empty() || matches!(norm.as_str(), "unknown" | "null" | "none")
}

fn model_needs_repair(model: &str) -> bool {
    let trimmed = model.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("unknown")
        || trimmed.len() > 96
        || trimmed.contains('\n')
        || trimmed.contains('{')
        || trimmed.contains("-{-")
}

fn format_cost_str(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "0.000000".to_string();
    }
    let fixed6 = format!("{value:.6}");
    if fixed6 != "0.000000" {
        return fixed6;
    }
    let s = format!("{value:.12}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "0" {
        "0.000000".to_string()
    } else {
        trimmed.to_string()
    }
}

fn push_candidate(out: &mut Vec<String>, s: &str) {
    let s = s.trim().to_ascii_lowercase();
    if !s.is_empty() && !out.contains(&s) {
        out.push(s);
    }
}

pub(crate) fn model_pricing_candidates(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return out;
    }

    // Strip routing/tag suffixes such as `[1m]`, `:free`, `:thinking`, `@vertex`
    let base_no_bracket = trimmed
        .split('[')
        .next()
        .unwrap_or(trimmed)
        .split(':')
        .next()
        .unwrap_or(trimmed)
        .split('@')
        .next()
        .unwrap_or(trimmed)
        .trim();

    push_candidate(&mut out, trimmed);
    push_candidate(&mut out, base_no_bracket);
    if trimmed.contains(' ') || trimmed.contains('(') || trimmed.contains(')') {
        push_candidate(&mut out, &normalize_agy_model_slug(trimmed));
    }

    // Strip provider prefixes (e.g. `openrouter/anthropic/claude-sonnet-4-6` -> `claude-sonnet-4-6`)
    for source in [trimmed, base_no_bracket] {
        let mut rest = source;
        while let Some((_, tail)) = rest.split_once('/') {
            push_candidate(&mut out, tail);
            rest = tail;
        }
    }

    // Strip trailing 8-digit date suffix like `-20250929` or ISO `-2026-02-05`
    let current = out.clone();
    for item in current {
        if item.len() > 11 {
            let tail10 = &item[item.len() - 10..];
            let sep = item.as_bytes()[item.len() - 11];
            let bytes = tail10.as_bytes();
            if sep == b'-'
                && bytes[0..4].iter().all(u8::is_ascii_digit)
                && bytes[4] == b'-'
                && bytes[5..7].iter().all(u8::is_ascii_digit)
                && bytes[7] == b'-'
                && bytes[8..10].iter().all(u8::is_ascii_digit)
            {
                push_candidate(&mut out, &item[..item.len() - 11]);
            }
        }
        if let Some((stem, tail)) = item.rsplit_once('-') {
            if tail.len() == 8 && tail.chars().all(|c| c.is_ascii_digit()) {
                push_candidate(&mut out, stem);
            }
        }
    }

    out
}

// ---------------------------------------------------------------------------
// Unified Usage Record & Database Persistence
// ---------------------------------------------------------------------------

fn normalize_reasoning_effort(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim().to_ascii_lowercase();
    match s.as_str() {
        "low" | "medium" | "high" | "xhigh" | "max" | "minimal" | "none" | "off" => Some(s),
        _ => None,
    }
}

fn normalize_service_tier(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim().to_ascii_lowercase();
    match s.as_str() {
        "fast" | "priority" => Some("fast".to_string()),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct UsageRecord {
    pub request_id: String,
    pub alternate_request_ids: Vec<String>,
    pub dedup_namespace: Option<&'static str>,
    pub semantic_id: Option<String>,
    pub has_entry_id: bool,
    pub provider_id: String,
    pub app_type: String,
    pub model: String,
    pub request_model: String,
    pub fresh_input_tokens: u32,
    pub output_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_creation_tokens: u32,
    pub cache_creation_1h_tokens: u32,
    pub explicit_cost: Option<CostBreakdown>,
    pub status_code: i64,
    pub error_message: Option<String>,
    pub session_id: Option<String>,
    pub provider_type: &'static str,
    pub data_source: &'static str,
    pub is_streaming: bool,
    pub created_at: i64,
    pub update_if_higher_output: bool,
    pub reasoning_effort: Option<String>,
    pub service_tier: Option<String>,
}

fn insert_or_update_record(
    conn: &Connection,
    pricing: &PricingTable,
    rec: &UsageRecord,
    report: &mut SessionSyncResult,
) -> Result<(), String> {
    let model = clamp_label(&rec.model, "unknown");
    let request_model = clamp_label(&rec.request_model, &model);
    let provider_id = clamp_label(&rec.provider_id, "_session");
    let pricing_model = pricing.pricing_model_for(&rec.app_type, &model, &request_model);

    // 1. Check primary request_id & alternate request_ids (cross-tool compatibility with cc-switch/legacy)
    type ExistingRow = (String, i64, String, f64, i64, i64, i64, String);
    let mut existing: Option<ExistingRow> = conn
        .prepare_cached(
            "SELECT request_id, output_tokens, model, CAST(total_cost_usd AS REAL),
                    input_tokens, cache_read_tokens, cache_creation_tokens,
                    COALESCE(data_source, 'proxy')
             FROM proxy_request_logs WHERE request_id = ?1",
        )
        .and_then(|mut s| {
            s.query_row(params![rec.request_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })
            .optional()
        })
        .map_err(|e| format!("查询 request_id 失败: {e}"))?;

    if existing.is_none() {
        for alt in &rec.alternate_request_ids {
            existing = conn
                .prepare_cached(
                    "SELECT request_id, output_tokens, model, CAST(total_cost_usd AS REAL),
                            input_tokens, cache_read_tokens, cache_creation_tokens,
                            COALESCE(data_source, 'proxy')
                     FROM proxy_request_logs WHERE request_id = ?1",
                )
                .and_then(|mut s| {
                    s.query_row(params![alt], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                        ))
                    })
                    .optional()
                })
                .map_err(|e| format!("查询 alternate request_id 失败: {e}"))?;
            if existing.is_some() {
                break;
            }
        }
    }

    let is_authoritative_zero = rec.explicit_cost.is_some_and(|c| c.authoritative_zero);
    if let Some((stored_id, stored_out, stored_model, stored_cost, stored_inp, stored_cr, stored_cw, stored_ds)) = existing {
        if stored_ds == "proxy" {
            report.skipped += 1;
            return Ok(());
        }
        let should_update_tokens = rec.update_if_higher_output
            && ((rec.output_tokens as i64) > stored_out
                || (rec.app_type == "hermes"
                    && ((rec.fresh_input_tokens as i64) > stored_inp
                        || (rec.cache_read_tokens as i64) > stored_cr
                        || (rec.cache_creation_tokens as i64) > stored_cw)));
        let should_repair_model = !model_needs_repair(&model)
            && !is_agy_orchestrator(&model)
            && (model_needs_repair(&stored_model) || is_agy_orchestrator(&stored_model));
        let costs = pricing.calculate_costs(
            &rec.app_type,
            pricing_model,
            rec.fresh_input_tokens,
            rec.output_tokens,
            rec.cache_read_tokens,
            rec.cache_creation_tokens,
            rec.cache_creation_1h_tokens,
            rec.explicit_cost,
        );
        let should_fill_cost = !is_authoritative_zero && stored_cost <= 0.0 && costs.total > 0.0;
        let should_fill_meta = rec.reasoning_effort.is_some() || rec.service_tier.is_some();
        if should_update_tokens || should_repair_model || should_fill_cost || should_fill_meta {
            conn.prepare_cached(
                "UPDATE proxy_request_logs SET
                    provider_id = CASE WHEN ?13 = 1 THEN ?18 ELSE provider_id END,
                    model = CASE WHEN ?13 = 1 THEN ?14 ELSE model END,
                    request_model = CASE WHEN ?13 = 1 THEN ?15 ELSE request_model END,
                    input_tokens = CASE WHEN ?16 = 1 THEN ?1 ELSE input_tokens END,
                    output_tokens = CASE WHEN ?16 = 1 THEN ?2 ELSE output_tokens END,
                    cache_read_tokens = CASE WHEN ?16 = 1 THEN ?3 ELSE cache_read_tokens END,
                    cache_creation_tokens = CASE WHEN ?16 = 1 THEN ?4 ELSE cache_creation_tokens END,
                    input_cost_usd = ?5, output_cost_usd = ?6,
                    cache_read_cost_usd = ?7, cache_creation_cost_usd = ?8, total_cost_usd = ?9,
                    input_token_semantics = CASE WHEN ?16 = 1 THEN ?10 ELSE input_token_semantics END,
                    cost_multiplier = CASE WHEN ?17 = 1 THEN '0.0000' ELSE cost_multiplier END,
                    session_id = COALESCE(session_id, ?11),
                    reasoning_effort = COALESCE(reasoning_effort, ?19),
                    service_tier = COALESCE(service_tier, ?20)
                 WHERE request_id = ?12 AND COALESCE(data_source, 'proxy') != 'proxy'",
            )
            .and_then(|mut s| {
                s.execute(params![
                    rec.fresh_input_tokens as i64,
                    rec.output_tokens as i64,
                    rec.cache_read_tokens as i64,
                    rec.cache_creation_tokens as i64,
                    format_cost_str(costs.input),
                    format_cost_str(costs.output),
                    format_cost_str(costs.cache_read),
                    format_cost_str(costs.cache_creation),
                    format_cost_str(costs.total),
                    INPUT_TOKEN_SEMANTICS_FRESH,
                    rec.session_id,
                    stored_id,
                    if should_repair_model { 1i64 } else { 0i64 },
                    model,
                    request_model,
                    if should_update_tokens { 1i64 } else { 0i64 },
                    if is_authoritative_zero { 1i64 } else { 0i64 },
                    rec.provider_id,
                    rec.reasoning_effort,
                    rec.service_tier,
                ])
            })
            .map_err(|e| format!("更新增量会话记录失败: {e}"))?;
        }
        report.skipped += 1;
        return Ok(());
    }

    // 2. Semantic dedup check (e.g. forked Pi/OhMyPi sessions)
    // Split into two separate predicates so SQLite uses PK / idx_session_usage_dedup_semantic
    // instead of falling back to a full scan across the namespace via OR.
    if let (Some(ns), Some(sem)) = (rec.dedup_namespace, rec.semantic_id.as_deref()) {
        let seen_by_req: bool = conn
            .prepare_cached(
                "SELECT EXISTS(
                    SELECT 1 FROM session_usage_dedup
                    WHERE data_source = ?1 AND request_id = ?2
                )",
            )
            .and_then(|mut s| s.query_row(params![ns, rec.request_id], |r| r.get(0)))
            .unwrap_or(false);
        let seen_by_sem: bool = if seen_by_req {
            true
        } else if rec.has_entry_id {
            // Entries with an explicit ID only dedup against legacy ID-less (`has_entry_id = 0`) rows.
            conn.prepare_cached(
                "SELECT EXISTS(
                    SELECT 1 FROM session_usage_dedup
                    WHERE data_source = ?1 AND semantic_id = ?2 AND has_entry_id = 0
                )",
            )
            .and_then(|mut s| s.query_row(params![ns, sem], |r| r.get(0)))
            .unwrap_or(false)
        } else {
            conn.prepare_cached(
                "SELECT EXISTS(
                    SELECT 1 FROM session_usage_dedup
                    WHERE data_source = ?1 AND semantic_id = ?2
                )",
            )
            .and_then(|mut s| s.query_row(params![ns, sem], |r| r.get(0)))
            .unwrap_or(false)
        };
        if seen_by_sem {
            report.skipped += 1;
            return Ok(());
        }
    }

    // 3. Cross-source proxy fingerprint dedup (+/- 120s against data_source = 'proxy')
    if pricing.has_any_proxy_logs && has_matching_proxy_log(conn, rec, &model)? {
        report.skipped += 1;
        return Ok(());
    }

    let costs = pricing.calculate_costs(
        &rec.app_type,
        pricing_model,
        rec.fresh_input_tokens,
        rec.output_tokens,
        rec.cache_read_tokens,
        rec.cache_creation_tokens,
        rec.cache_creation_1h_tokens,
        rec.explicit_cost,
    );

    let mult_str = if is_authoritative_zero {
        "0.0000".to_string()
    } else {
        format!("{:.4}", pricing.app_multiplier(&rec.app_type))
    };

    let inserted = conn
        .prepare_cached(
            "INSERT OR IGNORE INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_token_semantics,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
                latency_ms, status_code, error_message, session_id,
                provider_type, is_streaming, cost_multiplier, created_at, data_source,
                reasoning_effort, service_tier
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        )
        .and_then(|mut s| {
            s.execute(params![
                rec.request_id,
                provider_id,
                rec.app_type,
                model,
                request_model,
                rec.fresh_input_tokens as i64,
                rec.output_tokens as i64,
                rec.cache_read_tokens as i64,
                rec.cache_creation_tokens as i64,
                INPUT_TOKEN_SEMANTICS_FRESH,
                format_cost_str(costs.input),
                format_cost_str(costs.output),
                format_cost_str(costs.cache_read),
                format_cost_str(costs.cache_creation),
                format_cost_str(costs.total),
                rec.status_code,
                rec.error_message,
                rec.session_id,
                rec.provider_type,
                if rec.is_streaming { 1i64 } else { 0i64 },
                mult_str,
                rec.created_at,
                rec.data_source,
                rec.reasoning_effort,
                rec.service_tier,
            ])
        })
        .map_err(|e| format!("写入使用统计日志失败: {e}"))?;

    if inserted > 0 {
        report.imported += 1;
        if let (Some(ns), Some(sem)) = (rec.dedup_namespace, rec.semantic_id.as_deref()) {
            let _ = conn
                .prepare_cached(
                    "INSERT OR IGNORE INTO session_usage_dedup
                     (data_source, request_id, semantic_id, has_entry_id)
                     VALUES (?1, ?2, ?3, ?4)",
                )
                .and_then(|mut s| {
                    s.execute(params![
                        ns,
                        rec.request_id,
                        sem,
                        if rec.has_entry_id { 1i64 } else { 0i64 },
                    ])
                });
        }
    } else {
        report.skipped += 1;
    }
    Ok(())
}

/// Recalculate zero-cost rows once pricing becomes available (or after display-model slug repair).
/// Skips zero-multiplier and zero-priced (free) rows, and preserves sub-micro-dollar precision.
pub(crate) fn backfill_missing_usage_costs_on_conn(
    conn: &Connection,
    only_model_id: Option<&str>,
) -> Result<u64, String> {
    let pricing = PricingTable::load(conn);
    let target_candidates: Option<Vec<String>> = only_model_id.map(model_pricing_candidates);

    let mut rows_to_update: Vec<(String, String, String, String, String, String, u32, u32, u32, u32, i64, f64)> =
        Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT request_id, app_type, model, COALESCE(request_model, model),
                        COALESCE(cost_multiplier, '1.0'),
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        COALESCE(input_token_semantics, 0)
                 FROM proxy_request_logs
                 WHERE CAST(total_cost_usd AS REAL) <= 0
                   AND (input_tokens > 0 OR output_tokens > 0
                        OR cache_read_tokens > 0 OR cache_creation_tokens > 0)",
            )
            .map_err(|e| format!("查询待回填零成本记录失败: {e}"))?;
        let mapped = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?.max(0) as u32,
                    r.get::<_, i64>(6)?.max(0) as u32,
                    r.get::<_, i64>(7)?.max(0) as u32,
                    r.get::<_, i64>(8)?.max(0) as u32,
                    r.get::<_, i64>(9)?,
                ))
            })
            .map_err(|e| format!("读取待回填零成本记录失败: {e}"))?;

        for (req_id, app_type, model, req_model, mult_str, inp, out, cr, cw, semantics) in
            mapped.flatten()
        {
            let mult = mult_str.trim().parse::<f64>().unwrap_or(1.0);
            if !mult.is_finite() || mult <= 0.0 {
                continue;
            }
            if let Some(ref targets) = target_candidates {
                let mut matches = false;
                for field in [model.as_str(), req_model.as_str()] {
                    for cand in model_pricing_candidates(field) {
                        if targets.iter().any(|t| {
                            t == &cand
                                || (t.len() >= 4
                                    && cand
                                        .strip_prefix(t.as_str())
                                        .is_some_and(|rest| rest.starts_with('-')))
                                || (cand.len() >= 4
                                    && t.strip_prefix(cand.as_str())
                                        .is_some_and(|rest| rest.starts_with('-')))
                        }) {
                            matches = true;
                            break;
                        }
                    }
                    if matches {
                        break;
                    }
                }
                if !matches {
                    continue;
                }
            }

            let billing_model = pricing.pricing_model_for(&app_type, &model, &req_model);
            let Some(p) = pricing.find_price(billing_model) else {
                continue;
            };

            let app_lower = app_type.to_ascii_lowercase();
            // Claude's `input_tokens` is always fresh; only Codex, Grok/GrokBuild, and Gemini
            // historically stored cache-inclusive input tokens on proxy/cc-switch rows.
            let cache_inclusive_app = matches!(
                app_lower.as_str(),
                "codex" | "grok" | "grokbuild" | "gemini"
            );
            let fresh_input = if !cache_inclusive_app || semantics == INPUT_TOKEN_SEMANTICS_FRESH {
                inp
            } else if semantics == 1 {
                inp.saturating_sub(cr).saturating_sub(cw)
            } else {
                inp.saturating_sub(cr)
            };

            let input_cost = (fresh_input as f64 * p.input_per_m) / 1_000_000.0;
            let output_cost = (out as f64 * p.output_per_m) / 1_000_000.0;
            let cache_read_cost = (cr as f64 * p.cache_read_per_m) / 1_000_000.0;
            let cache_creation_cost = (cw as f64 * p.cache_creation_per_m) / 1_000_000.0;
            let base_total = input_cost + output_cost + cache_read_cost + cache_creation_cost;
            let total_cost = base_total * mult;
            if !total_cost.is_finite() || total_cost <= 0.0 {
                continue;
            }

            rows_to_update.push((
                req_id,
                format_cost_str(input_cost),
                format_cost_str(output_cost),
                format_cost_str(cache_read_cost),
                format_cost_str(cache_creation_cost),
                format_cost_str(total_cost),
                inp,
                out,
                cr,
                cw,
                semantics,
                total_cost,
            ));
        }
    }

    if rows_to_update.is_empty() {
        return Ok(0);
    }

    conn.execute_batch("BEGIN IMMEDIATE TRANSACTION;")
        .map_err(|e| format!("开启成本回填事务失败: {e}"))?;
    let mut updated = 0u64;
    let res: Result<(), String> = (|| {
        let mut stmt = conn
            .prepare_cached(
                "UPDATE proxy_request_logs
                 SET input_cost_usd = ?1,
                     output_cost_usd = ?2,
                     cache_read_cost_usd = ?3,
                     cache_creation_cost_usd = ?4,
                     total_cost_usd = ?5
                 WHERE request_id = ?6",
            )
            .map_err(|e| format!("准备更新回填成本失败: {e}"))?;
        for (req_id, in_c, out_c, cr_c, cw_c, tot_c, ..) in &rows_to_update {
            updated += stmt
                .execute(params![in_c, out_c, cr_c, cw_c, tot_c, req_id])
                .map_err(|e| format!("执行更新回填成本失败: {e}"))? as u64;
        }
        Ok(())
    })();
    match res {
        Ok(()) => conn
            .execute_batch("COMMIT;")
            .map_err(|e| format!("提交成本回填事务失败: {e}"))?,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(e);
        }
    }
    Ok(updated)
}

fn has_matching_proxy_log(conn: &Connection, rec: &UsageRecord, model: &str) -> Result<bool, String> {
    conn.prepare_cached(
        "SELECT EXISTS (
            SELECT 1 FROM proxy_request_logs l
            WHERE COALESCE(l.data_source, 'proxy') = 'proxy'
              AND l.app_type = ?1
              AND l.status_code >= 200 AND l.status_code < 300
              AND l.input_tokens = ?3
              AND l.output_tokens = ?4
              AND l.cache_read_tokens = ?5
              AND l.cache_creation_tokens = ?6
              AND l.created_at BETWEEN ?7 - ?8 AND ?7 + ?8
              AND (LOWER(l.model) = LOWER(?2) OR LOWER(l.model) = 'unknown' OR LOWER(?2) = 'unknown')
        )",
    )
    .and_then(|mut s| {
        s.query_row(
            params![
                rec.app_type,
                model,
                rec.fresh_input_tokens as i64,
                rec.output_tokens as i64,
                rec.cache_read_tokens as i64,
                rec.cache_creation_tokens as i64,
                rec.created_at,
                SESSION_PROXY_DEDUP_WINDOW_SECONDS,
            ],
            |r| r.get::<_, bool>(0),
        )
    })
    .map_err(|e| format!("查询 proxy 去重失败: {e}"))
}

// ---------------------------------------------------------------------------
// Cursor Management (handles 19-digit ns, 13-digit ms, 10-digit s + byte size)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct CursorRow {
    last_modified: i64,
    last_line_offset: i64,
    last_byte_offset: Option<i64>,
    last_tail_fingerprint: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
struct FileStamp {
    mtime_nanos: i64,
    mtime_millis: i64,
    mtime_secs: i64,
    byte_size: i64,
}

impl FileStamp {
    fn from_path(path: &Path) -> Self {
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(_) => {
                return Self {
                    mtime_nanos: 0,
                    mtime_millis: 0,
                    mtime_secs: 0,
                    byte_size: 0,
                }
            }
        };
        let dur = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let (ns, ms, s) = match dur {
            Some(d) => (d.as_nanos() as i64, d.as_millis() as i64, d.as_secs() as i64),
            None => (0, 0, 0),
        };
        Self {
            mtime_nanos: ns,
            mtime_millis: ms,
            mtime_secs: s,
            byte_size: meta.len() as i64,
        }
    }

    /// For SQLite DB files, include `-wal` and `-shm` sidecars in mtime & size
    /// so WAL appends trigger incremental sync even when the main DB mtime hasn't changed.
    fn from_sqlite_path(path: &Path) -> Self {
        let mut stamp = Self::from_path(path);
        for suffix in ["-wal", "-shm"] {
            let sidecar = PathBuf::from(format!("{}{}", path.display(), suffix));
            if sidecar.exists() {
                let s = Self::from_path(&sidecar);
                stamp.mtime_nanos = stamp.mtime_nanos.max(s.mtime_nanos);
                stamp.mtime_millis = stamp.mtime_millis.max(s.mtime_millis);
                stamp.mtime_secs = stamp.mtime_secs.max(s.mtime_secs);
                stamp.byte_size = stamp.byte_size.saturating_add(s.byte_size);
            }
        }
        stamp
    }

    fn matches(&self, cursor: &CursorRow) -> bool {
        let mtime_match = (self.mtime_nanos > 0 && cursor.last_modified == self.mtime_nanos)
            || (self.mtime_millis > 0 && cursor.last_modified == self.mtime_millis)
            || (self.mtime_secs > 0 && cursor.last_modified == self.mtime_secs);
        if !mtime_match {
            return false;
        }
        // If `last_byte_offset` was recorded, verify byte length too (Windows mtime lag guard).
        match cursor.last_byte_offset {
            Some(saved_bytes) => saved_bytes == self.byte_size,
            None => true,
        }
    }
}

fn load_cursors(conn: &Connection) -> HashMap<String, CursorRow> {
    let mut map = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT file_path, last_modified, COALESCE(last_line_offset, 0), last_byte_offset, last_tail_fingerprint
         FROM session_log_sync",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                CursorRow {
                    last_modified: r.get(1)?,
                    last_line_offset: r.get(2)?,
                    last_byte_offset: r.get(3)?,
                    last_tail_fingerprint: r.get(4)?,
                },
            ))
        }) {
            for (k, v) in rows.flatten() {
                map.insert(k, v);
            }
        }
    }
    map
}

fn save_cursor_full(
    conn: &Connection,
    key: &str,
    mtime_millis: i64,
    line_offset: i64,
    byte_offset: i64,
    tail_fingerprint: Option<i64>,
) {
    let now_sec = Local::now().timestamp();
    let _ = conn.prepare_cached(
        "INSERT INTO session_log_sync
            (file_path, last_modified, last_line_offset, last_synced_at, last_byte_offset, last_tail_fingerprint)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(file_path) DO UPDATE SET
            last_modified = excluded.last_modified,
            last_line_offset = excluded.last_line_offset,
            last_synced_at = excluded.last_synced_at,
            last_byte_offset = excluded.last_byte_offset,
            last_tail_fingerprint = excluded.last_tail_fingerprint",
    )
    .and_then(|mut s| {
        s.execute(params![
            key,
            mtime_millis,
            line_offset,
            now_sec,
            byte_offset,
            tail_fingerprint,
        ])
    });
}

fn save_cursor(conn: &Connection, key: &str, stamp: FileStamp, line_offset: i64) {
    save_cursor_full(
        conn,
        key,
        stamp.mtime_millis,
        line_offset,
        stamp.byte_size,
        None,
    );
}

fn compute_tail_fingerprint(file: &mut File, end_offset: u64) -> Option<i64> {
    if end_offset == 0 {
        return None;
    }
    let window = end_offset.min(256) as usize;
    let start = end_offset - window as u64;
    if file.seek(SeekFrom::Start(start)).is_err() {
        return None;
    }
    let mut buf = vec![0u8; window];
    if file.read_exact(&mut buf).is_err() {
        return None;
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in buf {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Some(hash as i64)
}

// ---------------------------------------------------------------------------
// Orchestrator
// ---------------------------------------------------------------------------

fn begin_tx_once(conn: &Connection, in_tx: &mut bool) {
    if !*in_tx && conn.execute_batch("BEGIN IMMEDIATE TRANSACTION;").is_ok() {
        *in_tx = true;
    }
}

fn commit_tx_if_open(conn: &Connection, in_tx: &mut bool) {
    if *in_tx {
        let _ = conn.execute_batch("COMMIT;");
        *in_tx = false;
    }
}

pub(crate) fn sync_all(conn: &Connection, paths: &Paths) -> Result<SessionSyncResult, String> {
    let mut report = SessionSyncResult::default();
    let pricing = PricingTable::load(conn);
    let mut cursors = load_cursors(conn);
    let mut in_tx = false;
    let reindex_tools = sync_usage_bridge_bindings(conn, paths, &cursors, &mut in_tx, &mut report)?;

    // 1. Pi
    let pi_session_override = if crate::paths::home_dir().as_deref() == Some(paths.home.as_path()) {
        std::env::var("PI_CODING_AGENT_SESSION_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    } else {
        None
    };
    {
        let tool = ToolId::Pi;
        let (app_type, req_prefix, fallback_provider, dedup_ns) =
            ("pi", "pi_session", "_pi_session", "pi_session");
        let sessions_dir = pi_session_override
            .clone()
            .unwrap_or_else(|| paths.tool_root(ToolId::Pi).join("sessions"));
        let files = collect_files(
            &sessions_dir,
            &["jsonl"],
            &["context-fold", "subagents", "tool-results", "memory", "subagent-artifacts"],
            true,
        );
        // Process non-fork or older sessions first so parent semantic keys exist when forks run
        let mut sorted = files;
        sorted.sort();
        let force_reindex = reindex_tools.contains(&tool);
        for path in sorted {
            // 首次读到桥接映射时，从旧版已扫描的父工具会话补齐回合起点
            if force_reindex {
                cursors.remove(path.to_string_lossy().as_ref());
            }
            sync_file_step(
                conn,
                &cursors,
                &mut in_tx,
                &path,
                None,
                &mut report,
                |cursor, stamp, rep| {
                    ingest_pi_compatible(
                        conn,
                        &pricing,
                        &path,
                        app_type,
                        req_prefix,
                        fallback_provider,
                        dedup_ns,
                        cursor,
                        stamp,
                        rep,
                    )
                },
            );
        }
    }

    // 2. Claude Code (`<tool_root(ClaudeCode)>/projects/**/*.jsonl`, including subagents & workflows)
    let claude_projects = paths.tool_root(ToolId::ClaudeCode).join("projects");
    for path in collect_files(
        &claude_projects,
        &["jsonl"],
        &["tool-results", "memory"],
        false,
    ) {
        sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
            ingest_claude_jsonl(
                conn,
                &pricing,
                &path,
                "claude",
                "session",
                Some("claude"),
                "_session",
                "session_log",
                rep,
            )
        });
    }

    // 3. Claude Desktop (projects & local-agent-mode-sessions JSONL / audit.jsonl)
    for cd_root in claude_desktop_roots(paths) {
        for sub in ["projects", "local-agent-mode-sessions"] {
            let dir = cd_root.join(sub);
            let mut audit_files = Vec::new();
            for path in collect_files(&dir, &["jsonl"], &["tool-results"], false) {
                if path.file_name().and_then(|n| n.to_str()) == Some("audit.jsonl") {
                    audit_files.push(path);
                    continue;
                }
                sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
                    ingest_claude_jsonl(
                        conn,
                        &pricing,
                        &path,
                        "claude_desktop",
                        "claude_desktop",
                        None,
                        "_claude_desktop_session",
                        "claude_desktop_session",
                        rep,
                    )
                });
            }
            for path in audit_files {
                sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
                    ingest_claude_desktop_audit_jsonl(conn, &pricing, &path, rep)
                });
            }
        }
    }

    // 4. Codex (~/.codex/sessions & ~/.codex/archived_sessions)
    let mut codex_files = Vec::new();
    for sub in ["sessions", "archived_sessions"] {
        codex_files.extend(collect_files(
            &paths.tool_root(ToolId::Codex).join(sub),
            &["jsonl"],
            &[],
            true,
        ));
    }
    codex_files.sort();
    let rollout_index = build_codex_rollout_index(&codex_files);
    for path in &codex_files {
        sync_file_step(conn, &cursors, &mut in_tx, path, None, &mut report, |_, _, rep| {
            ingest_codex_jsonl(conn, &pricing, path, &rollout_index, rep)
        });
    }

    // 5. Antigravity (~/.gemini/antigravity*{,/brain/*/.system_generated/logs/transcript.jsonl} + conversations/*.db fallback)
    let default_agy_model = read_default_agy_model(&paths.home);
    for sub in ["antigravity-cli", "antigravity-ide", "antigravity"] {
        let brain = paths.home.join(".gemini").join(sub).join("brain");
        if let Ok(entries) = fs::read_dir(&brain) {
            for entry in entries.flatten() {
                let logs_dir = entry.path().join(".system_generated").join("logs");
                let primary = logs_dir.join("transcript.jsonl");
                let fallback = logs_dir.join("transcript_full.jsonl");
                let target = if primary.is_file() {
                    primary
                } else if fallback.is_file() {
                    fallback
                } else {
                    continue;
                };
                report.files_scanned += 1;
                let stamp = FileStamp::from_path(&target);
                let key = target.to_string_lossy().to_string();
                let cursor = cursors.get(&key).copied();
                if cursor.is_some_and(|c| stamp.matches(&c)) {
                    continue;
                }
                begin_tx_once(conn, &mut in_tx);
                let (line_offset, consumed_bytes, tail_fp) = ingest_antigravity_jsonl(
                    conn,
                    &pricing,
                    &target,
                    cursor,
                    &default_agy_model,
                    &mut report,
                );
                save_cursor_full(
                    conn,
                    &key,
                    stamp.mtime_millis,
                    line_offset,
                    consumed_bytes as i64,
                    tail_fp,
                );
                commit_tx_if_open(conn, &mut in_tx);
            }
        }
    }
    ingest_antigravity_dbs(conn, &pricing, &paths.home, &cursors, &mut in_tx, &mut report);

    // 6. OpenCode (SQLite opencode.db V1/V2 + legacy storage/message JSON fallback)
    let mut found_opencode_db = false;
    for db_path in opencode_db_candidates(paths) {
        if db_path.is_file() {
            found_opencode_db = true;
            let stamp = FileStamp::from_sqlite_path(&db_path);
            let key = format!("opencode_db_v2:{}", db_path.to_string_lossy());
            report.files_scanned += 1;
            if cursors.get(&key).is_some_and(|c| stamp.matches(c)) {
                continue;
            }
            begin_tx_once(conn, &mut in_tx);
            let (rows, has_incomplete) = ingest_opencode_db(conn, &pricing, &db_path, &mut report);
            if !has_incomplete {
                save_cursor(conn, &key, stamp, rows);
            }
            commit_tx_if_open(conn, &mut in_tx);
        }
    }
    if !found_opencode_db {
        for dir in opencode_storage_candidates(paths) {
            let msg_dir = dir.join("storage").join("message");
            for path in collect_files(&msg_dir, &["json"], &[], true) {
                sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
                    ingest_opencode_message_json(conn, &pricing, &path, rep)
                });
            }
        }
    }

    // 8. Grok (~/.grok/{sessions,archived_sessions}/**/updates.jsonl & ~/.grok/logs/unified.jsonl)
    // Process `updates.jsonl` first so sessions already covered by turn aggregates are not
    // double-counted by per-inference lines in `unified.jsonl`.
    let grok_root = paths.tool_root(ToolId::Grok);
    let mut grok_updates_sids = HashSet::new();
    for sub in ["sessions", "archived_sessions"] {
        for path in collect_files(&grok_root.join(sub), &["jsonl"], &["subagents"], true) {
            if path.file_name().and_then(|n| n.to_str()) == Some("updates.jsonl") {
                sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
                    ingest_grok_updates(conn, &pricing, &path, &mut grok_updates_sids, rep)
                });
            }
        }
    }
    let grok_unified = grok_root.join("logs").join("unified.jsonl");
    if grok_unified.is_file() {
        sync_file_step(conn, &cursors, &mut in_tx, &grok_unified, None, &mut report, |_, _, rep| {
            ingest_grok_unified_log(conn, &pricing, &grok_unified, &grok_updates_sids, rep)
        });
    }

    // 9. Kimi ($KIMI_SHARE_DIR, ~/.kimi/sessions, ~/.kimi-code & <tool_root(Kimi)>)
    let mut kimi_dirs = Vec::new();
    if crate::paths::home_dir().as_deref() == Some(paths.home.as_path())
        && let Ok(env_dir) = std::env::var("KIMI_SHARE_DIR")
        && !env_dir.trim().is_empty()
    {
        let p = PathBuf::from(env_dir);
        if !kimi_dirs.contains(&p) {
            kimi_dirs.push(p);
        }
    }
    for cand in [
        paths.tool_root(ToolId::Kimi),
        paths.home.join(".kimi"),
        paths.home.join(".kimi-code"),
    ] {
        if !kimi_dirs.contains(&cand) {
            kimi_dirs.push(cand);
        }
    }
    let mut seen_kimi_files = HashSet::new();
    for kimi_dir in kimi_dirs {
        for path in collect_files(&kimi_dir, &["jsonl"], &["subagents"], true) {
            if !seen_kimi_files.insert(path.clone()) {
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let parent_name = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let in_trees = parent_name == "trees";
            let in_sessions = path.components().any(|c| c.as_os_str() == "sessions");
            if name == "wire.jsonl" || in_trees || in_sessions {
                sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
                    ingest_kimi_jsonl(conn, &pricing, &path, rep)
                });
            }
        }
    }

    // 10. OpenClaw (~/.openclaw/agents/*/sessions/*.jsonl & **/openclaw-agent.sqlite)
    let openclaw_root = paths.tool_root(ToolId::OpenClaw);
    for path in collect_files(&openclaw_root.join("agents"), &["jsonl"], &["subagents"], true) {
        if path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            == Some("sessions")
        {
            sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
                ingest_openclaw_jsonl(conn, &pricing, &path, rep)
            });
        }
    }
    let mut openclaw_dbs = Vec::new();
    let root_oc_db = openclaw_root.join("openclaw-agent.sqlite");
    if root_oc_db.is_file() {
        openclaw_dbs.push(root_oc_db);
    }
    for path in collect_files(&openclaw_root, &["sqlite"], &[], true) {
        if path.file_name().and_then(|n| n.to_str()) == Some("openclaw-agent.sqlite")
            && !openclaw_dbs.contains(&path)
        {
            openclaw_dbs.push(path);
        }
    }
    for openclaw_db in openclaw_dbs {
        let stamp = FileStamp::from_sqlite_path(&openclaw_db);
        let key = openclaw_db.to_string_lossy().to_string();
        report.files_scanned += 1;
        if !cursors.get(&key).is_some_and(|c| stamp.matches(c)) {
            begin_tx_once(conn, &mut in_tx);
            let rows = ingest_openclaw_sqlite(conn, &pricing, &openclaw_db, &mut report);
            save_cursor(conn, &key, stamp, rows);
            commit_tx_if_open(conn, &mut in_tx);
        }
    }

    // 11. Hermes (<root>/state.db + <root>/profiles/*/state.db)
    let hermes_root = paths.tool_root(ToolId::Hermes);
    for (hermes_db, source_prefix) in hermes_database_paths(&hermes_root) {
        let stamp = FileStamp::from_sqlite_path(&hermes_db);
        let key = hermes_db.to_string_lossy().to_string();
        report.files_scanned += 1;
        if !cursors.get(&key).is_some_and(|c| stamp.matches(c)) {
            begin_tx_once(conn, &mut in_tx);
            let rows = ingest_hermes_db(conn, &pricing, &hermes_db, &source_prefix, &mut report);
            save_cursor(conn, &key, stamp, rows);
            commit_tx_if_open(conn, &mut in_tx);
        }
    }

    // 12. Dsh (~/.dsh/sessions/**/session[.vN].jsonl)
    let dsh_files = select_dsh_generation_files(collect_files(
        &paths.tool_root(ToolId::Dsh).join("sessions"),
        &["jsonl"],
        &[],
        true,
    ));
    for path in dsh_files {
        sync_file_step(conn, &cursors, &mut in_tx, &path, None, &mut report, |_, _, rep| {
            ingest_dsh_jsonl(conn, &pricing, &path, rep)
        });
    }

    // 13. MiniMax Code (`<mcode_root>/v2/sqlite/runtime-state.sqlite`)
    let mcode_db = crate::adapters::mcode::sqlite_db_path(paths);
    if mcode_db.is_file() {
        let stamp = FileStamp::from_sqlite_path(&mcode_db);
        let key = format!("mcode:{}", mcode_db.display());
        let last_id = cursors
            .get(&key)
            .map(|c| c.last_line_offset)
            .unwrap_or(0);
        report.files_scanned += 1;
        if !cursors.get(&key).is_some_and(|c| stamp.matches(c)) {
            begin_tx_once(conn, &mut in_tx);
            let max_id = ingest_mcode_sqlite(conn, &pricing, &mcode_db, last_id, &mut report);
            save_cursor(conn, &key, stamp, max_id.max(last_id));
            commit_tx_if_open(conn, &mut in_tx);
        }
    }

    commit_tx_if_open(conn, &mut in_tx);

    // Record last run timestamp so startup cooldown skips redundant off-page scans
    // even when 0 session files changed.
    let now_sec = Local::now().timestamp();
    let _ = conn.execute(
        "INSERT INTO session_log_sync
            (file_path, last_modified, last_line_offset, last_synced_at, last_byte_offset, last_tail_fingerprint)
         VALUES ('__sync_meta__:last_run', 0, 0, ?1, NULL, NULL)
         ON CONFLICT(file_path) DO UPDATE SET last_synced_at = excluded.last_synced_at",
        params![now_sec],
    );

    // Backfill any previously stored zero-cost rows that now match available pricing.
    let _ = backfill_missing_usage_costs_on_conn(conn, None);

    Ok(report)
}

fn sync_file_step<F>(
    conn: &Connection,
    cursors: &HashMap<String, CursorRow>,
    in_tx: &mut bool,
    path: &Path,
    override_stamp: Option<FileStamp>,
    report: &mut SessionSyncResult,
    mut f: F,
) where
    F: FnMut(Option<CursorRow>, FileStamp, &mut SessionSyncResult) -> i64,
{
    report.files_scanned += 1;
    let stamp = override_stamp.unwrap_or_else(|| FileStamp::from_path(path));
    let key = path.to_string_lossy().to_string();
    let cursor = cursors.get(&key).copied();
    if cursor.is_some_and(|c| stamp.matches(&c)) {
        return;
    }
    begin_tx_once(conn, in_tx);
    let line_offset = f(cursor, stamp, report);
    save_cursor(conn, &key, stamp, line_offset);
    commit_tx_if_open(conn, in_tx);
}

// ---------------------------------------------------------------------------
// 1. Pi & OhMyPi (+ declarative usage bridge adapters)
// ---------------------------------------------------------------------------

struct UsageBridgeAdapter {
    name: &'static str,
    parent_tool: ToolId,
    parent_app: &'static str,
    child_app: &'static str,
    bindings_rel_path: &'static str,
    message_apis: &'static [&'static str],
    parse_bindings: fn(&Value) -> Vec<(String, String)>,
}

fn parse_antigravity_bridge_sessions(root: &Value) -> Vec<(String, String)> {
    let Some(obj) = root.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, value) in obj {
        let Some(sid) = key.strip_prefix("sid:") else {
            continue;
        };
        let sid = sid.strip_suffix("@lean").unwrap_or(sid);
        let sid = sid.strip_suffix("@acp").unwrap_or(sid);
        if !sid.is_empty()
            && let Some(cid) = nonempty_str(value.get("conversationId"))
        {
            out.push((sid.to_string(), cid.to_string()));
        }
    }
    out
}

const USAGE_BRIDGE_ADAPTERS: &[UsageBridgeAdapter] = &[
    UsageBridgeAdapter {
        name: "pi-antigravity-bridge",
        parent_tool: ToolId::Pi,
        parent_app: "pi",
        child_app: "agy",
        bindings_rel_path: "antigravity-bridge/sessions.json",
        message_apis: &["agy-bridge"],
        parse_bindings: parse_antigravity_bridge_sessions,
    },
];

fn match_bridge_child_app(parent_app: &str, message_api: &str) -> Option<&'static str> {
    USAGE_BRIDGE_ADAPTERS
        .iter()
        .find(|adapter| {
            adapter.parent_app == parent_app
                && adapter.message_apis.iter().any(|&api| api == message_api)
        })
        .map(|adapter| adapter.child_app)
}

// 保留已见过的绑定：压缩或切换引擎会轮换子会话，但不会改变历史用量
fn sync_usage_bridge_bindings(
    conn: &Connection,
    paths: &Paths,
    cursors: &HashMap<String, CursorRow>,
    in_tx: &mut bool,
    report: &mut SessionSyncResult,
) -> Result<HashSet<ToolId>, String> {
    let mut reindex_tools = HashSet::new();
    for adapter in USAGE_BRIDGE_ADAPTERS {
        let path = paths.tool_root(adapter.parent_tool).join(adapter.bindings_rel_path);
        let stamp = FileStamp::from_path(&path);
        let key = format!("bridge:{}:{}", adapter.name, path.to_string_lossy());
        let cursor = cursors.get(&key);
        if stamp.byte_size == 0 || cursor.is_some_and(|c| stamp.matches(c)) {
            continue;
        }
        let parsed = File::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|f| serde_json::from_reader::<_, Value>(BufReader::new(f)).map_err(|e| e.to_string()));
        let root_val = match parsed {
            Ok(v) => v,
            Err(e) => {
                report.errors.push(format!("读取 {} 会话映射失败: {e}", adapter.name));
                continue;
            }
        };
        let pairs = (adapter.parse_bindings)(&root_val);
        begin_tx_once(conn, in_tx);
        let mut insert = conn
            .prepare_cached(
                "INSERT OR IGNORE INTO usage_bridge_bindings (parent_app, parent_session, child_app, child_session) VALUES (?1, ?2, ?3, ?4)",
            )
            .map_err(|e| e.to_string())?;
        for (parent_session, child_session) in pairs {
            insert
                .execute(params![
                    adapter.parent_app,
                    parent_session,
                    adapter.child_app,
                    child_session
                ])
                .map_err(|e| e.to_string())?;
        }
        save_cursor(conn, &key, stamp, 0);
        commit_tx_if_open(conn, in_tx);
        if cursor.is_none() {
            reindex_tools.insert(adapter.parent_tool);
        }
    }
    Ok(reindex_tools)
}

fn hash_field(h: &mut Sha256, bytes: &[u8]) {
    h.update((bytes.len() as u64).to_be_bytes());
    h.update(bytes);
}

fn hash_json(h: &mut Sha256, val: &Value) {
    match val {
        Value::Null => hash_field(h, b"null"),
        Value::Bool(b) => {
            hash_field(h, b"bool");
            hash_field(h, if *b { b"true" } else { b"false" });
        }
        Value::Number(n) => {
            hash_field(h, b"number");
            hash_field(h, n.to_string().as_bytes());
        }
        Value::String(s) => {
            hash_field(h, b"string");
            hash_field(h, s.as_bytes());
        }
        Value::Array(arr) => {
            hash_field(h, b"array");
            h.update((arr.len() as u64).to_be_bytes());
            for item in arr {
                hash_json(h, item);
            }
        }
        Value::Object(map) => {
            hash_field(h, b"object");
            let mut entries: Vec<(&str, &Value)> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            h.update((entries.len() as u64).to_be_bytes());
            for (k, v) in entries {
                hash_field(h, k.as_bytes());
                hash_json(h, v);
            }
        }
    }
}

/// Exact bit-for-bit `pi-session-request-v3` SHA-256 request ID (matches cc-switch).
fn pi_request_identity(
    req_prefix: &str,
    kind: &str,
    entry: &Value,
    session_id: &str,
    line_num: i64,
    model: &str,
    created_at: i64,
    inp: u32,
    out: u32,
    cr: u32,
    cw: u32,
) -> (String, String, bool) {
    let entry_id = nonempty_str(entry.get("id"));
    let req_id = if let Some(eid) = entry_id {
        let mut h = Sha256::new();
        hash_field(&mut h, b"pi-session-request-v3");
        hash_field(&mut h, kind.as_bytes());
        hash_field(&mut h, eid.as_bytes());
        hash_json(&mut h, entry.get("timestamp").unwrap_or(&Value::Null));
        format!("{req_prefix}:{:x}", h.finalize())
    } else {
        let mut h = Sha256::new();
        hash_field(&mut h, b"pi-session-line-v1");
        hash_field(&mut h, req_prefix.as_bytes());
        hash_field(&mut h, session_id.as_bytes());
        hash_field(&mut h, &line_num.to_be_bytes());
        hash_field(&mut h, kind.as_bytes());
        format!("{req_prefix}:{:x}", h.finalize())
    };

    let mut sem = Sha256::new();
    hash_field(&mut sem, b"pi-session-semantic-v1");
    hash_field(&mut sem, kind.as_bytes());
    hash_field(&mut sem, model.as_bytes());
    hash_field(&mut sem, &created_at.to_be_bytes());
    hash_field(&mut sem, &inp.to_be_bytes());
    hash_field(&mut sem, &out.to_be_bytes());
    hash_field(&mut sem, &cr.to_be_bytes());
    hash_field(&mut sem, &cw.to_be_bytes());
    let semantic_id = format!("{req_prefix}_semantic:{:x}", sem.finalize());

    (req_id, semantic_id, entry_id.is_some())
}

#[allow(clippy::too_many_arguments)]
fn ingest_pi_compatible(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    app_type: &str,
    req_prefix: &'static str,
    fallback_provider: &str,
    dedup_ns: &'static str,
    cursor: Option<CursorRow>,
    stamp: FileStamp,
    report: &mut SessionSyncResult,
) -> i64 {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return 0,
    };

    // Determine if we can seek directly to appended bytes.
    // Wait until header on line 1 is parsed, then seek if previous cursor ended cleanly at newline.
    let seek_offset = cursor
        .and_then(|c| c.last_byte_offset)
        .filter(|&b| b > 0 && b < stamp.byte_size)
        .and_then(|b| {
            let mut probe = [0u8; 1];
            if file.seek(SeekFrom::Start((b - 1) as u64)).is_ok()
                && file.read_exact(&mut probe).is_ok()
                && probe[0] == b'\n'
            {
                Some((b as u64, cursor.map(|c| c.last_line_offset).unwrap_or(0)))
            } else {
                None
            }
        });

    let _ = file.seek(SeekFrom::Start(0));
    let mut reader = BufReader::new(file);
    let mut line_num: i64 = 0;
    let mut session_id: Option<String> = None;
    let mut session_ts: Option<i64> = None;
    let mut parent_cutoffs: HashSet<String> = HashSet::new();
    let mut tracked_model: Option<String> = None;
    let mut tracked_provider: Option<String> = None;
    let mut tracked_thinking: Option<String> = None;
    let file_ts = if stamp.mtime_secs > 0 {
        stamp.mtime_secs
    } else {
        Local::now().timestamp()
    };

    let mut buf = String::new();
    let mut skipped_to_tail = false;

    loop {
        buf.clear();
        let n = match reader.read_line(&mut buf) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        line_num += 1;
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };

        if session_id.is_none() {
            if val.get("type").and_then(Value::as_str) != Some("session") {
                return line_num;
            }
            session_id = nonempty_str(val.get("id")).map(str::to_string);
            let Some(ref sid) = session_id else {
                return line_num;
            };
            session_ts = val.get("timestamp").and_then(parse_any_timestamp);
            if let Some(parent_path_str) = nonempty_str(val.get("parentSession")) {
                if let Some(resolved) = resolve_pi_parent(path, parent_path_str) {
                    let cached = pricing.pi_parent_cache.borrow().get(&resolved).cloned();
                    parent_cutoffs = if let Some(hit) = cached {
                        hit
                    } else {
                        let mut computed = HashSet::new();
                        collect_pi_parent_semantics(&resolved, req_prefix, &mut computed);
                        pricing
                            .pi_parent_cache
                            .borrow_mut()
                            .insert(resolved, computed.clone());
                        computed
                    };
                }
            }
            if let Some((offset, prev_lines)) = seek_offset {
                if !skipped_to_tail {
                    skipped_to_tail = true;
                    // Also check header parentSession only; model_change tracking falls back to msg fields on delta
                    if reader.seek(SeekFrom::Start(offset)).is_ok() {
                        line_num = prev_lines.max(1);
                        let _ = sid;
                        continue;
                    }
                }
            }
            continue;
        }

        let etype = val.get("type").and_then(Value::as_str).unwrap_or("");
        if etype == "thinking_level_change" {
            tracked_thinking = normalize_reasoning_effort(
                nonempty_str(val.get("thinkingLevel")).or_else(|| nonempty_str(val.get("effort"))),
            );
            continue;
        }
        if etype == "model_change" {
            if let Some(m) = nonempty_str(val.get("modelId")).or_else(|| nonempty_str(val.get("model"))) {
                tracked_model = Some(m.to_string());
            }
            if let Some(p) = nonempty_str(val.get("provider")) {
                tracked_provider = Some(p.to_string());
            }
            continue;
        }

        let (kind, usage_val, msg_opt) = match etype {
            "message" => {
                let Some(msg) = val.get("message") else {
                    continue;
                };
                match msg.get("role").and_then(Value::as_str) {
                    Some("assistant") => ("assistant", msg.get("usage"), Some(msg)),
                    Some("toolResult") => {
                        let tool_name = msg
                            .get("toolName")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if matches!(tool_name, "task" | "subagent") || msg.get("usage").is_some() {
                            ("tool_result", msg.get("usage"), Some(msg))
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                }
            }
            "compaction" => ("compaction", val.get("usage"), None),
            "branch_summary" => ("branch_summary", val.get("usage"), None),
            _ => continue,
        };

        let Some(usage) = usage_val else {
            continue;
        };

        let inp = get_u32(usage, &["input", "input_tokens"]);
        let out = get_u32(usage, &["output", "output_tokens"]);
        let cr = get_u32(usage, &["cacheRead", "cache_read_input_tokens"]);
        let cw = get_u32(usage, &["cacheWrite", "cache_creation_input_tokens"]);

        let cost_obj = usage.get("cost");
        let exp_total = cost_obj
            .and_then(|c| c.get("total"))
            .and_then(parse_f64)
            .filter(|t| *t > 0.0);
        let cost_in = cost_obj.and_then(|c| c.get("input")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
        let cost_out = cost_obj.and_then(|c| c.get("output")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
        let cost_cr = cost_obj.and_then(|c| c.get("cacheRead")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
        let cost_cw = cost_obj.and_then(|c| c.get("cacheWrite")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
        let sum_cost = cost_in + cost_out + cost_cr + cost_cw;
        let final_cost_total = exp_total.unwrap_or(sum_cost);
        let explicit_cost = if final_cost_total > 0.0 {
            Some(CostBreakdown {
                input: cost_in,
                output: cost_out,
                cache_read: cost_cr,
                cache_creation: cost_cw,
                total: final_cost_total,
                ..CostBreakdown::default()
            })
        } else {
            None
        };

        let stop_reason = msg_opt.and_then(|m| nonempty_str(m.get("stopReason")));
        let (status_code, error_message) = if kind == "assistant" {
            match stop_reason {
                Some("aborted") => (
                    499,
                    Some(
                        msg_opt
                            .and_then(|m| nonempty_str(m.get("errorMessage")))
                            .unwrap_or("Pi request aborted")
                            .chars()
                            .take(4096)
                            .collect(),
                    ),
                ),
                Some("error") => (
                    500,
                    Some(
                        msg_opt
                            .and_then(|m| nonempty_str(m.get("errorMessage")))
                            .unwrap_or("Pi request failed")
                            .chars()
                            .take(4096)
                            .collect(),
                    ),
                ),
                _ => (200, None),
            }
        } else {
            (200, None)
        };

        // Skip zero-usage successful placeholders; retain errored/aborted entries only if usage exists
        if inp == 0 && out == 0 && cr == 0 && cw == 0 && explicit_cost.is_none() && status_code == 200 {
            continue;
        }

        let provider_id = msg_opt
            .and_then(|m| nonempty_str(m.get("provider")))
            .or(tracked_provider.as_deref())
            .unwrap_or(fallback_provider)
            .to_string();
        let requested_model = msg_opt
            .and_then(|m| nonempty_str(m.get("model")))
            .or(tracked_model.as_deref())
            .unwrap_or("unknown")
            .to_string();
        let actual_model = msg_opt
            .and_then(|m| {
                nonempty_str(m.get("responseModel"))
                    .or_else(|| m.get("response").and_then(|r| nonempty_str(r.get("model"))))
            })
            .unwrap_or(&requested_model)
            .to_string();

        let finished_at = val.get("timestamp").and_then(parse_any_timestamp);
        let created_at = finished_at
            .or_else(|| msg_opt.and_then(|m| m.get("timestamp").and_then(parse_any_timestamp)))
            .or(session_ts)
            .unwrap_or(file_ts);

        let sid = session_id.as_deref().unwrap_or("");
        let (request_id, semantic_id, has_entry_id) = pi_request_identity(
            req_prefix, kind, &val, sid, line_num, &actual_model, created_at, inp, out, cr, cw,
        );

        let (_, req_semantic_id, _) = pi_request_identity(
            req_prefix, kind, &val, sid, line_num, &requested_model, created_at, inp, out, cr, cw,
        );
        if parent_cutoffs.contains(&semantic_id)
            || parent_cutoffs.contains(&req_semantic_id)
            || parent_cutoffs.contains(&request_id)
        {
            report.skipped += 1;
            continue;
        }

        let pi_effort = normalize_reasoning_effort(
            msg_opt
                .and_then(|m| {
                    nonempty_str(m.get("thinkingLevel")).or_else(|| nonempty_str(m.get("effort")))
                })
                .or_else(|| nonempty_str(val.get("thinkingLevel"))),
        )
        .or_else(|| tracked_thinking.clone());

        let rec = UsageRecord {
            request_id,
            alternate_request_ids: Vec::new(),
            dedup_namespace: Some(dedup_ns),
            semantic_id: Some(semantic_id),
            has_entry_id,
            provider_id,
            app_type: app_type.to_string(),
            model: actual_model,
            request_model: requested_model,
            fresh_input_tokens: inp,
            output_tokens: out,
            cache_read_tokens: cr,
            cache_creation_tokens: cw,
            cache_creation_1h_tokens: 0,
            explicit_cost,
            status_code,
            error_message,
            session_id: session_id.clone(),
            provider_type: req_prefix,
            data_source: req_prefix,
            is_streaming: true,
            created_at,
            update_if_higher_output: false,
            reasoning_effort: pi_effort,
            service_tier: None,
        };
        let _ = insert_or_update_record(conn, pricing, &rec, report);
        // 不以 provider 名称判断：只识别已在桥接适配器里登记的明确 api 标记
        if kind == "assistant"
            && let Some(msg) = msg_opt
            && let Some(api) = nonempty_str(msg.get("api"))
            && let Some(child_app) = match_bridge_child_app(app_type, api)
            && let Some(start) = msg.get("timestamp").and_then(parse_any_timestamp)
            && finished_at.is_some_and(|end| start > 0 && start <= end)
            && (inp > 0 || out > 0 || cr > 0 || cw > 0)
        {
            let saved = conn
                .prepare_cached(
                    "INSERT OR IGNORE INTO usage_bridge_turns (request_id, parent_app, child_app, started_at) VALUES (?1, ?2, ?3, ?4)",
                )
                .and_then(|mut s| s.execute(params![rec.request_id, app_type, child_app, start]));
            if let Err(e) = saved {
                report.errors.push(format!("记录桥接回合失败: {e}"));
            }
        }
    }

    line_num
}

fn resolve_pi_parent(child: &Path, raw_parent: &str) -> Option<PathBuf> {
    let p = PathBuf::from(raw_parent);
    if p.is_file() {
        return Some(p);
    }
    let fname = p.file_name()?;
    let same_dir = child.parent()?.join(fname);
    if same_dir.is_file() {
        return Some(same_dir);
    }
    None
}

fn collect_pi_parent_semantics(parent: &Path, req_prefix: &str, out: &mut HashSet<String>) {
    let Ok(file) = File::open(parent) else {
        return;
    };
    let reader = BufReader::new(file);
    let mut line_num: i64 = 0;
    let mut session_id = String::new();
    let mut session_ts: Option<i64> = None;
    let mut tracked_model: Option<String> = None;
    for line in reader.lines().map_while(Result::ok) {
        line_num += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let etype = val.get("type").and_then(Value::as_str).unwrap_or("");
        if line_num == 1 && etype == "session" {
            session_id = nonempty_str(val.get("id")).unwrap_or("").to_string();
            session_ts = val.get("timestamp").and_then(parse_any_timestamp);
            continue;
        }
        if etype == "model_change" {
            if let Some(m) = nonempty_str(val.get("modelId")).or_else(|| nonempty_str(val.get("model"))) {
                tracked_model = Some(m.to_string());
            }
            continue;
        }
        let (kind, usage_val, msg_opt) = match etype {
            "message" => {
                let Some(msg) = val.get("message") else {
                    continue;
                };
                match msg.get("role").and_then(Value::as_str) {
                    Some("assistant") => ("assistant", msg.get("usage"), Some(msg)),
                    Some("toolResult") => ("tool_result", msg.get("usage"), Some(msg)),
                    _ => continue,
                }
            }
            "compaction" => ("compaction", val.get("usage"), None),
            "branch_summary" => ("branch_summary", val.get("usage"), None),
            _ => continue,
        };
        let Some(usage) = usage_val else {
            continue;
        };
        let inp = get_u32(usage, &["input", "input_tokens"]);
        let out_t = get_u32(usage, &["output", "output_tokens"]);
        let cr = get_u32(usage, &["cacheRead", "cache_read_input_tokens"]);
        let cw = get_u32(usage, &["cacheWrite", "cache_creation_input_tokens"]);
        let requested_model = msg_opt
            .and_then(|m| nonempty_str(m.get("model")))
            .or(tracked_model.as_deref())
            .unwrap_or("unknown");
        let actual_model = msg_opt
            .and_then(|m| {
                nonempty_str(m.get("responseModel"))
                    .or_else(|| m.get("response").and_then(|r| nonempty_str(r.get("model"))))
            })
            .unwrap_or(requested_model);
        let ts = val
            .get("timestamp")
            .and_then(parse_any_timestamp)
            .or_else(|| msg_opt.and_then(|m| m.get("timestamp").and_then(parse_any_timestamp)))
            .or(session_ts)
            .unwrap_or(0);
        let (rid, sid_hash, _) = pi_request_identity(
            req_prefix, kind, &val, &session_id, line_num, actual_model, ts, inp, out_t, cr, cw,
        );
        out.insert(rid);
        out.insert(sid_hash);
        if requested_model != actual_model {
            let (_, req_sid_hash, _) = pi_request_identity(
                req_prefix, kind, &val, &session_id, line_num, requested_model, ts, inp, out_t, cr, cw,
            );
            out.insert(req_sid_hash);
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Claude Code & Claude Desktop
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn ingest_claude_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    app_type: &str,
    req_prefix: &str,
    alt_prefix: Option<&str>,
    provider_id: &str,
    data_source: &'static str,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let reader = BufReader::new(file);

    struct AggMsg {
        key: String,
        alt_key: Option<String>,
        model: String,
        session_id: Option<String>,
        inp: u32,
        out: u32,
        cr: u32,
        cc: u32,
        cc_1h: u32,
        created_at: i64,
        has_stop_reason: bool,
        reasoning_effort: Option<String>,
    }

    let mut order: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, AggMsg> = HashMap::new();
    let mut line_num: i64 = 0;

    for line in reader.lines().map_while(Result::ok) {
        line_num += 1;
        if !line.contains("\"assistant\"") || !line.contains("\"usage\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if val.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        if val.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(msg) = val.get("message") else {
            continue;
        };
        let model = nonempty_str(msg.get("model")).unwrap_or("");
        if model.is_empty() || model == "<synthetic>" {
            continue;
        }
        let Some(usage) = msg.get("usage") else {
            continue;
        };

        let inp = get_u32(usage, &["input_tokens"]);
        let out = get_u32(usage, &["output_tokens"]);
        let cr = get_u32(usage, &["cache_read_input_tokens"]);
        let cc = get_u32(usage, &["cache_creation_input_tokens"]);
        let cc_1h = usage
            .get("cache_creation")
            .and_then(|c| c.get("ephemeral_1h_input_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;

        if inp == 0 && out == 0 && cr == 0 && cc == 0 {
            continue;
        }

        let raw_msg_id = nonempty_str(msg.get("id"));
        let key = if let Some(mid) = raw_msg_id {
            format!("{req_prefix}:{mid}")
        } else {
            format!("{req_prefix}:{}", sha256_str(line.as_bytes()))
        };
        let alt_key = raw_msg_id.and_then(|mid| alt_prefix.map(|ap| format!("{ap}:{mid}")));

        let session_id = nonempty_str(val.get("sessionId")).map(str::to_string);
        let created_at = val
            .get("timestamp")
            .and_then(parse_any_timestamp)
            .unwrap_or_else(|| Local::now().timestamp());
        let has_stop = msg.get("stop_reason").is_some_and(|v| !v.is_null());

        let claude_effort = normalize_reasoning_effort(
            nonempty_str(val.get("effort"))
                .or_else(|| nonempty_str(val.get("perTurnEffort")))
                .or_else(|| nonempty_str(msg.get("effort"))),
        );

        if let Some(existing) = by_key.get_mut(&key) {
            // Prefer final chunk (`stop_reason` set) or strictly higher `output_tokens`
            let replace = (!existing.has_stop_reason && has_stop)
                || (has_stop == existing.has_stop_reason && out >= existing.out);
            if replace {
                existing.inp = inp;
                existing.out = out;
                existing.cr = cr;
                existing.cc = cc;
                existing.cc_1h = cc_1h;
                existing.model = model.to_string();
                existing.has_stop_reason = has_stop;
                existing.created_at = created_at;
                if existing.session_id.is_none() {
                    existing.session_id = session_id;
                }
                if existing.reasoning_effort.is_none() {
                    existing.reasoning_effort = claude_effort;
                }
            }
        } else {
            order.push(key.clone());
            by_key.insert(
                key.clone(),
                AggMsg {
                    key,
                    alt_key,
                    model: model.to_string(),
                    session_id,
                    inp,
                    out,
                    cr,
                    cc,
                    cc_1h,
                    created_at,
                    has_stop_reason: has_stop,
                    reasoning_effort: claude_effort,
                },
            );
        }
    }

    for k in order {
        let Some(m) = by_key.remove(&k) else {
            continue;
        };
        let rec = UsageRecord {
            request_id: m.key,
            alternate_request_ids: m.alt_key.into_iter().collect(),
            dedup_namespace: None,
            semantic_id: None,
            has_entry_id: true,
            provider_id: provider_id.to_string(),
            app_type: app_type.to_string(),
            model: m.model.clone(),
            request_model: m.model,
            fresh_input_tokens: m.inp,
            output_tokens: m.out,
            cache_read_tokens: m.cr,
            cache_creation_tokens: m.cc,
            cache_creation_1h_tokens: m.cc_1h,
            explicit_cost: None,
            status_code: 200,
            error_message: None,
            session_id: m.session_id,
            provider_type: data_source,
            data_source,
            is_streaming: true,
            created_at: m.created_at,
            update_if_higher_output: true,
            reasoning_effort: m.reasoning_effort,
            service_tier: None,
        };
        let _ = insert_or_update_record(conn, pricing, &rec, report);
    }

    line_num
}

fn claude_desktop_roots(paths: &Paths) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.push(paths.tool_root(ToolId::ClaudeDesktop));
    if crate::paths::home_dir().as_deref() == Some(paths.home.as_path()) {
        for var in ["LOCALAPPDATA", "APPDATA"] {
            if let Ok(dir) = std::env::var(var)
                && !dir.trim().is_empty()
            {
                let p = PathBuf::from(dir).join("Claude");
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let p = paths
            .home
            .join("Library")
            .join("Application Support")
            .join("Claude");
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    let cfg = paths.home.join(".config").join("Claude");
    if !roots.contains(&cfg) {
        roots.push(cfg);
    }
    roots
}

/// Claude Desktop `audit.jsonl` contains SDK `type == "result"` aggregates for a turn.
/// Only emit records when `.claude/projects/**/*.jsonl` in the same folder does not already
/// hold transcript usage for that session ID, avoiding double-counting.
fn ingest_claude_desktop_audit_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let root = path.parent().unwrap_or(Path::new("."));
    let mut covered_sessions: HashSet<String> = HashSet::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT DISTINCT session_id FROM proxy_request_logs
         WHERE session_id IS NOT NULL
           AND data_source IN ('session_log', 'claude_desktop_session')",
    ) && let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0))
    {
        for sid in rows.flatten() {
            covered_sessions.insert(sid);
        }
    }
    for proj_dir in [root.join(".claude").join("projects"), root.join("projects")] {
        for tpath in collect_files(&proj_dir, &["jsonl"], &["tool-results", "memory"], false) {
            let Ok(tfile) = File::open(&tpath) else {
                continue;
            };
            for line in BufReader::new(tfile).lines().map_while(Result::ok) {
                if !line.contains("\"assistant\"") || !line.contains("\"usage\"") {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(&line) {
                    if let Some(sid) = nonempty_str(val.get("sessionId")) {
                        covered_sessions.insert(sid.to_string());
                    }
                }
            }
        }
    }

    let fallback_sid = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("claude_desktop")
        .to_string();
    let mut session_id = fallback_sid;
    let mut line_num: i64 = 0;

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        line_num += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.contains("\"result\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(sid) = nonempty_str(val.get("session_id")).or_else(|| nonempty_str(val.get("sessionId"))) {
            session_id = sid.to_string();
        }
        if val.get("type").and_then(Value::as_str) != Some("result") {
            continue;
        }
        if covered_sessions.contains(&session_id) {
            continue;
        }
        let Some(usage) = val.get("usage") else {
            continue;
        };
        let inp = get_u32(usage, &["input_tokens"]);
        let out = get_u32(usage, &["output_tokens"]);
        let cr = get_u32(usage, &["cache_read_input_tokens"]);
        let cc = get_u32(usage, &["cache_creation_input_tokens"]);
        let cc_1h = usage
            .get("cache_creation")
            .and_then(|c| c.get("ephemeral_1h_input_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        if inp == 0 && out == 0 && cr == 0 && cc == 0 {
            continue;
        }
        let created_at = val
            .get("timestamp")
            .and_then(parse_any_timestamp)
            .unwrap_or_else(|| Local::now().timestamp());
        let eid = nonempty_str(val.get("uuid"))
            .or_else(|| nonempty_str(val.get("id")))
            .map(str::to_string)
            .unwrap_or_else(|| sha256_str(trimmed.as_bytes()));
        let total_cost = val.get("total_cost_usd").and_then(parse_f64).filter(|c| *c > 0.0);

        if let Some(model_map) = val.get("modelUsage").and_then(Value::as_object)
            && model_map.len() > 1
        {
            let detailed_entries: Vec<(&String, &Value)> = model_map
                .iter()
                .filter(|(_, mu)| {
                    mu.get("inputTokens").is_some()
                        || mu.get("outputTokens").is_some()
                        || mu.get("cacheReadInputTokens").is_some()
                        || mu.get("cacheCreationInputTokens").is_some()
                })
                .collect();
            if detailed_entries.len() == model_map.len() {
                for (model_name, mu) in detailed_entries {
                    let m_inp = get_u32(mu, &["inputTokens", "input_tokens"]);
                    let m_out = get_u32(mu, &["outputTokens", "output_tokens"]);
                    let m_cr = get_u32(mu, &["cacheReadInputTokens", "cache_read_input_tokens"]);
                    let m_cc = get_u32(mu, &["cacheCreationInputTokens", "cache_creation_input_tokens"]);
                    let m_cost = mu
                        .get("costUSD")
                        .or_else(|| mu.get("cost_usd"))
                        .and_then(parse_f64)
                        .filter(|c| *c > 0.0);
                    if m_inp == 0 && m_out == 0 && m_cr == 0 && m_cc == 0 && m_cost.is_none() {
                        continue;
                    }
                    let rec = UsageRecord {
                        request_id: format!("claude_desktop:{eid}:{model_name}"),
                        alternate_request_ids: Vec::new(),
                        dedup_namespace: None,
                        semantic_id: None,
                        has_entry_id: true,
                        provider_id: "_claude_desktop_session".to_string(),
                        app_type: "claude_desktop".to_string(),
                        model: model_name.clone(),
                        request_model: model_name.clone(),
                        fresh_input_tokens: m_inp,
                        output_tokens: m_out,
                        cache_read_tokens: m_cr,
                        cache_creation_tokens: m_cc,
                        cache_creation_1h_tokens: 0,
                        explicit_cost: m_cost.map(|total| CostBreakdown {
                            total,
                            ..CostBreakdown::default()
                        }),
                        status_code: 200,
                        error_message: None,
                        session_id: Some(session_id.clone()),
                        provider_type: "claude_desktop_session",
                        data_source: "claude_desktop_session",
                        is_streaming: false,
                        created_at,
                        update_if_higher_output: false,
                        reasoning_effort: None,
                        service_tier: None,
                    };
                    let _ = insert_or_update_record(conn, pricing, &rec, report);
                }
                continue;
            }
        }

        let model = val
            .get("modelUsage")
            .and_then(Value::as_object)
            .and_then(|m| {
                if m.len() == 1 {
                    m.keys().next().cloned()
                } else {
                    nonempty_str(val.get("model"))
                        .map(str::to_string)
                        .or_else(|| m.keys().next().cloned())
                }
            })
            .or_else(|| nonempty_str(val.get("model")).map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string());
        let rec = UsageRecord {
            request_id: format!("claude_desktop:{eid}"),
            alternate_request_ids: Vec::new(),
            dedup_namespace: None,
            semantic_id: None,
            has_entry_id: true,
            provider_id: "_claude_desktop_session".to_string(),
            app_type: "claude_desktop".to_string(),
            model: model.clone(),
            request_model: model,
            fresh_input_tokens: inp,
            output_tokens: out,
            cache_read_tokens: cr,
            cache_creation_tokens: cc,
            cache_creation_1h_tokens: cc_1h,
            explicit_cost: total_cost.map(|total| CostBreakdown {
                total,
                ..CostBreakdown::default()
            }),
            status_code: 200,
            error_message: None,
            session_id: Some(session_id.clone()),
            provider_type: "claude_desktop_session",
            data_source: "claude_desktop_session",
            is_streaming: false,
            created_at,
            update_if_higher_output: false,
            reasoning_effort: None,
            service_tier: None,
        };
        let _ = insert_or_update_record(conn, pricing, &rec, report);
    }
    line_num
}

// ---------------------------------------------------------------------------
// 3. Codex
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CodexSnap {
    input: u32,
    cached_input: u32,
    cache_write_input: u32,
    output: u32,
    reasoning_output: u32,
}

impl CodexSnap {
    fn from_value(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        if ![
            "input_tokens",
            "prompt_tokens",
            "cached_input_tokens",
            "cache_read_input_tokens",
            "cache_write_input_tokens",
            "output_tokens",
            "completion_tokens",
            "reasoning_output_tokens",
        ]
        .iter()
        .any(|k| obj.contains_key(*k))
        {
            return None;
        }
        Some(Self {
            input: get_u32(v, &["input_tokens", "prompt_tokens"]),
            cached_input: get_u32(v, &["cached_input_tokens", "cache_read_input_tokens"]),
            cache_write_input: get_u32(v, &["cache_write_input_tokens"]),
            output: get_u32(v, &["output_tokens", "completion_tokens"]),
            reasoning_output: get_u32(v, &["reasoning_output_tokens"]),
        })
    }

    fn sub_sat(self, prev: Self) -> Self {
        Self {
            input: self.input.saturating_sub(prev.input),
            cached_input: self.cached_input.saturating_sub(prev.cached_input),
            cache_write_input: self.cache_write_input.saturating_sub(prev.cache_write_input),
            output: self.output.saturating_sub(prev.output),
            reasoning_output: self.reasoning_output.saturating_sub(prev.reasoning_output),
        }
    }

    fn is_zero(self) -> bool {
        self.input == 0
            && self.cached_input == 0
            && self.cache_write_input == 0
            && self.output == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CodexTokenSig {
    total: Option<CodexSnap>,
    last: Option<CodexSnap>,
}

struct CodexTokenEvent {
    event_index: u32,
    delta: CodexSnap,
    sig: CodexTokenSig,
    model: String,
    reasoning_effort: Option<String>,
    service_tier: Option<String>,
    created_at: i64,
}

fn build_codex_rollout_index(files: &[PathBuf]) -> HashMap<String, Vec<PathBuf>> {
    let mut index: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for f in files {
        if let Some(uuid) = extract_trailing_uuid(f) {
            index.entry(uuid).or_default().push(f.clone());
        }
    }
    index
}

fn extract_trailing_uuid(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    // Codex names rollouts `rollout-2026-02-02T10-00-00-<uuid>.jsonl` (36-char UUID)
    if stem.len() >= 36 {
        let candidate = &stem[stem.len() - 36..];
        let parts: Vec<&str> = candidate.split('-').collect();
        if parts.len() == 5
            && parts[0].len() == 8
            && parts[1].len() == 4
            && parts[2].len() == 4
            && parts[3].len() == 4
            && parts[4].len() == 12
            && candidate.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        {
            return Some(candidate.to_ascii_lowercase());
        }
    }
    None
}

fn ingest_codex_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    rollout_index: &HashMap<String, Vec<PathBuf>>,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let reader = BufReader::new(file);

    let mut current_model = "unknown".to_string();
    let mut current_effort: Option<String> = None;
    let mut current_tier: Option<String> = None;
    let mut session_id: Option<String> = None;
    let mut forked_from_id: Option<String> = None;
    let mut root_ts: Option<i64> = None;
    let mut prev_total_by_source: HashMap<String, CodexSnap> = HashMap::new();
    let mut last_sig_by_source: HashMap<String, CodexTokenSig> = HashMap::new();
    let mut events: Vec<CodexTokenEvent> = Vec::new();
    let mut fallback_records: Vec<UsageRecord> = Vec::new();
    let mut line_num: i64 = 0;

    for line in reader.lines().map_while(Result::ok) {
        line_num += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let entry_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        let created_at = val
            .get("timestamp")
            .and_then(parse_any_timestamp)
            .or_else(|| val.get("created_at").and_then(parse_any_timestamp))
            .unwrap_or_else(|| Local::now().timestamp());

        if entry_type == "session_meta" {
            if let Some(payload) = val.get("payload") {
                if session_id.is_none() {
                    session_id = nonempty_str(payload.get("id")).map(str::to_string);
                    forked_from_id = nonempty_str(payload.get("forked_from_id"))
                        .or_else(|| {
                            nonempty_str(
                                payload.pointer("/source/subagent/thread_spawn/parent_thread_id"),
                            )
                        })
                        .map(|s| s.to_ascii_lowercase());
                    root_ts = val
                        .get("timestamp")
                        .and_then(parse_any_timestamp)
                        .or_else(|| payload.get("timestamp").and_then(parse_any_timestamp));
                }
            }
            continue;
        }

        if entry_type == "turn_context" {
            if let Some(p) = val.get("payload") {
                if let Some(m) = nonempty_str(p.get("model")).or_else(|| nonempty_str(p.pointer("/info/model"))) {
                    current_model = m.to_string();
                }
                if let Some(eff) = normalize_reasoning_effort(
                    nonempty_str(p.get("effort"))
                        .or_else(|| nonempty_str(p.get("reasoning_effort")))
                        .or_else(|| nonempty_str(p.pointer("/reasoning/effort"))),
                ) {
                    current_effort = Some(eff);
                }
                if let Some(tier) = normalize_service_tier(
                    nonempty_str(p.get("service_tier"))
                        .or_else(|| nonempty_str(p.pointer("/info/service_tier"))),
                ) {
                    current_tier = Some(tier);
                }
            }
            continue;
        }

        if entry_type == "event_msg" {
            if let Some(payload) = val.get("payload") {
                if let Some(m) = nonempty_str(payload.get("model")) {
                    current_model = m.to_string();
                }
                if payload.get("type").and_then(Value::as_str) == Some("token_count") {
                    if let Some(info) = payload.get("info").filter(|i| !i.is_null()) {
                        if let Some(m) = nonempty_str(info.get("model"))
                            .or_else(|| nonempty_str(info.get("model_name")))
                        {
                            current_model = m.to_string();
                        }
                        let total_opt = info
                            .get("total_token_usage")
                            .and_then(CodexSnap::from_value);
                        let last_opt = info
                            .get("last_token_usage")
                            .and_then(CodexSnap::from_value);

                        if total_opt.is_none() && last_opt.is_none() {
                            continue;
                        }
                        let source_key = payload
                            .pointer("/rate_limits/limit_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let sig = CodexTokenSig {
                            total: total_opt,
                            last: last_opt,
                        };
                        if last_sig_by_source.get(&source_key) == Some(&sig) {
                            continue;
                        }
                        last_sig_by_source.insert(source_key.clone(), sig);

                        let prev_total = prev_total_by_source.get(&source_key).copied();
                        let delta = match (total_opt, last_opt) {
                            // Prefer exact `last_token_usage` whenever available (cc-switch parity).
                            (Some(tot), Some(last)) => {
                                prev_total_by_source.insert(source_key, tot);
                                if !last.is_zero() {
                                    last
                                } else if let Some(prev) = prev_total
                                    && tot.input >= prev.input
                                    && tot.output >= prev.output
                                {
                                    tot.sub_sat(prev)
                                } else {
                                    last
                                }
                            }
                            (Some(tot), None) => {
                                prev_total_by_source.insert(source_key, tot);
                                match prev_total {
                                    Some(prev)
                                        if tot.input >= prev.input
                                            && tot.output >= prev.output =>
                                    {
                                        tot.sub_sat(prev)
                                    }
                                    _ => tot,
                                }
                            }
                            (None, Some(last)) => last,
                            (None, None) => continue,
                        };

                        if delta.is_zero() {
                            continue;
                        }
                        let event_index = (events.len() + 1) as u32;
                        events.push(CodexTokenEvent {
                            event_index,
                            delta,
                            sig,
                            model: current_model.clone(),
                            reasoning_effort: current_effort.clone(),
                            service_tier: current_tier.clone(),
                            created_at,
                        });
                    }
                }
            }
            continue;
        }

        // Fallback generic OpenAI-style usage JSON line
        if let Some(usage) = val.get("usage") {
            let raw_inp = get_u32(usage, &["prompt_tokens", "input_tokens"]);
            let out = get_u32(usage, &["completion_tokens", "output_tokens"]);
            let cr = usage
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(Value::as_u64)
                .map(|n| n.min(u32::MAX as u64) as u32)
                .unwrap_or_else(|| get_u32(usage, &["cached_input_tokens"]));
            if raw_inp == 0 && out == 0 && cr == 0 {
                continue;
            }
            let fresh_inp = raw_inp.saturating_sub(cr);
            let model = nonempty_str(val.get("model"))
                .unwrap_or(&current_model)
                .to_string();
            fallback_records.push(UsageRecord {
                request_id: format!("codex_session:{}", sha256_str(line.as_bytes())),
                alternate_request_ids: Vec::new(),
                dedup_namespace: None,
                semantic_id: None,
                has_entry_id: false,
                provider_id: "_codex_session".to_string(),
                app_type: "codex".to_string(),
                model: model.clone(),
                request_model: model,
                fresh_input_tokens: fresh_inp,
                output_tokens: out,
                cache_read_tokens: cr,
                cache_creation_tokens: 0,
                cache_creation_1h_tokens: 0,
                explicit_cost: None,
                status_code: 200,
                error_message: None,
                session_id: session_id.clone(),
                provider_type: "codex_session",
                data_source: "codex_session",
                is_streaming: true,
                created_at,
                update_if_higher_output: false,
                reasoning_effort: None,
                service_tier: None,
            });
        }
    }

    if events.is_empty() {
        for rec in fallback_records {
            let _ = insert_or_update_record(conn, pricing, &rec, report);
        }
        return line_num;
    }

    // Determine thread ID matching cc-switch (`codex_session:thread-v1:<root_thread_id>:<idx>`)
    let root_thread_id = extract_trailing_uuid(path)
        .or_else(|| session_id.as_deref().map(|s| s.to_ascii_lowercase()))
        .unwrap_or_else(|| sha256_str(path.to_string_lossy().as_bytes()));

    // Fork replay exclusion: skip leading prefix copied from parent rollout before fork cutoff
    let replay_prefix = if let (Some(parent_id), Some(cutoff)) = (forked_from_id.as_deref(), root_ts) {
        if let Some(parent_candidates) = rollout_index.get(parent_id) {
            if let Some(parent_path) = parent_candidates.first() {
                let timeline = {
                    let cached = pricing.codex_parent_cache.borrow().get(parent_path).cloned();
                    if let Some(hit) = cached {
                        hit
                    } else {
                        let parsed = collect_codex_parent_timeline(parent_path);
                        pricing
                            .codex_parent_cache
                            .borrow_mut()
                            .insert(parent_path.clone(), parsed.clone());
                        parsed
                    }
                };
                let parent_sigs: Vec<CodexTokenSig> = timeline
                    .into_iter()
                    .filter(|(ts, _)| *ts <= cutoff)
                    .map(|(_, sig)| sig)
                    .collect();
                matching_codex_replay_prefix(&events, &parent_sigs)
            } else {
                0
            }
        } else {
            0
        }
    } else {
        0
    };

    for (idx, ev) in events.into_iter().enumerate() {
        if idx < replay_prefix {
            report.skipped += 1;
            continue;
        }
        // Codex's `input_tokens` includes `cached_input_tokens` + `cache_write_input_tokens`
        let cached = ev.delta.cached_input.min(ev.delta.input);
        let cache_write = ev
            .delta
            .cache_write_input
            .min(ev.delta.input.saturating_sub(cached));
        let fresh_input = ev
            .delta
            .input
            .saturating_sub(cached)
            .saturating_sub(cache_write);

        let rec = UsageRecord {
            request_id: format!(
                "codex_session:thread-v1:{}:{}",
                root_thread_id, ev.event_index
            ),
            alternate_request_ids: Vec::new(),
            dedup_namespace: None,
            semantic_id: None,
            has_entry_id: true,
            provider_id: "_codex_session".to_string(),
            app_type: "codex".to_string(),
            model: ev.model.clone(),
            request_model: ev.model,
            fresh_input_tokens: fresh_input,
            output_tokens: ev.delta.output,
            cache_read_tokens: cached,
            cache_creation_tokens: cache_write,
            cache_creation_1h_tokens: 0,
            explicit_cost: None,
            status_code: 200,
            error_message: None,
            session_id: session_id.clone().or_else(|| Some(root_thread_id.clone())),
            provider_type: "codex_session",
            data_source: "codex_session",
            is_streaming: true,
            created_at: ev.created_at,
            update_if_higher_output: false,
            reasoning_effort: ev.reasoning_effort,
            service_tier: ev.service_tier,
        };
        let _ = insert_or_update_record(conn, pricing, &rec, report);
    }

    line_num
}

fn collect_codex_parent_timeline(parent_path: &Path) -> Vec<(i64, CodexTokenSig)> {
    let Ok(file) = File::open(parent_path) else {
        return Vec::new();
    };
    let mut sigs = Vec::new();
    let mut last_sig: Option<CodexTokenSig> = None;
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(ts) = val.get("timestamp").and_then(parse_any_timestamp) else {
            continue;
        };
        if val.get("type").and_then(Value::as_str) != Some("event_msg") {
            continue;
        }
        let Some(payload) = val.get("payload") else {
            continue;
        };
        if payload.get("type").and_then(Value::as_str) != Some("token_count") {
            continue;
        }
        let Some(info) = payload.get("info").filter(|i| !i.is_null()) else {
            continue;
        };
        let sig = CodexTokenSig {
            total: info.get("total_token_usage").and_then(CodexSnap::from_value),
            last: info.get("last_token_usage").and_then(CodexSnap::from_value),
        };
        if sig.total.is_none() && sig.last.is_none() {
            continue;
        }
        if last_sig == Some(sig) {
            continue;
        }
        last_sig = Some(sig);
        sigs.push((ts, sig));
    }
    sigs
}

fn matching_codex_replay_prefix(child: &[CodexTokenEvent], parent: &[CodexTokenSig]) -> usize {
    let mut offset = 0usize;
    let mut matched = 0usize;
    for ev in child {
        let Some(pos) = parent[offset..].iter().position(|s| *s == ev.sig) else {
            break;
        };
        offset += pos + 1;
        matched += 1;
    }
    matched
}

// ---------------------------------------------------------------------------
// 4. Antigravity (`agy`)
// ---------------------------------------------------------------------------

fn read_default_agy_model(home: &Path) -> String {
    for sub in ["antigravity-cli", "antigravity-ide", "antigravity"] {
        let settings_path = home.join(".gemini").join(sub).join("settings.json");
        if let Ok(content) = fs::read_to_string(&settings_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                if let Some(m) = nonempty_str(val.get("model")) {
                    return m.to_string();
                }
            }
        }
    }
    "Gemini 4 Argon (Medium)".to_string()
}

fn normalize_agy_model_slug(display_model: &str) -> String {
    display_model
        .trim()
        .to_ascii_lowercase()
        .replace(['(', ')'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

fn is_agy_orchestrator(model: &str) -> bool {
    matches!(
        normalize_agy_model_slug(model).as_str(),
        "orchestrator-carbon"
            | "gemini-pro-orchestrator"
            | "orchestrator-argon"
            | "gemini-pro-orchestrator-argon"
    )
}

fn agy_model_from_settings_change(content: &str) -> Option<String> {
    let start = content.find("Model Selection")?;
    let rest = &content[start..];
    let to_pos = rest.find(" to ")? + 4;
    let tail = &rest[to_pos..];
    // Preserve decimal model names (e.g. `Gemini 3.8 Flash`); only stop at `. `, `\n`, or backtick.
    let end = tail
        .find(". ")
        .or_else(|| tail.find('\n'))
        .or_else(|| tail.find('`'))
        .unwrap_or(tail.len());
    let model = tail[..end].trim().trim_matches('.').trim();
    if model.is_empty() || model.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(model.to_string())
    }
}

fn agy_native_db_path(transcript: &Path) -> Option<PathBuf> {
    // brain/<id>/.system_generated/logs/transcript*.jsonl -> conversations/<id>.db
    let session_dir = transcript.parent()?.parent()?.parent()?;
    let brain_dir = session_dir.parent()?;
    if brain_dir.file_name().and_then(|n| n.to_str()) != Some("brain") {
        return None;
    }
    let root = brain_dir.parent()?;
    let id = session_dir.file_name()?;
    let db = root.join("conversations").join(id).with_extension("db");
    db.is_file().then_some(db)
}

struct AgyNativeModelLookup {
    transcript_path: PathBuf,
    conn: Option<Option<Connection>>,
    has_step_type_col: bool,
    gen_cache: HashMap<u64, Option<String>>,
    step_cache: HashMap<u64, Option<String>>,
}

impl AgyNativeModelLookup {
    fn new(transcript_path: &Path) -> Self {
        Self {
            transcript_path: transcript_path.to_path_buf(),
            conn: None,
            has_step_type_col: false,
            gen_cache: HashMap::new(),
            step_cache: HashMap::new(),
        }
    }

    fn ensure_conn(&mut self) -> Option<&Connection> {
        if self.conn.is_none() {
            let opened = agy_native_db_path(&self.transcript_path)
                .and_then(|db_path| open_readonly_sqlite(&db_path).ok());
            if let Some(ref c) = opened {
                self.has_step_type_col = c
                    .prepare("SELECT 1 FROM steps WHERE step_type = 15 LIMIT 0")
                    .is_ok();
            }
            self.conn = Some(opened);
        }
        self.conn.as_ref().and_then(|opt| opt.as_ref())
    }

    fn lookup_gen_model(&mut self, gen_idx: u64) -> Option<String> {
        if let Some(cached) = self.gen_cache.get(&gen_idx) {
            return cached.clone();
        }
        let data_opt: Option<Vec<u8>> = {
            let Some(agy_conn) = self.ensure_conn() else {
                self.gen_cache.insert(gen_idx, None);
                return None;
            };
            agy_conn
                .query_row(
                    "SELECT data FROM gen_metadata WHERE idx = ?1",
                    [gen_idx as i64],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten()
        };
        let mut resolved = None;
        if let Some(data) = data_opt {
            for top in agy_parse_proto_fields(&data) {
                if top.number != 1 {
                    continue;
                }
                let Some(resp_bytes) = top.bytes else { continue };
                let mut field19: Option<String> = None;
                let mut field21: Option<String> = None;
                for sub in agy_parse_proto_fields(&resp_bytes) {
                    match sub.number {
                        19 => {
                            if let Some(b) = sub.bytes
                                && let Ok(s) = String::from_utf8(b)
                            {
                                let t = s.trim();
                                if !t.is_empty()
                                    && t.chars().all(|c| c.is_ascii_graphic() || c == ' ')
                                {
                                    field19 = Some(t.to_string());
                                }
                            }
                        }
                        21 => {
                            if let Some(b) = sub.bytes
                                && let Ok(s) = String::from_utf8(b)
                            {
                                let t = s.trim();
                                if !t.is_empty()
                                    && t.chars().all(|c| c.is_ascii_graphic() || c == ' ')
                                {
                                    field21 = Some(t.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let orch_mapped = match field19.as_deref() {
                    Some("gemini-pro-orchestrator") => Some("gemini-4-carbon"),
                    Some("gemini-pro-orchestrator-argon") => Some("gemini-4-argon"),
                    Some("gemini-flash-worker-agy") => Some("gemini-4-hydrogen"),
                    _ => None,
                };
                let tiered = field21.filter(|m| {
                    let slug = normalize_agy_model_slug(m);
                    !(orch_mapped.is_some()
                        && (is_agy_orchestrator(&slug)
                            || matches!(slug.as_str(), "gemini-flash" | "gemini-flash-worker-agy")))
                });
                let picked = [tiered, orch_mapped.map(str::to_string), field19]
                    .into_iter()
                    .flatten()
                    .find(|m| !m.trim().is_empty() && !m.eq_ignore_ascii_case("unknown"));
                if let Some(m) = picked {
                    resolved = Some(m);
                    break;
                }
            }
        }
        self.gen_cache.insert(gen_idx, resolved.clone());
        resolved
    }

    fn lookup_step(&mut self, step_idx: u64) -> Option<String> {
        if step_idx == 0 {
            return None;
        }
        if let Some(cached) = self.step_cache.get(&step_idx) {
            return cached.clone();
        }
        let meta_opt: Option<Vec<u8>> = {
            let has_type = {
                if self.ensure_conn().is_none() {
                    self.step_cache.insert(step_idx, None);
                    return None;
                }
                self.has_step_type_col
            };
            let agy_conn = self.ensure_conn()?;
            let sql = if has_type {
                "SELECT metadata FROM steps WHERE idx = ?1 AND step_type = 15"
            } else {
                "SELECT metadata FROM steps WHERE idx = ?1"
            };
            agy_conn
                .query_row(sql, [step_idx as i64], |r| r.get(0))
                .optional()
                .ok()
                .flatten()
        };
        let mut resolved = None;
        if let Some(meta) = meta_opt {
            for top in agy_parse_proto_fields(&meta) {
                if top.number != 20 {
                    continue;
                }
                let Some(gen_ref_bytes) = top.bytes else { continue };
                // Proto3 omits field 3 when generation index is 0.
                let mut gen_idx = 0u64;
                for f in agy_parse_proto_fields(&gen_ref_bytes) {
                    if f.number == 3
                        && let Some(v) = f.varint
                    {
                        gen_idx = v;
                    }
                }
                if let Some(model) = self.lookup_gen_model(gen_idx) {
                    resolved = Some(model);
                    break;
                }
            }
        }
        self.step_cache.insert(step_idx, resolved.clone());
        resolved
    }
}

fn ingest_antigravity_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    cursor: Option<CursorRow>,
    default_display_model: &str,
    report: &mut SessionSyncResult,
) -> (i64, u64, Option<i64>) {
    let Ok(mut file) = File::open(path) else {
        return (0, 0, None);
    };
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let cid = path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let mut start_offset: u64 = 0;
    let mut line_num: i64 = 0;
    let mut current_request_model: Option<String> = None;

    if let Some(c) = cursor
        && let (Some(saved_off), Some(saved_fp)) = (c.last_byte_offset, c.last_tail_fingerprint)
        && saved_off > 0
        && (saved_off as u64) <= file_len
        && compute_tail_fingerprint(&mut file, saved_off as u64) == Some(saved_fp)
    {
        start_offset = saved_off as u64;
        line_num = c.last_line_offset;
        current_request_model = conn
            .query_row(
                "SELECT request_model FROM proxy_request_logs
                 WHERE app_type = 'agy' AND data_source = 'agy_session' AND session_id = ?1
                 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                [&cid],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .filter(|m| {
                let t = m.trim();
                !t.is_empty() && !t.eq_ignore_ascii_case("unknown")
            });
    }

    if file.seek(SeekFrom::Start(start_offset)).is_err() {
        return (0, 0, None);
    }

    let mut native_lookup = AgyNativeModelLookup::new(path);
    let mut consumed_bytes = start_offset;
    let mut reader = BufReader::new(file);
    let mut buf = Vec::new();

    loop {
        buf.clear();
        let Ok(n) = reader.read_until(b'\n', &mut buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        let has_newline = buf.ends_with(b"\n");
        let lossy = String::from_utf8_lossy(&buf);
        let line = lossy.trim_end_matches(['\r', '\n']);
        if !has_newline && !line.trim().is_empty() && serde_json::from_str::<Value>(line).is_err() {
            // Trailing line is mid-write (incomplete JSON without newline); retry next sync.
            break;
        }
        consumed_bytes = consumed_bytes.saturating_add(n as u64);
        line_num += 1;
        if line.is_empty() {
            continue;
        }
        let has_model_change = line.contains("Model Selection");
        let has_tokens = line.contains("\"input_tokens\"") || line.contains("\"output_tokens\"");
        if !has_model_change && !has_tokens {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        if has_model_change && matches!(ev_type, "USER_INPUT" | "SYSTEM_MESSAGE") {
            if let Some(content) = val.get("content").and_then(Value::as_str)
                && (content.contains("changed setting `Model Selection`")
                    || content.contains("<USER_SETTINGS_CHANGE>"))
                && let Some(new_model) = agy_model_from_settings_change(content)
            {
                current_request_model = Some(new_model);
            }
        }
        if has_tokens {
            let inp = get_u32(&val, &["input_tokens"]);
            let out = get_u32(&val, &["output_tokens"]);
            let cr = get_u32(&val, &["cache_read_tokens"]);
            let cc = get_u32(&val, &["cache_creation_tokens"]);
            if inp == 0 && out == 0 && cr == 0 && cc == 0 {
                continue;
            }
            let step_idx = val.get("step_index").and_then(Value::as_u64).unwrap_or(0);
            let req_id = if step_idx > 0 {
                format!("agy:{cid}:{step_idx}")
            } else {
                format!("agy:{cid}:{}", sha256_str(line.as_bytes()))
            };
            let created_at = val
                .get("created_at")
                .and_then(parse_any_timestamp)
                .unwrap_or_else(|| Local::now().timestamp());

            let row_model = nonempty_str(val.get("model")).map(str::to_string);
            let needs_native = step_idx > 0 && row_model.as_deref().is_none_or(is_agy_orchestrator);
            let native_model = if needs_native {
                native_lookup.lookup_step(step_idx)
            } else {
                None
            };
            let chosen_display = row_model
                .filter(|m| !is_agy_orchestrator(m))
                .or(native_model)
                .or_else(|| {
                    current_request_model
                        .clone()
                        .filter(|m| !is_agy_orchestrator(m))
                })
                .or_else(|| current_request_model.clone())
                .unwrap_or_else(|| default_display_model.to_string());
            let model_slug = normalize_agy_model_slug(&chosen_display);

            let rec = UsageRecord {
                request_id: req_id,
                alternate_request_ids: Vec::new(),
                dedup_namespace: None,
                semantic_id: None,
                has_entry_id: step_idx > 0,
                provider_id: "_agy_session".to_string(),
                app_type: "agy".to_string(),
                model: model_slug,
                request_model: chosen_display,
                fresh_input_tokens: inp,
                output_tokens: out,
                cache_read_tokens: cr,
                cache_creation_tokens: cc,
                cache_creation_1h_tokens: 0,
                explicit_cost: None,
                status_code: 200,
                error_message: None,
                session_id: Some(cid.clone()),
                provider_type: "agy_session",
                data_source: "agy_session",
                is_streaming: true,
                created_at,
                update_if_higher_output: false,
                reasoning_effort: None,
                service_tier: None,
            };
            let _ = insert_or_update_record(conn, pricing, &rec, report);
        }
    }

    let final_fp = compute_tail_fingerprint(reader.get_mut(), consumed_bytes);
    (line_num, consumed_bytes, final_fp)
}

const AGY_MAX_GENERATION_TOKENS: u64 = 100_000_000;
const AGY_MIN_GENERATION_TIMESTAMP: u64 = 1_577_836_800;

struct AgyProtoField {
    number: u64,
    varint: Option<u64>,
    bytes: Option<Vec<u8>>,
}

fn agy_decode_varint(data: &[u8], mut offset: usize) -> Option<(u64, usize)> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for _ in 0..10 {
        let byte = *data.get(offset)?;
        offset += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, offset));
        }
        shift += 7;
    }
    None
}

fn agy_parse_proto_fields(data: &[u8]) -> Vec<AgyProtoField> {
    let mut fields = Vec::new();
    let mut index = 0usize;
    while index < data.len() {
        let Some((key, next)) = agy_decode_varint(data, index) else {
            break;
        };
        index = next;
        let number = key >> 3;
        let wire_type = key & 0x7;
        let (varint, bytes) = match wire_type {
            0 => match agy_decode_varint(data, index) {
                Some((v, n)) => {
                    index = n;
                    (Some(v), None)
                }
                None => break,
            },
            2 => {
                let Some((length, n)) = agy_decode_varint(data, index) else {
                    break;
                };
                index = n;
                let Some(end) = usize::try_from(length).ok().and_then(|l| index.checked_add(l)) else {
                    break;
                };
                if end > data.len() {
                    break;
                }
                let slice = data[index..end].to_vec();
                index = end;
                (None, Some(slice))
            }
            1 => {
                let Some(end) = index.checked_add(8) else { break };
                if end > data.len() { break; }
                index = end;
                (None, None)
            }
            5 => {
                let Some(end) = index.checked_add(4) else { break };
                if end > data.len() { break; }
                index = end;
                (None, None)
            }
            _ => break,
        };
        fields.push(AgyProtoField { number, varint, bytes });
    }
    fields
}

fn agy_step_timestamp(metadata: &[u8]) -> Option<u64> {
    for field in agy_parse_proto_fields(metadata) {
        if field.number != 1 {
            continue;
        }
        let Some(inner) = field.bytes else { continue };
        for sub in agy_parse_proto_fields(&inner) {
            if sub.number == 1
                && let Some(val) = sub.varint.filter(|v| *v >= AGY_MIN_GENERATION_TIMESTAMP)
            {
                return Some(val);
            }
        }
    }
    None
}

fn agy_decode_generation(data: &[u8], fallback_ts: Option<u64>) -> Option<(String, u32, u32, u32, i64)> {
    let mut base_model = String::new();
    let mut tiered_model = String::new();
    let mut input = 0u64;
    let mut output = 0u64;
    let mut cached = 0u64;
    let mut thoughts = 0u64;
    let mut response: Option<u64> = None;
    let mut created_at = None;
    for field in agy_parse_proto_fields(data) {
        match field.number {
            19 => {
                if let Some(bytes) = field.bytes
                    && let Ok(name) = String::from_utf8(bytes)
                    && name.chars().all(|c| c.is_ascii_graphic() || c == ' ')
                {
                    base_model = name;
                }
            }
            21 => {
                if let Some(bytes) = field.bytes
                    && let Ok(name) = String::from_utf8(bytes)
                    && name.chars().all(|c| c.is_ascii_graphic() || c == ' ')
                {
                    tiered_model = name;
                }
            }
            4 => {
                let Some(bytes) = field.bytes else { continue };
                for token in agy_parse_proto_fields(&bytes) {
                    let Some(val) = token.varint else { continue };
                    match token.number {
                        2 => input = val,
                        3 => output = val,
                        5 => cached = val,
                        9 => thoughts = val,
                        10 => response = Some(val),
                        _ => {}
                    }
                }
            }
            9 => {
                let Some(bytes) = field.bytes else { continue };
                for nested in agy_parse_proto_fields(&bytes) {
                    if nested.number != 4 { continue; }
                    let Some(inner) = nested.bytes else { continue };
                    for stamp in agy_parse_proto_fields(&inner) {
                        if stamp.number == 1 {
                            created_at = stamp.varint.filter(|v| *v >= AGY_MIN_GENERATION_TIMESTAMP);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let created_at = created_at.or(fallback_ts)?;
    if [input, output, cached, thoughts]
        .iter()
        .any(|v| *v > AGY_MAX_GENERATION_TOKENS)
    {
        return None;
    }
    let final_out = response.unwrap_or_else(|| output.saturating_sub(thoughts));
    if input == 0 && final_out == 0 && cached == 0 {
        return None;
    }
    let orch_mapped = match base_model.trim() {
        "gemini-pro-orchestrator" => Some("gemini-4-carbon"),
        "gemini-pro-orchestrator-argon" => Some("gemini-4-argon"),
        "gemini-flash-worker-agy" => Some("gemini-4-hydrogen"),
        _ => None,
    };
    let tiered_ok = (!tiered_model.trim().is_empty()).then_some(tiered_model.trim()).filter(|m| {
        let slug = normalize_agy_model_slug(m);
        !(orch_mapped.is_some()
            && (is_agy_orchestrator(&slug)
                || matches!(slug.as_str(), "gemini-flash" | "gemini-flash-worker-agy")))
    });
    let chosen = tiered_ok
        .or(orch_mapped)
        .or_else(|| (!base_model.trim().is_empty()).then_some(base_model.trim()))
        .unwrap_or("unknown");
    Some((
        chosen.to_string(),
        input.min(u32::MAX as u64) as u32,
        final_out.min(u32::MAX as u64) as u32,
        cached.min(u32::MAX as u64) as u32,
        created_at as i64,
    ))
}

fn ingest_antigravity_dbs(
    conn: &Connection,
    pricing: &PricingTable,
    home: &Path,
    cursors: &HashMap<String, CursorRow>,
    in_tx: &mut bool,
    report: &mut SessionSyncResult,
) {
    // Pick the newest conversation DB per UUID across CLI/IDE profiles.
    let mut newest: HashMap<String, (u64, PathBuf)> = HashMap::new();
    for sub in ["antigravity-cli", "antigravity-ide", "antigravity"] {
        let conv_dir = home.join(".gemini").join(sub).join("conversations");
        let Ok(entries) = fs::read_dir(&conv_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("db") {
                continue;
            }
            let Some(cid) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let stamp = FileStamp::from_sqlite_path(&path).mtime_millis.max(0) as u64;
            match newest.get(cid) {
                Some((prev, _)) if *prev >= stamp => {}
                _ => {
                    newest.insert(cid.to_string(), (stamp, path));
                }
            }
        }
    }
    if newest.is_empty() {
        return;
    }

    // Conversations already covered by transcript token rows stay transcript-owned
    // so we never double-count CLI sessions when both transcript and DB exist.
    let mut covered_cids: HashSet<String> = HashSet::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT DISTINCT session_id FROM proxy_request_logs WHERE app_type = 'agy' AND data_source = 'agy_session' AND session_id IS NOT NULL",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for sid in rows.flatten() {
                covered_cids.insert(sid);
            }
        }
    }

    let mut dbs: Vec<(String, PathBuf)> = newest.into_iter().map(|(cid, (_, p))| (cid, p)).collect();
    dbs.sort_by(|a, b| a.0.cmp(&b.0));

    for (cid, db_path) in dbs {
        if covered_cids.contains(&cid) {
            continue;
        }
        let stamp = FileStamp::from_sqlite_path(&db_path);
        let key = format!("agy_db:{}", db_path.to_string_lossy());
        report.files_scanned += 1;
        if cursors.get(&key).is_some_and(|c| stamp.matches(c)) {
            continue;
        }
        begin_tx_once(conn, in_tx);
        let mut rows_seen: i64 = 0;
        if let Ok(agy_conn) = open_readonly_sqlite(&db_path) {
            let step_ts: HashMap<u64, u64> = agy_conn
                .prepare("SELECT idx, metadata FROM steps")
                .ok()
                .and_then(|mut stmt| {
                    stmt.query_map([], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?)))
                        .ok()
                        .map(|rows| {
                            rows.flatten()
                                .filter_map(|(idx, meta)| agy_step_timestamp(&meta).map(|ts| (idx, ts)))
                                .collect()
                        })
                })
                .unwrap_or_default();

            if let Ok(mut stmt) = agy_conn.prepare("SELECT idx, data FROM gen_metadata ORDER BY idx ASC")
                && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?)))
            {
                for (idx, data) in rows.flatten() {
                    let fallback_ts = agy_parse_proto_fields(&data)
                        .into_iter()
                        .filter(|f| f.number == 2)
                        .filter_map(|f| f.bytes)
                        .filter_map(|bytes| {
                            let mut vals = Vec::new();
                            let mut off = 0;
                            while off < bytes.len() {
                                let (v, n) = agy_decode_varint(&bytes, off)?;
                                vals.push(v);
                                off = n;
                            }
                            Some(vals)
                        })
                        .flatten()
                        .find_map(|step| step_ts.get(&step).copied());
                    let mut rec_idx = 0u64;
                    for field in agy_parse_proto_fields(&data) {
                        if field.number != 1 {
                            continue;
                        }
                        let Some(bytes) = field.bytes else { continue };
                        let Some((model_name, inp, out, cached, created_at)) =
                            agy_decode_generation(&bytes, fallback_ts)
                        else {
                            continue;
                        };
                        rows_seen += 1;
                        let rec = UsageRecord {
                            request_id: format!("agy_db:{cid}:gen:{idx}:{rec_idx}"),
                            alternate_request_ids: Vec::new(),
                            dedup_namespace: None,
                            semantic_id: None,
                            has_entry_id: true,
                            provider_id: "_agy_session".to_string(),
                            app_type: "agy".to_string(),
                            model: normalize_agy_model_slug(&model_name),
                            request_model: model_name,
                            fresh_input_tokens: inp,
                            output_tokens: out,
                            cache_read_tokens: cached,
                            cache_creation_tokens: 0,
                            cache_creation_1h_tokens: 0,
                            explicit_cost: None,
                            status_code: 200,
                            error_message: None,
                            session_id: Some(cid.clone()),
                            provider_type: "agy_db",
                            data_source: "agy_db",
                            is_streaming: true,
                            created_at,
                            update_if_higher_output: false,
                            reasoning_effort: None,
                            service_tier: None,
                        };
                        let _ = insert_or_update_record(conn, pricing, &rec, report);
                        rec_idx += 1;
                    }
                }
            }
        }
        save_cursor(conn, &key, stamp, rows_seen);
        commit_tx_if_open(conn, in_tx);
    }
}

// ---------------------------------------------------------------------------
// 5. OpenCode (SQLite V1/V2 + JSON storage fallback)
// ---------------------------------------------------------------------------

fn opencode_storage_candidates(paths: &Paths) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            dirs.push(PathBuf::from(xdg).join("opencode"));
        }
    }
    dirs.push(paths.home.join(".local").join("share").join("opencode"));
    if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
        dirs.push(PathBuf::from(&local_appdata).join("opencode"));
        dirs.push(PathBuf::from(&local_appdata).join("OpenCode"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("opencode"));
    }
    dirs.push(paths.tool_root(ToolId::OpenCode));
    let mut unique = Vec::new();
    for d in dirs {
        if !unique.contains(&d) {
            unique.push(d);
        }
    }
    unique
}

fn opencode_db_candidates(paths: &Paths) -> Vec<PathBuf> {
    opencode_storage_candidates(paths)
        .into_iter()
        .map(|d| d.join("opencode.db"))
        .collect()
}

fn ingest_opencode_db(
    conn: &Connection,
    pricing: &PricingTable,
    db_path: &Path,
    report: &mut SessionSyncResult,
) -> (i64, bool) {
    let Ok(oc_conn) = open_readonly_sqlite(db_path) else {
        return (0, false);
    };
    let mut rows_seen: i64 = 0;
    let mut has_incomplete = false;

    // OpenCode 2.0 migrated `session`/`message` to `session_v2`/`session_message` while often
    // leaving the old tables behind; detect V2 first and read only the live store.
    let has_v2 = table_has_columns(&oc_conn, "session_v2", &["id"])
        && table_has_columns(&oc_conn, "session_message", &["id", "session_id", "data"]);

    if has_v2 {
        let msg_cols = table_columns(&oc_conn, "session_message");
        let sess_cols = table_columns(&oc_conn, "session_v2");
        let type_sel = if msg_cols.contains("type") {
            "m.type"
        } else {
            "NULL"
        };
        let fork_sel = if sess_cols.contains("fork_session_id") && sess_cols.contains("time_created") {
            "CASE WHEN s.fork_session_id IS NOT NULL THEN s.time_created ELSE NULL END"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT m.id, m.session_id, m.time_created, m.data, {type_sel}, {fork_sel}
             FROM session_message m
             LEFT JOIN session_v2 s ON s.id = m.session_id
             ORDER BY m.rowid ASC"
        );
        if let Ok(mut stmt) = oc_conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            }) {
                for (msg_id, sid, t_created, data_str, msg_type, fork_cutoff) in rows.flatten() {
                    rows_seen += 1;
                    // Drop forked parent history copied before the fork timestamp.
                    if let (Some(tc), Some(cutoff)) = (t_created, fork_cutoff)
                        && tc < cutoff
                    {
                        continue;
                    }
                    if let Ok(data) = serde_json::from_str::<Value>(&data_str) {
                        if ingest_opencode_payload(
                            conn,
                            pricing,
                            &msg_id,
                            &sid,
                            t_created,
                            msg_type.as_deref(),
                            &data,
                            report,
                        ) {
                            has_incomplete = true;
                        }
                    }
                }
            }
        }
        return (rows_seen, has_incomplete);
    }

    // V1 `message` table (`id`, `session_id`, `time_created`, `data`)
    if table_has_columns(&oc_conn, "message", &["id", "session_id", "data"]) {
        if let Ok(mut stmt) = oc_conn
            .prepare("SELECT id, session_id, time_created, data FROM message ORDER BY rowid ASC")
        {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, String>(3)?,
                ))
            }) {
                for row in rows.flatten() {
                    rows_seen += 1;
                    let (msg_id, sid, t_created, data_str) = row;
                    if let Ok(data) = serde_json::from_str::<Value>(&data_str) {
                        if ingest_opencode_payload(
                            conn,
                            pricing,
                            &msg_id,
                            &sid,
                            t_created,
                            None,
                            &data,
                            report,
                        ) {
                            has_incomplete = true;
                        }
                    }
                }
            }
        }
    }

    (rows_seen, has_incomplete)
}

fn ingest_opencode_message_json(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(raw) = fs::read_to_string(path) else {
        return 0;
    };
    let Ok(data) = serde_json::from_str::<Value>(&raw) else {
        return 0;
    };
    let msg_id = nonempty_str(data.get("id"))
        .or_else(|| path.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("opencode-msg")
        .to_string();
    let sid = nonempty_str(data.get("sessionID"))
        .or_else(|| nonempty_str(data.get("session_id")))
        .or_else(|| {
            path.parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
        })
        .unwrap_or("opencode-session")
        .to_string();
    let _ = ingest_opencode_payload(conn, pricing, &msg_id, &sid, None, None, &data, report);
    1
}

/// Returns `true` when the row is a billable turn whose usage is still incomplete/in-flight.
#[allow(clippy::too_many_arguments)]
fn ingest_opencode_payload(
    conn: &Connection,
    pricing: &PricingTable,
    msg_id: &str,
    session_id: &str,
    fallback_created: Option<i64>,
    role_override: Option<&str>,
    data: &Value,
    report: &mut SessionSyncResult,
) -> bool {
    let is_compaction = role_override == Some("compaction")
        || data.get("mode").and_then(Value::as_str) == Some("compaction");
    let is_assistant = role_override == Some("assistant")
        || is_compaction
        || data.get("role").and_then(Value::as_str) == Some("assistant")
        || data.get("type").and_then(Value::as_str) == Some("assistant");
    if !is_assistant {
        return false;
    }
    let Some(tokens) = data.get("tokens") else {
        return false;
    };
    // Skip incomplete in-flight OpenCode assistant messages unless completed or compaction settled.
    let completed = data
        .get("time")
        .and_then(|t| t.get("completed"))
        .and_then(parse_any_timestamp)
        .or_else(|| data.get("completed").and_then(parse_any_timestamp));
    let is_completed = if is_compaction {
        completed.is_some()
            || matches!(
                data.get("status").and_then(Value::as_str),
                Some("completed" | "failed")
            )
            || data.get("finish").is_some()
    } else {
        completed.is_some() || data.get("finish").is_some()
    };
    if !is_completed {
        return true;
    }

    let inp = get_u32(tokens, &["input"]);
    let out_base = get_u32(tokens, &["output"]);
    let reasoning = get_u32(tokens, &["reasoning"]);
    let out = out_base.saturating_add(reasoning);
    let cache = tokens.get("cache");
    let cr = cache.map_or(0, |c| get_u32(c, &["read"]));
    let cw = cache.map_or(0, |c| get_u32(c, &["write"]));
    let cost_val = data.get("cost").and_then(parse_f64).unwrap_or(0.0);

    if inp == 0 && out == 0 && cr == 0 && cw == 0 && cost_val <= 0.0 {
        return false;
    }

    // V1 puts `modelID` at root; OpenCode 2.0 puts `{ id, providerID, variant }` inside `model`.
    let model = nonempty_str(data.get("modelID"))
        .or_else(|| nonempty_str(data.get("modelId")))
        .or_else(|| match data.get("model") {
            Some(Value::String(s)) => {
                let t = s.trim();
                (!t.is_empty()).then_some(t)
            }
            Some(m) => nonempty_str(m.get("id")).or_else(|| nonempty_str(m.get("modelID"))),
            None => None,
        })
        .unwrap_or("unknown")
        .to_string();
    let raw_provider = nonempty_str(data.get("providerID"))
        .or_else(|| nonempty_str(data.get("providerId")))
        .or_else(|| {
            data.get("model").and_then(|m| {
                nonempty_str(m.get("providerID")).or_else(|| nonempty_str(m.get("providerId")))
            })
        });
    let provider_id = match raw_provider {
        Some(p) if uuid::Uuid::parse_str(p).is_err() => p.to_string(),
        _ => "_opencode_session".to_string(),
    };
    let created_at = completed
        .or_else(|| {
            data.get("time")
                .and_then(|t| t.get("created"))
                .and_then(parse_any_timestamp)
        })
        .or_else(|| fallback_created.map(normalize_unix_ts))
        .unwrap_or_else(|| Local::now().timestamp());

    let explicit_cost = if cost_val > 0.0 {
        Some(CostBreakdown {
            input: 0.0,
            output: 0.0,
            cache_read: 0.0,
            cache_creation: 0.0,
            total: cost_val,
            ..CostBreakdown::default()
        })
    } else {
        None
    };

    let opencode_effort = normalize_reasoning_effort(
        nonempty_str(data.get("variant"))
            .or_else(|| data.get("model").and_then(|m| nonempty_str(m.get("variant"))))
            .or_else(|| nonempty_str(data.get("reasoning_effort"))),
    );

    let rec = UsageRecord {
        request_id: format!("opencode_session:{session_id}:{msg_id}"),
        alternate_request_ids: vec![format!("opencode:{msg_id}")],
        dedup_namespace: None,
        semantic_id: None,
        has_entry_id: true,
        provider_id,
        app_type: "opencode".to_string(),
        model: model.clone(),
        request_model: model,
        fresh_input_tokens: inp,
        output_tokens: out,
        cache_read_tokens: cr,
        cache_creation_tokens: cw,
        cache_creation_1h_tokens: 0,
        explicit_cost,
        status_code: 200,
        error_message: None,
        session_id: Some(session_id.to_string()),
        provider_type: "opencode_session",
        data_source: "opencode_session",
        is_streaming: true,
        created_at,
        update_if_higher_output: false,
        reasoning_effort: opencode_effort,
        service_tier: None,
    };
    let _ = insert_or_update_record(conn, pricing, &rec, report);
    false
}

// ---------------------------------------------------------------------------
// 7. Grok (`updates.jsonl` & `~/.grok/logs/unified.jsonl`)
// ---------------------------------------------------------------------------

fn ingest_grok_unified_log(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    covered_sessions: &HashSet<String>,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let mut existing_turn_sids: HashSet<String> = HashSet::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT DISTINCT session_id FROM proxy_request_logs
         WHERE app_type = 'grok' AND data_source = 'grok_session'
           AND request_id LIKE 'grok_session:%' AND session_id IS NOT NULL",
    ) && let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0))
    {
        for s in rows.flatten() {
            existing_turn_sids.insert(s);
        }
    }
    let mut line_num: i64 = 0;

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        line_num += 1;
        if !line.contains("shell.turn.inference_done") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if val.get("msg").and_then(Value::as_str) != Some("shell.turn.inference_done") {
            continue;
        }
        let Some(ctx) = val.get("ctx").filter(|c| c.is_object()) else {
            continue;
        };
        let has_tokens = [
            "prompt_tokens",
            "cached_prompt_tokens",
            "completion_tokens",
            "reasoning_tokens",
        ]
        .iter()
        .any(|k| ctx.get(*k).is_some());
        if !has_tokens {
            continue;
        }
        let Some(sid) = nonempty_str(val.get("sid")).map(str::to_string) else {
            continue;
        };
        if covered_sessions.contains(&sid) || existing_turn_sids.contains(&sid) {
            continue;
        }
        let Some(created_at) = val.get("timestamp").and_then(parse_any_timestamp) else {
            continue;
        };
        let prompt = get_u32(ctx, &["prompt_tokens"]);
        let cached = get_u32(ctx, &["cached_prompt_tokens"]).min(prompt);
        let completion = get_u32(ctx, &["completion_tokens"]);
        let reasoning = get_u32(ctx, &["reasoning_tokens"]).min(completion);
        let fresh = prompt.saturating_sub(cached);
        if fresh == 0 && cached == 0 && completion == 0 {
            continue;
        }
        let loop_idx = ctx.get("loop_index").and_then(Value::as_u64).unwrap_or(0);
        let attempts = ctx.get("attempts").and_then(Value::as_u64).unwrap_or(0);
        let model = nonempty_str(ctx.get("model"))
            .unwrap_or("unknown")
            .to_string();
        let req_id = format!(
            "grok_unified:{sid}:inference:{created_at}:{loop_idx}:{attempts}:{prompt}:{cached}:{completion}:{reasoning}"
        );
        let rec = UsageRecord {
            request_id: req_id,
            alternate_request_ids: Vec::new(),
            dedup_namespace: None,
            semantic_id: None,
            has_entry_id: true,
            provider_id: "_grok_session".to_string(),
            app_type: "grok".to_string(),
            model: model.clone(),
            request_model: model,
            fresh_input_tokens: fresh,
            output_tokens: completion,
            cache_read_tokens: cached,
            cache_creation_tokens: 0,
            cache_creation_1h_tokens: 0,
            explicit_cost: None,
            status_code: 200,
            error_message: None,
            session_id: Some(sid),
            provider_type: "grok_session",
            data_source: "grok_session",
            is_streaming: true,
            created_at,
            update_if_higher_output: false,
            reasoning_effort: None,
            service_tier: None,
        };
        let _ = insert_or_update_record(conn, pricing, &rec, report);
    }

    line_num
}

fn ingest_grok_updates(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    covered_sessions: &mut HashSet<String>,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let default_session_id = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("grok")
        .to_string();
    let mut line_num: i64 = 0;

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        line_num += 1;
        if !line.contains("turn_completed") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let update = val
            .pointer("/params/update")
            .or_else(|| val.get("update"))
            .unwrap_or(&val);
        let is_turn_done = update.get("type").and_then(Value::as_str) == Some("turn_completed")
            || update.get("sessionUpdate").and_then(Value::as_str) == Some("turn_completed");
        if !is_turn_done {
            continue;
        }
        let session_id = nonempty_str(val.pointer("/params/sessionId"))
            .map(str::to_string)
            .unwrap_or_else(|| default_session_id.clone());
        let Some(created_at) = val
            .get("timestamp")
            .and_then(parse_any_timestamp)
            .or_else(|| update.get("timestamp").and_then(parse_any_timestamp))
        else {
            continue;
        };
        let turn_id = nonempty_str(update.get("turnId"))
            .or_else(|| nonempty_str(update.get("prompt_id")))
            .or_else(|| nonempty_str(update.get("promptId")))
            .or_else(|| nonempty_str(val.get("id")))
            .map(str::to_string)
            .unwrap_or_else(|| format!("line-{line_num}"));

        let model_map_opt = update
            .get("modelUsage")
            .or_else(|| update.get("usage").and_then(|u| u.get("modelUsage")))
            .and_then(Value::as_object)
            .filter(|m| !m.is_empty());

        let mut emit_grok_usage = |model_name: &str, usage: &Value| {
            let raw_inp = get_u32(usage, &["inputTokens", "input_tokens"]);
            let cached = get_u32(
                usage,
                &[
                    "cachedReadTokens",
                    "cacheReadInputTokens",
                    "cachedInputTokens",
                    "cached_input_tokens",
                ],
            )
            .min(raw_inp);
            let created_cache = get_u32(
                usage,
                &["cacheCreationTokens", "cacheCreationInputTokens"],
            )
            .min(raw_inp.saturating_sub(cached));
            // `reasoningTokens` is already included inside `outputTokens` (cc-switch parity).
            let out = get_u32(usage, &["outputTokens", "output_tokens"]);
            let fresh_inp = raw_inp
                .saturating_sub(cached)
                .saturating_sub(created_cache);
            let cost_is_partial = usage
                .get("costIsPartial")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let explicit_cost_val = if cost_is_partial {
                None
            } else {
                usage
                    .get("costUSD")
                    .or_else(|| usage.get("costUsd"))
                    .and_then(parse_f64)
                    .filter(|c| *c > 0.0)
                    .or_else(|| {
                        usage
                            .get("costUsdTicks")
                            .and_then(parse_f64)
                            .filter(|t| *t > 0.0)
                            .map(|ticks| ticks / 10_000_000_000.0)
                    })
            };
            let explicit_cost = explicit_cost_val.map(|total| CostBreakdown {
                total,
                ..CostBreakdown::default()
            });
            if fresh_inp == 0 && cached == 0 && created_cache == 0 && out == 0 && explicit_cost.is_none() {
                return;
            }
            covered_sessions.insert(session_id.clone());
            let rec = UsageRecord {
                request_id: format!("grok_session:{session_id}:{turn_id}:{model_name}"),
                alternate_request_ids: Vec::new(),
                dedup_namespace: None,
                semantic_id: None,
                has_entry_id: true,
                provider_id: "_grok_session".to_string(),
                app_type: "grok".to_string(),
                model: model_name.to_string(),
                request_model: model_name.to_string(),
                fresh_input_tokens: fresh_inp,
                output_tokens: out,
                cache_read_tokens: cached,
                cache_creation_tokens: created_cache,
                cache_creation_1h_tokens: 0,
                explicit_cost,
                status_code: 200,
                error_message: None,
                session_id: Some(session_id.clone()),
                provider_type: "grok_session",
                data_source: "grok_session",
                is_streaming: true,
                created_at,
                update_if_higher_output: false,
                reasoning_effort: None,
                service_tier: None,
            };
            let _ = insert_or_update_record(conn, pricing, &rec, report);
        };

        if let Some(model_map) = model_map_opt {
            for (model_name, usage) in model_map {
                emit_grok_usage(model_name, usage);
            }
        } else if let Some(top_usage) = update.get("usage") {
            let fallback_model = nonempty_str(update.get("model"))
                .or_else(|| nonempty_str(top_usage.get("model")))
                .unwrap_or("unknown");
            emit_grok_usage(fallback_model, top_usage);
        }
    }

    line_num
}

// ---------------------------------------------------------------------------
// 8. Kimi (`wire.jsonl` / `trees/*.jsonl`)
// ---------------------------------------------------------------------------

fn kimi_session_id_from_path(path: &Path) -> String {
    if let Some(agents) = path
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "agents"))
        && let Some(name) = agents.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str())
    {
        return name.to_string();
    }
    if let Some(trees) = path
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "trees"))
        && let Some(name) = trees.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str())
        && !name.trim().is_empty()
    {
        return name.to_string();
    }
    path.parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("kimi")
        .to_string()
}

fn collect_kimi_records(
    val: &Value,
    trimmed_raw: &str,
    session_id: &str,
    outer_ts: Option<i64>,
    outer_id: Option<&str>,
    current_model: &mut String,
    depth: usize,
    out: &mut Vec<UsageRecord>,
) {
    if depth > 32 {
        return;
    }
    let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
    let payload = val.get("payload").unwrap_or(val);
    let node_ts = val
        .get("timestamp")
        .or_else(|| payload.get("timestamp"))
        .and_then(parse_any_timestamp)
        .or(outer_ts);
    let node_id = nonempty_str(val.get("id")).or(outer_id);

    // Python Kimi CLI wraps child usage inside recursive SubagentEvent nodes.
    if kind == "SubagentEvent" {
        if let Some(inner) = payload.get("event") {
            collect_kimi_records(
                inner,
                trimmed_raw,
                session_id,
                node_ts,
                node_id,
                current_model,
                depth + 1,
                out,
            );
        }
        return;
    }

    // Kimi Code `usage.record` format: record.usage with camelCase keys
    if kind == "usage.record" {
        let rec_val = val.get("record").unwrap_or(val);
        if let Some(tu) = rec_val.get("usage") {
            let model = nonempty_str(rec_val.get("model"))
                .or_else(|| nonempty_str(rec_val.pointer("/model/model")))
                .map(str::to_string)
                .unwrap_or_else(|| current_model.clone());
            let cr = get_u32(tu, &["inputCacheRead", "input_cache_read", "cached_tokens"]);
            let cw = get_u32(tu, &["inputCacheCreation", "input_cache_creation"]);
            let inp = if tu.get("inputOther").is_some()
                || tu.get("input_other").is_some()
                || tu.get("input").is_some()
            {
                get_u32(tu, &["inputOther", "input_other", "input"])
            } else {
                get_u32(tu, &["input_tokens", "prompt_tokens"]).saturating_sub(cr)
            };
            let output = get_u32(tu, &["output", "output_tokens", "completion_tokens"]);
            if inp > 0 || cr > 0 || cw > 0 || output > 0 {
                let provider = nonempty_str(rec_val.get("provider"))
                    .or_else(|| nonempty_str(rec_val.pointer("/model/provider")))
                    .unwrap_or("_kimi_session")
                    .to_string();
                let created_at = rec_val
                    .get("time")
                    .or_else(|| rec_val.get("at"))
                    .or_else(|| val.get("timestamp"))
                    .and_then(parse_any_timestamp)
                    .or(node_ts)
                    .unwrap_or_else(|| Local::now().timestamp());
                let eid = nonempty_str(rec_val.get("messageId"))
                    .or_else(|| nonempty_str(rec_val.get("responseId")))
                    .or_else(|| nonempty_str(val.get("id")))
                    .or(node_id)
                    .map(str::to_string)
                    .unwrap_or_else(|| sha256_str(trimmed_raw.as_bytes()));
                out.push(UsageRecord {
                    request_id: format!("kimi_session:{session_id}:{eid}"),
                    alternate_request_ids: Vec::new(),
                    dedup_namespace: None,
                    semantic_id: None,
                    has_entry_id: true,
                    provider_id: provider,
                    app_type: "kimi".to_string(),
                    model: model.clone(),
                    request_model: model,
                    fresh_input_tokens: inp,
                    output_tokens: output,
                    cache_read_tokens: cr,
                    cache_creation_tokens: cw,
                    cache_creation_1h_tokens: 0,
                    explicit_cost: None,
                    status_code: 200,
                    error_message: None,
                    session_id: Some(session_id.to_string()),
                    provider_type: "kimi_session",
                    data_source: "kimi_session",
                    is_streaming: true,
                    created_at,
                    update_if_higher_output: false,
                    reasoning_effort: None,
                    service_tier: None,
                });
            }
        }
        return;
    }

    let msg = val.get("message").unwrap_or(val);
    if let Some(m) = nonempty_str(msg.get("model"))
        .or_else(|| nonempty_str(val.get("model")))
        .or_else(|| nonempty_str(payload.get("model")))
    {
        *current_model = m.to_string();
    }
    let token_usage = msg
        .get("token_usage")
        .or_else(|| msg.get("usage"))
        .or_else(|| payload.get("token_usage").or_else(|| payload.get("usage")));
    let Some(tu) = token_usage else {
        return;
    };
    let cr = get_u32(
        tu,
        &[
            "input_cache_read",
            "inputCacheRead",
            "cached_tokens",
            "cache_read_input_tokens",
            "cacheRead",
        ],
    );
    let cw = get_u32(
        tu,
        &[
            "input_cache_creation",
            "inputCacheCreation",
            "cache_creation_input_tokens",
            "cacheWrite",
        ],
    );
    let raw_inp = if tu.get("input_other").is_some()
        || tu.get("inputOther").is_some()
        || tu.get("input").is_some()
    {
        get_u32(tu, &["input_other", "inputOther", "input"])
    } else {
        get_u32(tu, &["prompt_tokens", "input_tokens"]).saturating_sub(cr)
    };
    let output = get_u32(tu, &["output", "output_tokens", "completion_tokens"]);
    if raw_inp == 0 && cr == 0 && cw == 0 && output == 0 {
        return;
    }
    let created_at = node_ts.unwrap_or_else(|| Local::now().timestamp());
    let eid = nonempty_str(val.get("message_id"))
        .or_else(|| nonempty_str(payload.get("message_id")))
        .or_else(|| nonempty_str(val.get("id")))
        .or(node_id)
        .map(str::to_string)
        .unwrap_or_else(|| sha256_str(trimmed_raw.as_bytes()));
    let kimi_effort = normalize_reasoning_effort(
        nonempty_str(msg.get("thinkingEffort"))
            .or_else(|| nonempty_str(val.get("thinkingEffort")))
            .or_else(|| nonempty_str(payload.get("thinkingEffort")))
            .or_else(|| nonempty_str(msg.get("reasoning_effort"))),
    );
    out.push(UsageRecord {
        request_id: format!("kimi_session:{session_id}:{eid}"),
        alternate_request_ids: Vec::new(),
        dedup_namespace: None,
        semantic_id: None,
        has_entry_id: true,
        provider_id: "_kimi_session".to_string(),
        app_type: "kimi".to_string(),
        model: current_model.clone(),
        request_model: current_model.clone(),
        fresh_input_tokens: raw_inp,
        output_tokens: output,
        cache_read_tokens: cr,
        cache_creation_tokens: cw,
        cache_creation_1h_tokens: 0,
        explicit_cost: None,
        status_code: 200,
        error_message: None,
        session_id: Some(session_id.to_string()),
        provider_type: "kimi_session",
        data_source: "kimi_session",
        is_streaming: true,
        created_at,
        update_if_higher_output: false,
        reasoning_effort: kimi_effort,
        service_tier: None,
    });
}

fn ingest_kimi_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let mut session_id = kimi_session_id_from_path(path);
    let mut line_num: i64 = 0;
    let mut current_model = "unknown".to_string();

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        line_num += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(raw_val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(tree) = nonempty_str(raw_val.get("tree")) {
            session_id = tree.to_string();
        }
        let outer_ts = raw_val
            .get("timestamp")
            .or_else(|| raw_val.get("time"))
            .and_then(parse_any_timestamp);
        let outer_id = nonempty_str(raw_val.get("id"));
        let val = raw_val.pointer("/payload/data").unwrap_or(&raw_val);
        let target = val.get("message").unwrap_or(val);
        let target_ts = val
            .get("timestamp")
            .and_then(parse_any_timestamp)
            .or(outer_ts);
        let target_id = nonempty_str(val.get("id")).or(outer_id);
        let mut records = Vec::new();
        collect_kimi_records(
            target,
            trimmed,
            &session_id,
            target_ts,
            target_id,
            &mut current_model,
            0,
            &mut records,
        );
        for rec in records {
            let _ = insert_or_update_record(conn, pricing, &rec, report);
        }
    }

    line_num
}

// ---------------------------------------------------------------------------
// 9. OpenClaw (`agents/*/sessions/*.jsonl` & `openclaw-agent.sqlite`)
// ---------------------------------------------------------------------------

fn parse_openclaw_event_record(
    val: &Value,
    session_id: &str,
    fallback_id: String,
    fallback_ts: Option<i64>,
) -> Option<UsageRecord> {
    let msg = val.get("message").unwrap_or(val);
    let role = msg.get("role").and_then(Value::as_str).unwrap_or("");
    if role != "assistant" && val.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    let usage = msg.get("usage").or_else(|| val.get("usage"))?;
    let mut inp = get_u32(
        usage,
        &[
            "input",
            "inputTokens",
            "input_tokens",
            "promptTokens",
            "prompt_tokens",
            "prompt_n",
        ],
    );
    let out = get_u32(
        usage,
        &[
            "output",
            "outputTokens",
            "output_tokens",
            "completionTokens",
            "completion_tokens",
        ],
    );
    let cr = get_u32(
        usage,
        &[
            "cacheRead",
            "cache_read",
            "cache_read_input_tokens",
            "cached_input_tokens",
            "cached",
            "cached_tokens",
        ],
    )
    .max(
        usage
            .pointer("/input_tokens_details/cached_tokens")
            .or_else(|| usage.pointer("/prompt_tokens_details/cached_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32,
    );
    let cw = get_u32(
        usage,
        &[
            "cacheWrite",
            "cache_write",
            "cache_creation_input_tokens",
            "cache_write_input_tokens",
        ],
    )
    .max(
        usage
            .pointer("/input_tokens_details/cache_write_tokens")
            .or_else(|| usage.pointer("/prompt_tokens_details/cache_write_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32,
    );
    let direct_input = usage.get("input").is_some();
    let uses_prompt_tokens = usage.get("promptTokens").is_some()
        || usage.get("prompt_tokens").is_some()
        || usage.get("prompt_n").is_some();
    if !direct_input
        && (usage.get("cached_tokens").is_some()
            || usage.pointer("/input_tokens_details/cached_tokens").is_some()
            || usage.pointer("/prompt_tokens_details/cached_tokens").is_some()
            || usage.get("cached_input_tokens").is_some()
            || usage.get("cached").is_some()
            || (uses_prompt_tokens && cr > 0))
    {
        inp = inp.saturating_sub(cr);
    }
    if !direct_input
        && (usage.get("cache_write_input_tokens").is_some()
            || usage.pointer("/input_tokens_details/cache_write_tokens").is_some()
            || usage.pointer("/prompt_tokens_details/cache_write_tokens").is_some())
    {
        inp = inp.saturating_sub(cw);
    }
    let cost_obj = usage.get("cost");
    let cost_in = cost_obj.and_then(|c| c.get("input")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
    let cost_out = cost_obj.and_then(|c| c.get("output")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
    let cost_cr = cost_obj.and_then(|c| c.get("cacheRead")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
    let cost_cw = cost_obj.and_then(|c| c.get("cacheWrite")).and_then(parse_f64).unwrap_or(0.0).max(0.0);
    let cost_total = cost_obj
        .and_then(|c| c.get("total"))
        .and_then(parse_f64)
        .filter(|t| *t > 0.0)
        .unwrap_or(cost_in + cost_out + cost_cr + cost_cw);
    if inp == 0 && out == 0 && cr == 0 && cw == 0 && cost_total <= 0.0 {
        return None;
    }
    let model = nonempty_str(msg.get("model"))
        .or_else(|| nonempty_str(val.get("model")))
        .unwrap_or("unknown")
        .to_string();
    let provider = nonempty_str(msg.get("provider"))
        .unwrap_or("_openclaw_session")
        .to_string();
    let created_at = val
        .get("timestamp")
        .and_then(parse_any_timestamp)
        .or_else(|| msg.get("timestamp").and_then(parse_any_timestamp))
        .or(fallback_ts)
        .unwrap_or_else(|| Local::now().timestamp());
    let eid = nonempty_str(val.get("id"))
        .or_else(|| nonempty_str(msg.get("id")))
        .map(str::to_string)
        .unwrap_or(fallback_id);

    Some(UsageRecord {
        request_id: format!("openclaw_session:{session_id}:{eid}"),
        alternate_request_ids: Vec::new(),
        dedup_namespace: None,
        semantic_id: None,
        has_entry_id: true,
        provider_id: provider,
        app_type: "openclaw".to_string(),
        model: model.clone(),
        request_model: model,
        fresh_input_tokens: inp,
        output_tokens: out,
        cache_read_tokens: cr,
        cache_creation_tokens: cw,
        cache_creation_1h_tokens: 0,
        explicit_cost: if cost_total > 0.0 {
            Some(CostBreakdown {
                input: cost_in,
                output: cost_out,
                cache_read: cost_cr,
                cache_creation: cost_cw,
                total: cost_total,
                ..CostBreakdown::default()
            })
        } else {
            None
        },
        status_code: 200,
        error_message: None,
        session_id: Some(session_id.to_string()),
        provider_type: "openclaw_session",
        data_source: "openclaw_session",
        is_streaming: true,
        created_at,
        update_if_higher_output: false,
        reasoning_effort: None,
        service_tier: None,
    })
}

fn ingest_openclaw_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let mut session_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("openclaw")
        .to_string();
    let mut line_num: i64 = 0;

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        line_num += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("type").and_then(Value::as_str) == Some("session") {
            if let Some(id) = nonempty_str(val.get("id")) {
                session_id = id.to_string();
            }
            continue;
        }
        if let Some(rec) = parse_openclaw_event_record(&val, &session_id, format!("line-{line_num}"), None) {
            let _ = insert_or_update_record(conn, pricing, &rec, report);
        }
    }

    line_num
}

fn ingest_openclaw_sqlite(
    conn: &Connection,
    pricing: &PricingTable,
    db_path: &Path,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(oc_conn) = open_readonly_sqlite(db_path) else {
        return 0;
    };
    let mut rows_seen: i64 = 0;

    // 1. Current schema: `transcript_events (session_id, seq, event_json, created_at)`
    if table_has_columns(&oc_conn, "transcript_events", &["session_id", "seq", "event_json"]) {
        let cols = table_columns(&oc_conn, "transcript_events");
        let ts_col = if cols.contains("created_at") {
            "created_at"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT session_id, seq, event_json, {ts_col} FROM transcript_events ORDER BY session_id, seq"
        );
        if let Ok(mut stmt) = oc_conn.prepare(&sql)
            && let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0),
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<ValueOrText>>(3)?,
                ))
            })
        {
            for (sid, seq, json_str, ts_val) in rows.flatten() {
                rows_seen += 1;
                let Ok(event) = serde_json::from_str::<Value>(&json_str) else {
                    continue;
                };
                if let Some(rec) = parse_openclaw_event_record(
                    &event,
                    &sid,
                    format!("seq-{seq}"),
                    ts_val.map(|v| v.to_ts()),
                ) {
                    let _ = insert_or_update_record(conn, pricing, &rec, report);
                }
            }
        }
        return rows_seen;
    }

    // 2. Legacy `messages` table
    if table_has_columns(&oc_conn, "messages", &["id", "session_id"]) {
        let cols = table_columns(&oc_conn, "messages");
        if cols.contains("usage_json") || cols.contains("usage") {
            let usage_col = if cols.contains("usage_json") {
                "usage_json"
            } else {
                "usage"
            };
            let model_col = if cols.contains("model") { "model" } else { "'unknown'" };
            let ts_col = if cols.contains("created_at") {
                "created_at"
            } else {
                "NULL"
            };
            let sql = format!(
                "SELECT id, session_id, {model_col}, {usage_col}, {ts_col} FROM messages WHERE {usage_col} IS NOT NULL"
            );
            if let Ok(mut stmt) = oc_conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<ValueOrText>>(4)?,
                    ))
                }) {
                    for (id, sid, model, usage_str, ts_val) in rows.flatten() {
                        rows_seen += 1;
                        let Ok(usage) = serde_json::from_str::<Value>(&usage_str) else {
                            continue;
                        };
                        let inp = get_u32(&usage, &["input", "input_tokens"]);
                        let out = get_u32(&usage, &["output", "output_tokens"]);
                        let cr = get_u32(&usage, &["cacheRead", "cache_read_tokens"]);
                        let cw = get_u32(&usage, &["cacheWrite", "cache_creation_tokens"]);
                        if inp == 0 && out == 0 && cr == 0 && cw == 0 {
                            continue;
                        }
                        let m = model.unwrap_or_else(|| "unknown".to_string());
                        let rec = UsageRecord {
                            request_id: format!("openclaw_db:{sid}:{id}"),
                            alternate_request_ids: Vec::new(),
                            dedup_namespace: None,
                            semantic_id: None,
                            has_entry_id: true,
                            provider_id: "_openclaw_session".to_string(),
                            app_type: "openclaw".to_string(),
                            model: m.clone(),
                            request_model: m,
                            fresh_input_tokens: inp,
                            output_tokens: out,
                            cache_read_tokens: cr,
                            cache_creation_tokens: cw,
                            cache_creation_1h_tokens: 0,
                            explicit_cost: None,
                            status_code: 200,
                            error_message: None,
                            session_id: Some(sid),
                            provider_type: "openclaw_session",
                            data_source: "openclaw_session",
                            is_streaming: false,
                            created_at: ts_val
                                .map(|v| v.to_ts())
                                .unwrap_or_else(|| Local::now().timestamp()),
                            update_if_higher_output: false,
                            reasoning_effort: None,
                            service_tier: None,
                        };
                        let _ = insert_or_update_record(conn, pricing, &rec, report);
                    }
                }
            }
        }
    }
    rows_seen
}

// ---------------------------------------------------------------------------
// 10. Hermes (`<root>/state.db` + `<root>/profiles/*/state.db`)
// ---------------------------------------------------------------------------

fn hermes_database_paths(root: &Path) -> Vec<(PathBuf, String)> {
    let mut dbs = Vec::new();
    let root_db = root.join("state.db");
    if root_db.is_file() {
        dbs.push((root_db, String::new()));
    }
    if let Ok(entries) = fs::read_dir(root.join("profiles")) {
        let mut profiles: Vec<(PathBuf, String)> = entries
            .flatten()
            .filter_map(|e| {
                let db = e.path().join("state.db");
                db.is_file().then(|| {
                    let name = e.file_name().to_string_lossy().to_string();
                    (db, format!("profile:{name}:"))
                })
            })
            .collect();
        profiles.sort_by(|a, b| a.0.cmp(&b.0));
        dbs.extend(profiles);
    }
    dbs
}

struct HermesRow {
    sid: String,
    model: String,
    provider: Option<String>,
    scope: String,
    task: String,
    inp: u32,
    out: u32,
    cr: u32,
    cw: u32,
    explicit_cost: Option<CostBreakdown>,
    created_at: i64,
    is_legacy: bool,
}

fn read_hermes_table(h_conn: &Connection, table: &str, model_table: bool) -> Vec<HermesRow> {
    let cols = table_columns(h_conn, table);
    if cols.is_empty() {
        return Vec::new();
    }
    let sel = |name: &str, default_expr: &str| -> String {
        if cols.contains(name) {
            format!("COALESCE({name}, {default_expr})")
        } else {
            default_expr.to_string()
        }
    };
    let sid_col = if model_table { "session_id" } else { "id" };
    if !cols.contains(sid_col) {
        return Vec::new();
    }
    let model_col = if model_table || cols.contains("model") {
        sel("model", "'unknown'")
    } else {
        "'unknown'".to_string()
    };
    let ts_col = if model_table {
        if cols.contains("last_seen") {
            "last_seen"
        } else if cols.contains("first_seen") {
            "first_seen"
        } else {
            "NULL"
        }
    } else if cols.contains("ended_at") {
        "COALESCE(ended_at, started_at)"
    } else if cols.contains("started_at") {
        "started_at"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT {sid_col}, {model_col}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {ts_col} FROM {table}",
        sel("input_tokens", "0"),
        sel("output_tokens", "0"),
        sel("cache_read_tokens", "0"),
        sel("cache_write_tokens", "0"),
        sel("actual_cost_usd", "0.0"),
        sel("estimated_cost_usd", "0.0"),
        sel("cost_status", "''"),
        sel("billing_provider", "''"),
        sel("billing_base_url", "''"),
        sel("billing_mode", "''"),
        sel("task", "''"),
    );
    let mut out = Vec::new();
    let Ok(mut stmt) = h_conn.prepare(&sql) else {
        return out;
    };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, f64>(6)?,
            r.get::<_, f64>(7)?,
            r.get::<_, String>(8)?,
            r.get::<_, String>(9)?,
            r.get::<_, String>(10)?,
            r.get::<_, String>(11)?,
            r.get::<_, String>(12)?,
            r.get::<_, Option<ValueOrText>>(13)?,
        ))
    }) else {
        return out;
    };
    for (sid, model, inp, out_t, cr, cw, actual, estimated, status, provider, route, mode, task, ts_val) in rows.flatten() {
        let inp_u = inp.max(0) as u32;
        let out_u = out_t.max(0) as u32;
        let cr_u = cr.max(0) as u32;
        let cw_u = cw.max(0) as u32;
        let explicit_cost = if status == "included" {
            Some(CostBreakdown {
                authoritative_zero: true,
                ..CostBreakdown::default()
            })
        } else if actual > 0.0 || matches!(status.as_str(), "actual" | "reported" | "known") {
            Some(CostBreakdown {
                total: actual.max(0.0),
                ..CostBreakdown::default()
            })
        } else if estimated > 0.0 || status == "estimated" {
            Some(CostBreakdown {
                total: estimated.max(0.0),
                ..CostBreakdown::default()
            })
        } else {
            None
        };
        if inp_u == 0
            && out_u == 0
            && cr_u == 0
            && cw_u == 0
            && explicit_cost.is_none_or(|c| c.total <= 0.0)
        {
            continue;
        }
        let m = if model.trim().is_empty() {
            "unknown".to_string()
        } else {
            model
        };
        let scope = if model_table {
            sha256_str(
                serde_json::json!([provider, route, mode, task])
                    .to_string()
                    .as_bytes(),
            )
        } else {
            "legacy".to_string()
        };
        out.push(HermesRow {
            sid,
            model: m,
            provider: (!provider.trim().is_empty()).then_some(provider),
            scope,
            task,
            inp: inp_u,
            out: out_u,
            cr: cr_u,
            cw: cw_u,
            explicit_cost,
            created_at: ts_val
                .map(|v| v.to_ts())
                .unwrap_or_else(|| Local::now().timestamp()),
            is_legacy: !model_table,
        });
    }
    out
}

fn ingest_hermes_db(
    conn: &Connection,
    pricing: &PricingTable,
    db_path: &Path,
    source_prefix: &str,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(h_conn) = open_readonly_sqlite(db_path) else {
        return 0;
    };

    // Prefer per-model breakdown from `session_model_usage_v21` / `session_model_usage`
    // (taking the row with higher token total when an interrupted v22 migration left both).
    type HermesKey = (String, String, String, String);
    let mut model_rows: Vec<(HermesKey, HermesRow)> = Vec::new();
    for table in ["session_model_usage_v21", "session_model_usage"] {
        for row in read_hermes_table(&h_conn, table, true) {
            let key = (
                row.sid.clone(),
                row.model.clone(),
                row.scope.clone(),
                row.task.clone(),
            );
            let total = |r: &HermesRow| {
                u64::from(r.inp) + u64::from(r.out) + u64::from(r.cr) + u64::from(r.cw)
            };
            match model_rows.iter_mut().find(|(k, _)| *k == key) {
                Some((_, existing)) if total(existing) < total(&row) => *existing = row,
                Some(_) => {}
                None => model_rows.push((key, row)),
            }
        }
    }

    let main_loop_sessions: HashSet<String> = model_rows
        .iter()
        .filter(|(_, r)| r.task.is_empty())
        .map(|(_, r)| r.sid.clone())
        .collect();

    // Remove superseded legacy `sessions` aggregate rows once `session_model_usage` arrives.
    for sid in &main_loop_sessions {
        let legacy_req_id = format!("hermes_session:{source_prefix}{sid}");
        let _ = conn.execute(
            "DELETE FROM proxy_request_logs
             WHERE request_id = ?1 AND data_source = 'hermes_session'",
            params![legacy_req_id],
        );
    }

    let mut all_rows: Vec<HermesRow> = model_rows.into_iter().map(|(_, r)| r).collect();
    for row in read_hermes_table(&h_conn, "sessions", false) {
        if !main_loop_sessions.contains(&row.sid) {
            all_rows.push(row);
        }
    }

    let rows_seen = all_rows.len() as i64;
    for row in all_rows {
        let req_id = if row.is_legacy {
            format!("hermes_session:{source_prefix}{}", row.sid)
        } else {
            format!(
                "hermes_session:{source_prefix}{}:{}:{}",
                row.sid, row.model, row.scope
            )
        };
        let rec = UsageRecord {
            request_id: req_id,
            alternate_request_ids: Vec::new(),
            dedup_namespace: None,
            semantic_id: None,
            has_entry_id: true,
            provider_id: row.provider.unwrap_or_else(|| "_hermes_session".to_string()),
            app_type: "hermes".to_string(),
            model: row.model.clone(),
            request_model: row.model,
            fresh_input_tokens: row.inp,
            output_tokens: row.out,
            cache_read_tokens: row.cr,
            cache_creation_tokens: row.cw,
            cache_creation_1h_tokens: 0,
            explicit_cost: row.explicit_cost,
            status_code: 200,
            error_message: None,
            session_id: Some(row.sid),
            provider_type: "hermes_session",
            data_source: "hermes_session",
            is_streaming: false,
            created_at: row.created_at,
            update_if_higher_output: true,
            reasoning_effort: None,
            service_tier: None,
        };
        let _ = insert_or_update_record(conn, pricing, &rec, report);
    }

    rows_seen
}

// ---------------------------------------------------------------------------
// 11. Dsh (`~/.dsh/sessions/**/session[.vN].jsonl`)
// ---------------------------------------------------------------------------

fn dsh_generation(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let name = name.strip_suffix(".zstd").unwrap_or(name);
    if name == "session.jsonl" {
        return Some(0);
    }
    let version = name.strip_prefix("session.v")?.strip_suffix(".jsonl")?;
    if version.is_empty() || version.starts_with('0') {
        return None;
    }
    version.parse().ok()
}

fn select_dsh_generation_files(files: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut best_canonical: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut standalone: Vec<PathBuf> = Vec::new();
    for file in files {
        let dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
        if let Some(generation) = dsh_generation(&file) {
            let replace = best_canonical
                .get(&dir)
                .is_none_or(|old| generation > dsh_generation(old).unwrap_or(0));
            if replace {
                best_canonical.insert(dir, file);
            }
        } else {
            standalone.push(file);
        }
    }
    let mut out: Vec<PathBuf> = best_canonical.values().cloned().collect();
    for file in standalone {
        let dir = file.parent().unwrap_or(Path::new("."));
        if !best_canonical.contains_key(dir) {
            out.push(file);
        }
    }
    out.sort();
    out
}

fn ingest_dsh_jsonl(
    conn: &Connection,
    pricing: &PricingTable,
    path: &Path,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(file) = File::open(path) else {
        return 0;
    };
    let stem_is_session = path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.starts_with("session."));
    let mut session_id = if stem_is_session {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("dsh")
            .to_string()
    } else {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("dsh")
            .to_string()
    };

    let mut version = dsh_generation(path).unwrap_or(0);
    let mut has_parent = false;
    let mut seed_boundary_seen = false;
    let mut records: Vec<(String, UsageRecord)> = Vec::new();
    let mut line_num: i64 = 0;

    for line in BufReader::new(file).lines().map_while(Result::ok) {
        line_num += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "session" {
            if let Some(id) = nonempty_str(val.get("id")) {
                session_id = id.to_string();
            }
            if let Some(v) = val.get("version").and_then(Value::as_u64) {
                version = v as u32;
            }
            has_parent = val.get("parentSession").is_some_and(|v| !v.is_null());
            continue;
        }
        if kind == "session/end-seed" {
            if val.pointer("/data/inherited").and_then(Value::as_bool) == Some(true)
                || (version < 2 && has_parent && !seed_boundary_seen)
            {
                records.clear();
            }
            seed_boundary_seen = true;
            continue;
        }

        // Real Dsh event schema vs legacy fallback
        let (usage_opt, model, provider_id, created_at, eid) = if !kind.is_empty() {
            if !matches!(
                kind,
                "assistant/message" | "assistant/attempt" | "compaction/summary"
            ) {
                continue;
            }
            if kind == "assistant/message"
                && val
                    .get("surfaceOp")
                    .is_some_and(|op| op.as_str() != Some("append"))
            {
                continue;
            }
            let Some(data) = val.get("data") else {
                continue;
            };
            let usage_val = data
                .get("usage")
                .or_else(|| data.pointer("/message/usage"))
                .or_else(|| {
                    data.get("stream")?.as_array()?.iter().rev().find_map(|chunk| {
                        (chunk.get("type").and_then(Value::as_str) == Some("usage"))
                            .then(|| chunk.get("usage"))
                            .flatten()
                    })
                });
            let model = nonempty_str(data.pointer("/message/source/model"))
                .or_else(|| nonempty_str(data.pointer("/source/model")))
                .or_else(|| nonempty_str(data.get("model")))
                .unwrap_or("unknown")
                .to_string();
            let provider = nonempty_str(data.pointer("/message/source/provider"))
                .or_else(|| nonempty_str(data.pointer("/source/provider")))
                .or_else(|| nonempty_str(data.get("provider")))
                .unwrap_or("_dsh_session")
                .to_string();
            let created_at = val
                .get("time")
                .or_else(|| val.get("timestamp"))
                .or_else(|| val.get("created_at"))
                .and_then(parse_any_timestamp)
                .unwrap_or_else(|| Local::now().timestamp());
            let eid = if kind == "compaction/summary" {
                format!(
                    "compaction:{}",
                    nonempty_str(data.get("compactionId"))
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            val.get("seq")
                                .and_then(Value::as_u64)
                                .unwrap_or(line_num as u64)
                                .to_string()
                        })
                )
            } else {
                nonempty_str(data.pointer("/message/id"))
                    .or_else(|| nonempty_str(data.get("id")))
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!(
                            "event-{}",
                            val.get("seq").and_then(Value::as_u64).unwrap_or(line_num as u64)
                        )
                    })
            };
            (usage_val, model, provider, created_at, eid)
        } else {
            let usage_val = val
                .get("usage")
                .or_else(|| val.get("message").and_then(|m| m.get("usage")));
            let model = nonempty_str(val.get("model"))
                .or_else(|| val.get("message").and_then(|m| nonempty_str(m.get("model"))))
                .unwrap_or("unknown")
                .to_string();
            let created_at = val
                .get("timestamp")
                .or_else(|| val.get("created_at"))
                .and_then(parse_any_timestamp)
                .unwrap_or_else(|| Local::now().timestamp());
            let eid = nonempty_str(val.get("id"))
                .map(str::to_string)
                .unwrap_or_else(|| format!("line-{line_num}"));
            (usage_val, model, "_dsh_session".to_string(), created_at, eid)
        };

        let Some(usage) = usage_opt else {
            continue;
        };
        let cr = get_u32(
            usage,
            &[
                "cacheReadTokens",
                "prompt_cache_hit_tokens",
                "cache_read_input_tokens",
                "cached_tokens",
                "cacheRead",
            ],
        );
        let cw = get_u32(
            usage,
            &[
                "cacheWriteTokens",
                "cache_creation_input_tokens",
                "cacheWrite",
            ],
        );
        // In DeepSeek API, `prompt_tokens = prompt_cache_hit_tokens + prompt_cache_miss_tokens`,
        // so `prompt_cache_miss_tokens` is uncached input (NOT cache creation).
        let inp = if usage.get("prompt_cache_miss_tokens").is_some() {
            get_u32(usage, &["prompt_cache_miss_tokens"])
        } else if usage.get("prompt_tokens").is_some()
            && usage.get("prompt_cache_hit_tokens").is_some()
        {
            get_u32(usage, &["prompt_tokens"]).saturating_sub(cr)
        } else {
            get_u32(usage, &["inputTokens", "prompt_tokens", "input_tokens", "input"])
        };
        let out = get_u32(
            usage,
            &["outputTokens", "completion_tokens", "output_tokens", "output"],
        );
        if inp == 0 && out == 0 && cr == 0 && cw == 0 {
            continue;
        }
        let req_id = format!("dsh_session:{session_id}:{eid}");
        let rec = UsageRecord {
            request_id: req_id.clone(),
            alternate_request_ids: Vec::new(),
            dedup_namespace: None,
            semantic_id: None,
            has_entry_id: true,
            provider_id,
            app_type: "dsh".to_string(),
            model: model.clone(),
            request_model: model,
            fresh_input_tokens: inp,
            output_tokens: out,
            cache_read_tokens: cr,
            cache_creation_tokens: cw,
            cache_creation_1h_tokens: 0,
            explicit_cost: None,
            status_code: 200,
            error_message: None,
            session_id: Some(session_id.clone()),
            provider_type: "dsh_session",
            data_source: "dsh_session",
            is_streaming: true,
            created_at,
            update_if_higher_output: false,
            reasoning_effort: None,
            service_tier: None,
        };
        if let Some(pos) = records.iter().position(|(id, _)| *id == req_id) {
            records[pos] = (req_id, rec);
        } else {
            records.push((req_id, rec));
        }
    }

    for (_, rec) in records {
        let _ = insert_or_update_record(conn, pricing, &rec, report);
    }

    line_num
}

// ---------------------------------------------------------------------------
// Generic Shared Utilities
// ---------------------------------------------------------------------------

fn collect_files(
    dir: &Path,
    exts: &[&str],
    skip_dirs: &[&str],
    skip_hidden: bool,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if dir.is_dir() {
        walk_recursive(dir, exts, skip_dirs, skip_hidden, 0, &mut out);
    }
    out
}

fn walk_recursive(
    dir: &Path,
    exts: &[&str],
    skip_dirs: &[&str],
    skip_hidden: bool,
    depth: usize,
    out: &mut Vec<PathBuf>,
) {
    if depth > DEFAULT_MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Skip symlinks to guard against cycles or escapes
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if skip_hidden && name.starts_with('.') {
                continue;
            }
            if skip_dirs.iter().any(|s| *s == name) {
                continue;
            }
            walk_recursive(&path, exts, skip_dirs, skip_hidden, depth + 1, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if exts.iter().any(|allowed| *allowed == ext) {
                out.push(path);
            }
        }
    }
}

pub(crate) fn parse_any_timestamp(val: &Value) -> Option<i64> {
    match val {
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                return None;
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
                return Some(dt.timestamp());
            }
            if let Ok(n) = s.parse::<f64>() {
                return Some(normalize_unix_f64(n));
            }
            None
        }
        Value::Number(n) => n.as_i64().map(normalize_unix_ts).or_else(|| n.as_f64().map(normalize_unix_f64)),
        _ => None,
    }
}

fn normalize_unix_ts(raw: i64) -> i64 {
    if raw.abs() >= 100_000_000_000_000 {
        raw / 1_000_000_000 // nanoseconds -> seconds
    } else if raw.abs() >= 100_000_000_000 {
        raw / 1_000 // milliseconds -> seconds
    } else {
        raw
    }
}

fn normalize_unix_f64(raw: f64) -> i64 {
    if raw.abs() >= 1e14 {
        (raw / 1e9) as i64
    } else if raw.abs() >= 1e11 {
        (raw / 1e3) as i64
    } else {
        raw as i64
    }
}

fn nonempty_str(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn clamp_label(raw: &str, fallback: &str) -> String {
    let s = raw.trim();
    let s = if s.is_empty() { fallback } else { s };
    if s.len() <= MAX_LABEL_BYTES {
        return s.to_string();
    }
    let mut end = MAX_LABEL_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn get_u32(obj: &Value, keys: &[&str]) -> u32 {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(u) = v.as_u64() {
                return u.min(u32::MAX as u64) as u32;
            }
            if let Some(i) = v.as_i64() {
                if i >= 0 {
                    return (i as u64).min(u32::MAX as u64) as u32;
                }
            }
        }
    }
    0
}

fn parse_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn sha256_str(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn open_readonly_sqlite(path: &Path) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
    Ok(conn)
}

fn table_columns(conn: &Connection, table: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let sql = format!("PRAGMA table_info({table})");
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) {
            for col in rows.flatten() {
                set.insert(col);
            }
        }
    }
    set
}

fn table_has_columns(conn: &Connection, table: &str, required: &[&str]) -> bool {
    let cols = table_columns(conn, table);
    required.iter().all(|c| cols.contains(*c))
}

enum ValueOrText {
    Int(i64),
    Real(f64),
    Text(String),
}

impl ValueOrText {
    fn to_ts(&self) -> i64 {
        match self {
            ValueOrText::Int(i) => normalize_unix_ts(*i),
            ValueOrText::Real(f) => normalize_unix_f64(*f),
            ValueOrText::Text(s) => DateTime::parse_from_rfc3339(s.trim())
                .map(|dt| dt.timestamp())
                .or_else(|_| s.trim().parse::<f64>().map(normalize_unix_f64))
                .unwrap_or_else(|_| Local::now().timestamp()),
        }
    }
}

impl rusqlite::types::FromSql for ValueOrText {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value {
            rusqlite::types::ValueRef::Integer(i) => Ok(ValueOrText::Int(i)),
            rusqlite::types::ValueRef::Real(f) => Ok(ValueOrText::Real(f)),
            rusqlite::types::ValueRef::Text(bytes) => Ok(ValueOrText::Text(
                String::from_utf8_lossy(bytes).into_owned(),
            )),
            _ => Err(rusqlite::types::FromSqlError::InvalidType),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::UsageDb;
    use tempfile::tempdir;

    #[test]
    fn pi_agy_bridge_prefers_native_steps_only_in_combined_usage() {
        let tmp = tempdir().unwrap();
        let paths = Paths::new(tmp.path().join("home"), tmp.path().join("data"));
        let pi = paths.tool_root(ToolId::Pi);
        let db = UsageDb::open(&paths).unwrap();
        let summary = |app| db.get_usage_summary(None, None, app, None, None).unwrap();
        fs::create_dir_all(pi.join("sessions")).unwrap();
        fs::write(pi.join("sessions/test.jsonl"), concat!(
            r#"{"type":"session","id":"pi-test"}"#, "\n",
            r#"{"type":"message","id":"covered","timestamp":1800000030,"message":{"role":"assistant","api":"agy-bridge","provider":"antigravity","model":"gemini-4-neon","timestamp":1800000001000,"usage":{"input":900,"output":20,"cacheRead":80}}}"#, "\n",
            r#"{"type":"message","id":"pi-only","timestamp":1800000050,"message":{"role":"assistant","api":"agy-bridge","provider":"antigravity","model":"gemini-4-neon","timestamp":1800000040000,"usage":{"input":25,"output":5}}}"#, "\n",
            r#"{"type":"message","id":"not-bridge","timestamp":1800000028,"message":{"role":"assistant","api":"other","provider":"antigravity","model":"gemini-4-neon","timestamp":1800000001000,"usage":{"input":11,"output":2}}}"#, "\n",
        )).unwrap();
        db.sync_session_usage(&paths).unwrap();
        assert_eq!(summary(None).real_total_tokens, 1043);

        let native = paths.home.join(".gemini/antigravity-cli/brain");
        for (cid, lines) in [
            ("agy-test", concat!(
                r#"{"step_index":1,"created_at":1800000010,"model":"Gemini 4 Neon (High)","input_tokens":100,"output_tokens":10,"cache_read_tokens":40}"#, "\n",
                r#"{"step_index":2,"created_at":1800000020,"model":"Gemini 4 Neon (High)","input_tokens":30,"output_tokens":5,"cache_read_tokens":20}"#, "\n",
            )),
            ("unrelated", r#"{"step_index":1,"created_at":1800000042,"model":"Gemini 4 Neon","input_tokens":7,"output_tokens":3}"#),
        ] {
            let logs = native.join(cid).join(".system_generated/logs");
            fs::create_dir_all(&logs).unwrap();
            fs::write(logs.join("transcript.jsonl"), lines).unwrap();
        }
        db.sync_session_usage(&paths).unwrap();
        assert_eq!(summary(None).real_total_tokens, 1258, "no binding yet");

        // 模拟升级：已有请求和扫描游标，但旧版没有保存桥接回合起点
        db.connect().unwrap().execute("DELETE FROM usage_bridge_turns", []).unwrap();
        let map = pi.join("antigravity-bridge/sessions.json");
        fs::create_dir_all(map.parent().unwrap()).unwrap();
        fs::write(&map, r#"{"sid:pi-test@acp@lean":{"conversationId":"agy-test"},"cwd:pi-test":{"conversationId":"unrelated"}}"#).unwrap();
        let report = db.sync_session_usage(&paths).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.imported, 0);
        let all = summary(Some("all"));
        assert_eq!((all.total_requests, all.real_total_tokens), (5, 258));
        assert_eq!((all.total_input_tokens, all.total_output_tokens, all.total_cache_read_tokens), (173, 25, 60));
        assert_eq!(summary(Some("pi")).real_total_tokens, 1043);
        assert_eq!(summary(Some("agy")).real_total_tokens, 215);
        let allowed = ["pi".to_string()];
        assert_eq!(db.get_usage_summary_scoped(None, None, None, Some(&allowed), None, None).unwrap().real_total_tokens, 1043);
        let logs = db.get_request_logs(&Default::default(), 0, 20).unwrap();
        assert_eq!(u64::from(logs.total), all.total_requests);
        assert_eq!(logs.data.len(), 5);
        assert!(!logs.data.iter().any(|r| r.input_tokens == 900));
        let providers = db.get_provider_stats(None, None, None, None, None).unwrap();
        let models = db.get_model_stats(None, None, None, None, None).unwrap();
        assert_eq!(providers.iter().map(|p| p.total_tokens).sum::<u64>(), 258);
        assert_eq!(models.iter().map(|m| m.total_tokens).sum::<u64>(), 258);
        let trends = db.get_daily_trends(Some(1800000000), Some(1800000060), None, None, None).unwrap();
        assert_eq!(trends.iter().map(|t| t.total_tokens).sum::<u64>(), 258);
        let apps = db.get_usage_summary_by_app(None, None, None, None).unwrap();
        assert_eq!(apps.iter().map(|a| a.summary.real_total_tokens).sum::<u64>(), 258);

        // 映射轮换后，已经核对过的历史回合仍只算一次
        fs::write(map, r#"{"sid:pi-test":{"conversationId":"next"}}"#).unwrap();
        db.sync_session_usage(&paths).unwrap();
        assert_eq!(summary(None).real_total_tokens, 258);
    }

    #[test]
    fn generic_bridge_dedup_works_for_multiple_app_pairs_and_scopes() {
        let tmp = tempdir().unwrap();
        let paths = Paths::new(tmp.path().join("home"), tmp.path().join("data"));
        let pi_root = paths.tool_root(ToolId::Pi);
        let db = UsageDb::open(&paths).unwrap();
        let summary = |app| db.get_usage_summary(None, None, app, None, None).unwrap();

        // 1. Test declarative adapter for Pi -> Antigravity
        fs::create_dir_all(pi_root.join("sessions")).unwrap();
        fs::write(
            pi_root.join("sessions/pi-bridge.jsonl"),
            concat!(
                r#"{"type":"session","id":"pi-b1"}"#, "\n",
                r#"{"type":"message","id":"m1","timestamp":1800001030,"message":{"role":"assistant","api":"agy-bridge","provider":"antigravity","model":"gemini-4-neon","timestamp":1800001001000,"usage":{"input":500,"output":50}}}"#, "\n",
            ),
        )
        .unwrap();
        let native = paths.home.join(".gemini/antigravity-cli/brain/agy-from-pi/.system_generated/logs");
        fs::create_dir_all(&native).unwrap();
        fs::write(
            native.join("transcript.jsonl"),
            r#"{"step_index":1,"created_at":1800001015,"model":"Gemini 4 Neon","input_tokens":120,"output_tokens":30}"#,
        )
        .unwrap();
        let pi_map = pi_root.join("antigravity-bridge/sessions.json");
        fs::create_dir_all(pi_map.parent().unwrap()).unwrap();
        fs::write(&pi_map, r#"{"sid:pi-b1":{"conversationId":"agy-from-pi"}}"#).unwrap();

        db.sync_session_usage(&paths).unwrap();
        // Combined ("all") deduplicates Pi's 550 estimate in favor of agy's 150
        assert_eq!(summary(Some("all")).real_total_tokens, 150);
        // Individual tool views keep their own raw counts
        assert_eq!(summary(Some("pi")).real_total_tokens, 550);
        assert_eq!(summary(Some("agy")).real_total_tokens, 150);

        // 2. Test arbitrary non-hardcoded bridge pair (e.g. pi -> claude) directly in usage_bridge_* tables
        let conn = db.connect().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, request_model, input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens, status_code, session_id, data_source, created_at)
             VALUES ('req-pi-claude', '_pi_session', 'pi', 'claude-sonnet', 'claude-sonnet', 400, 100, 0, 0, 200, 'pi-s2', 'pi_session', 1800002030),
                    ('req-claude-native', '_session', 'claude', 'claude-sonnet', 'claude-sonnet', 80, 20, 0, 0, 200, 'claude-s2', 'claude_session', 1800002010)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO usage_bridge_bindings (parent_app, parent_session, child_app, child_session) VALUES ('pi', 'pi-s2', 'claude', 'claude-s2')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO usage_bridge_turns (request_id, parent_app, child_app, started_at) VALUES ('req-pi-claude', 'pi', 'claude', 1800002000)",
            [],
        )
        .unwrap();

        // With all apps visible: 150 (agy) + 100 (claude native) = 250
        assert_eq!(summary(Some("all")).real_total_tokens, 250);
        // When allowed_apps only includes pi & agy (claude hidden), pi's 500 record must be preserved: 150 + 500 = 650
        let without_claude = vec!["pi".to_string(), "agy".to_string()];
        assert_eq!(
            db.get_usage_summary_scoped(None, None, None, Some(&without_claude), None, None)
                .unwrap()
                .real_total_tokens,
            650
        );
    }

    #[test]
    fn test_pi_sessions_rfc3339_fork_dedup_and_incremental_append() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        let pi_dir = home.join(".pi").join("agent").join("sessions").join("proj-alpha");
        let fold_dir = pi_dir.join("context-fold");
        fs::create_dir_all(&fold_dir).unwrap();

        let parent_file = pi_dir.join("001-parent.jsonl");
        let parent_lines = concat!(
            r#"{"type":"session","version":1,"id":"pi-sess-1","timestamp":"2026-11-14T10:00:00Z","cwd":"D:/work"}"#, "\n",
            r#"{"type":"message","id":"entry-a","timestamp":"2026-11-14T10:01:00Z","message":{"role":"assistant","provider":"openrouter","model":"anthropic/claude-sonnet-4-6","responseModel":"claude-sonnet-4-6-20260205","stopReason":"stop","usage":{"input":1000,"output":250,"cacheRead":400,"cacheWrite":100,"cost":{"input":0.003,"output":0.00375,"cacheRead":0.00012,"cacheWrite":0.000375,"total":0.007245}}}}"#, "\n",
            r#"{"type":"message","id":"entry-b","timestamp":"2026-11-14T10:02:00Z","message":{"role":"toolResult","toolName":"task","provider":"openrouter","model":"gpt-4o","usage":{"input":500,"output":50,"cacheRead":0,"cacheWrite":0}}}"#, "\n",
            r#"{"type":"compaction","id":"entry-c","timestamp":1794650600000,"usage":{"input":200,"output":40,"cacheRead":0,"cacheWrite":0}}"#, "\n",
            r#"{"type":"branch_summary","id":"entry-d","timestamp":"2026-11-14T10:04:00Z","usage":{"input":150,"output":30,"cacheRead":0,"cacheWrite":0}}"#, "\n",
        );
        fs::write(&parent_file, parent_lines).unwrap();

        // Ignored helper subdirectory
        fs::write(fold_dir.join("ignored.jsonl"), parent_lines).unwrap();

        // Forked Pi session repeating entry-a even with a rewritten entry id!
        let fork_file = pi_dir.join("002-fork.jsonl");
        let fork_lines = format!(
            "{}\n{}\n{}\n",
            r#"{"type":"session","version":1,"id":"pi-sess-fork","parentSession":"001-parent.jsonl","timestamp":"2026-11-14T10:05:00Z"}"#,
            r#"{"type":"message","id":"rewritten-entry-a","timestamp":"2026-11-14T10:01:00Z","message":{"role":"assistant","provider":"openrouter","model":"anthropic/claude-sonnet-4-6","stopReason":"stop","usage":{"input":1000,"output":250,"cacheRead":400,"cacheWrite":100,"cost":{"total":0.007245}}}}"#,
            r#"{"type":"message","id":"entry-new-on-fork","timestamp":"2026-11-14T10:06:00Z","message":{"role":"assistant","provider":"openrouter","model":"claude-sonnet-4-6","stopReason":"aborted","errorMessage":"user cancel","usage":{"input":300,"output":20,"cacheRead":0,"cacheWrite":0}}}"#,
        );
        fs::write(&fork_file, fork_lines).unwrap();

        let rep = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep.imported, 5, "Expected 4 Pi parent + 1 Pi fork new = 5");
        assert!(rep.skipped >= 1, "Forked repeat entry should be skipped");

        let conn = db.connect().unwrap();
        let pi_sum = db
            .get_usage_summary(None, None, Some("pi"), None, None)
            .unwrap();
        assert_eq!(pi_sum.total_requests, 5);
        // Verify RFC3339 timestamp parsed cleanly (not fallback current date) and `model` vs `request_model` match cc-switch
        let (ts, actual_m): (i64, String) = conn
            .query_row(
                "SELECT created_at, model FROM proxy_request_logs WHERE app_type='pi' AND request_model='anthropic/claude-sonnet-4-6'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(ts, 1794650460, "2026-11-14T10:01:00Z == 1794650460");
        assert_eq!(actual_m, "claude-sonnet-4-6-20260205");

        // Verify explicit cost honored & aborted recorded with 499
        let aborted_status: i64 = conn
            .query_row(
                "SELECT status_code FROM proxy_request_logs WHERE app_type='pi' AND error_message='user cancel'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(aborted_status, 499);

        // Incremental append to parent_file even keeping same timestamp or new line
        let mut f = std::fs::OpenOptions::new().append(true).open(&parent_file).unwrap();
        use std::io::Write;
        writeln!(
            f,
            "{}",
            r#"{"type":"message","id":"entry-e","timestamp":"2026-11-14T10:07:00Z","message":{"role":"assistant","provider":"openrouter","model":"gpt-4o","usage":{"input":400,"output":80,"cacheRead":0,"cacheWrite":0}}}"#
        )
        .unwrap();
        drop(f);

        let rep2 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep2.imported, 1, "Appended entry should import incrementally");
    }

    #[test]
    fn test_claude_streaming_subagents_and_legacy_dedup() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        // Pre-seed an older `claude:msg-legacy` row (simulating older aitoolplus version)
        {
            let conn = db.connect().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, input_tokens, output_tokens, total_cost_usd, status_code, created_at, data_source)
                 VALUES ('claude:msg-legacy', '_session', 'claude', 'claude-sonnet-4-6', 100, 10, '0.000450', 200, 1794650000, 'session_log')",
                [],
            )
            .unwrap();
        }

        let proj = home.join(".claude").join("projects").join("proj-x");
        let wf = proj.join("sess-1").join("subagents").join("workflows").join("wf_01");
        fs::create_dir_all(&wf).unwrap();

        fs::write(
            proj.join("sess-1.jsonl"),
            concat!(
                // Legacy partial row upgraded from 10 -> 90 output tokens, without creating duplicate `session:msg-legacy`
                r#"{"type":"assistant","sessionId":"sess-1","timestamp":"2026-11-14T09:53:20Z","message":{"id":"msg-legacy","model":"claude-sonnet-4-6","stop_reason":"end_turn","usage":{"input_tokens":100,"output_tokens":90,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#, "\n",
                // Skipped synthetic & API error
                r#"{"type":"assistant","sessionId":"sess-1","timestamp":"2026-11-14T09:54:00Z","message":{"id":"msg-syn","model":"<synthetic>","usage":{"input_tokens":10,"output_tokens":10}}}"#, "\n",
                // Streaming partial followed by final chunk with 1h cache creation
                r#"{"type":"assistant","sessionId":"sess-1","timestamp":"2026-11-14T09:55:00Z","message":{"id":"msg-stream","model":"claude-sonnet-4-6","stop_reason":null,"usage":{"input_tokens":1000,"output_tokens":5,"cache_read_input_tokens":0,"cache_creation_input_tokens":1000}}}"#, "\n",
                r#"{"type":"assistant","sessionId":"sess-1","timestamp":"2026-11-14T09:55:05Z","message":{"id":"msg-stream","model":"claude-sonnet-4-6","stop_reason":"end_turn","usage":{"input_tokens":1000,"output_tokens":200,"cache_read_input_tokens":500,"cache_creation_input_tokens":1000,"cache_creation":{"ephemeral_1h_input_tokens":1000}}}}"#, "\n",
            ),
        )
        .unwrap();

        // Workflow subagent log
        fs::write(
            wf.join("agent-1.jsonl"),
            concat!(
                r#"{"type":"assistant","sessionId":"sess-1","timestamp":"2026-11-14T09:56:00Z","message":{"id":"msg-sub","model":"claude-sonnet-4-6","stop_reason":"end_turn","usage":{"input_tokens":200,"output_tokens":40,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#, "\n",
            ),
        )
        .unwrap();

        let rep = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep.imported, 2, "msg-stream + msg-sub imported; msg-legacy updated in place");

        let conn = db.connect().unwrap();
        let claude_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM proxy_request_logs WHERE app_type='claude'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(claude_count, 3, "No duplicate row for claude:msg-legacy vs session:msg-legacy");

        let updated_out: i64 = conn
            .query_row("SELECT output_tokens FROM proxy_request_logs WHERE request_id='claude:msg-legacy'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(updated_out, 90);

        // Verify 1h cache creation tier (1.6x * 3.75 = 6.00 per M):
        // inp: 1000*3/1M=0.003, out: 200*15/1M=0.003, cr: 500*0.3/1M=0.00015, cc_1h: 1000*3.75*1.6/1M=0.006 -> 0.012150
        let stream_cost: String = conn
            .query_row("SELECT total_cost_usd FROM proxy_request_logs WHERE request_id='session:msg-stream'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stream_cost, "0.012150");
    }

    #[test]
    fn test_codex_delta_cached_subtraction_and_fork_replay() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        let parent_uuid = "01a05c2c-d4b7-7e72-97a3-a4c70ec59855";
        let child_uuid = "01a05c2c-d4b7-7e72-97a3-a4c70ec59999";
        let codex_dir = home.join(".codex").join("sessions").join("2026").join("11").join("14");
        fs::create_dir_all(&codex_dir).unwrap();

        let parent_path = codex_dir.join(format!("rollout-2026-11-14T10-00-00-{parent_uuid}.jsonl"));
        fs::write(
            &parent_path,
            concat!(
                r#"{"timestamp":"2026-11-14T10:00:00Z","type":"session_meta","payload":{"id":"01a05c2c-d4b7-7e72-97a3-a4c70ec59855"}}"#, "\n",
                r#"{"timestamp":"2026-11-14T10:00:01Z","type":"turn_context","payload":{"model":"gpt-4o"}}"#, "\n",
                // Turn 1: total input=1000 (cached=400 -> fresh=600), output=100
                r#"{"timestamp":"2026-11-14T10:00:05Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":400,"output_tokens":100}}}}"#, "\n",
                // Duplicate UI snapshot with identical totals -> must be skipped
                r#"{"timestamp":"2026-11-14T10:00:06Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":400,"output_tokens":100}}}}"#, "\n",
                // Turn 2: total input=1800 (delta input=800, delta cached=300 -> fresh=500), delta output=50
                r#"{"timestamp":"2026-11-14T10:00:10Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1800,"cached_input_tokens":700,"output_tokens":150}}}}"#, "\n",
            ),
        )
        .unwrap();

        // Child rollout forked at 10:00:08 -> inherits turn 1 replay, plus adds own turn
        let child_path = codex_dir.join(format!("rollout-2026-11-14T10-00-08-{child_uuid}.jsonl"));
        fs::write(
            &child_path,
            concat!(
                r#"{"timestamp":"2026-11-14T10:00:08Z","type":"session_meta","payload":{"id":"01a05c2c-d4b7-7e72-97a3-a4c70ec59999","forked_from_id":"01a05c2c-d4b7-7e72-97a3-a4c70ec59855"}}"#, "\n",
                r#"{"timestamp":"2026-11-14T10:00:08Z","type":"turn_context","payload":{"model":"gpt-4o"}}"#, "\n",
                r#"{"timestamp":"2026-11-14T10:00:08Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":400,"output_tokens":100}}}}"#, "\n",
                r#"{"timestamp":"2026-11-14T10:00:20Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1400,"cached_input_tokens":600,"output_tokens":120}}}}"#, "\n",
            ),
        )
        .unwrap();

        let rep = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep.imported, 3, "2 parent turns + 1 non-replayed child turn");

        let sum = db.get_usage_summary(None, None, Some("codex"), None, None).unwrap();
        // Turn 1 fresh=600, Turn 2 fresh=500, Child turn fresh=200 => total fresh=1300; cached=400+300+200=900; output=100+50+20=170
        assert_eq!(sum.total_input_tokens, 1300);
        assert_eq!(sum.total_cache_read_tokens, 900);
        assert_eq!(sum.total_output_tokens, 170);
    }

    #[test]
    fn test_all_remaining_agents_ingestion_and_dedup() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        // 1. OpenCode SQLite DB
        let oc_dir = home.join(".local").join("share").join("opencode");
        fs::create_dir_all(&oc_dir).unwrap();
        let oc_db = oc_dir.join("opencode.db");
        {
            let oc_conn = Connection::open(&oc_db).unwrap();
            oc_conn
                .execute(
                    "CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT)",
                    [],
                )
                .unwrap();
            oc_conn
                .execute(
                    "INSERT INTO message VALUES ('oc-m1', 'oc-s1', 1794651000000, ?)",
                    params![r#"{"role":"assistant","providerID":"deepseek","modelID":"deepseek-chat","cost":0.0025,"time":{"created":1794651000000,"completed":1794651005000},"tokens":{"input":500,"output":80,"reasoning":20,"cache":{"read":100,"write":0}}}"#],
                )
                .unwrap();
        }

        // 3. Grok updates.jsonl (plus skipped subagents dir)
        let grok_sess = home.join(".grok").join("sessions").join("grok-s1");
        let grok_sub = grok_sess.join("subagents");
        fs::create_dir_all(&grok_sub).unwrap();
        let grok_line = r#"{"type":"_x.ai/session/update","timestamp":"2026-11-14T08:10:00Z","update":{"type":"turn_completed","turnId":"t1","modelUsage":{"grok-3":{"inputTokens":1000,"cachedInputTokens":300,"outputTokens":100,"reasoningTokens":20,"costUsdTicks":12300000}}}}"#;
        fs::write(grok_sess.join("updates.jsonl"), format!("{grok_line}\n")).unwrap();
        fs::write(grok_sub.join("updates.jsonl"), format!("{grok_line}\n")).unwrap();

        // 4. Kimi
        let kimi_sess = home.join(".kimi").join("sessions").join("kimi-s1");
        fs::create_dir_all(&kimi_sess).unwrap();
        fs::write(
            kimi_sess.join("wire.jsonl"),
            r#"{"id":"k1","timestamp":"2026-11-14T08:15:00Z","model":"kimi-k2.5","token_usage":{"input_other":400,"output":50,"input_cache_read":100,"input_cache_creation":0}}"#,
        )
        .unwrap();

        // 5. OpenClaw
        let claw_sess = home.join(".openclaw").join("agents").join("main").join("sessions");
        fs::create_dir_all(&claw_sess).unwrap();
        fs::write(
            claw_sess.join("claw-1.jsonl"),
            concat!(
                r#"{"type":"session","id":"claw-s1"}"#, "\n",
                r#"{"id":"c1","timestamp":"2026-11-14T08:20:00Z","message":{"role":"assistant","provider":"openai","model":"gpt-4o","usage":{"input":200,"output":40,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.001}}}}"#, "\n",
            ),
        )
        .unwrap();

        // 6. Hermes state.db
        let hermes_dir = home.join(".hermes");
        fs::create_dir_all(&hermes_dir).unwrap();
        {
            let h_conn = Connection::open(hermes_dir.join("state.db")).unwrap();
            h_conn
                .execute(
                    "CREATE TABLE sessions (id TEXT PRIMARY KEY, model TEXT, input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, estimated_cost_usd REAL, started_at INTEGER)",
                    [],
                )
                .unwrap();
            h_conn
                .execute(
                    "INSERT INTO sessions VALUES ('h-s1', 'deepseek-chat', 600, 120, 50, 0, 0.0015, 1794652000)",
                    [],
                )
                .unwrap();
        }

        // 7. Dsh
        let dsh_dir = home.join(".dsh").join("sessions");
        fs::create_dir_all(&dsh_dir).unwrap();
        fs::write(
            dsh_dir.join("dsh-1.jsonl"),
            r#"{"id":"d1","model":"deepseek-chat","timestamp":"2026-11-14T08:30:00Z","usage":{"prompt_tokens":300,"completion_tokens":60,"prompt_cache_hit_tokens":40}}"#,
        )
        .unwrap();

        let rep = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep.imported, 6, "1 OpenCode + 1 Grok + 1 Kimi + 1 OpenClaw + 1 Hermes + 1 Dsh = 6");

        let oc = db.get_usage_summary(None, None, Some("opencode"), None, None).unwrap();
        assert_eq!(oc.total_requests, 1);
        assert_eq!(oc.total_cost, "0.002500");

        let grok = db.get_usage_summary(None, None, Some("grok"), None, None).unwrap();
        assert_eq!(grok.total_requests, 1);
        assert_eq!(grok.total_input_tokens, 700);
        assert_eq!(grok.total_output_tokens, 100);
        assert_eq!(grok.total_cost, "0.001230");

        for app in ["kimi", "openclaw", "hermes", "dsh"] {
            let s = db.get_usage_summary(None, None, Some(app), None, None).unwrap();
            assert_eq!(s.total_requests, 1, "Expected 1 row for {app}");
        }
    }

    fn encode_varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return out;
            }
            out.push(b | 0x80);
        }
    }

    fn pb_field_varint(num: u64, val: u64) -> Vec<u8> {
        let mut out = encode_varint(num << 3);
        out.extend(encode_varint(val));
        out
    }

    fn pb_field_bytes(num: u64, data: &[u8]) -> Vec<u8> {
        let mut out = encode_varint((num << 3) | 2);
        out.extend(encode_varint(data.len() as u64));
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn sync_session_usage_handles_v2_and_updated_agent_formats() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let app_data = dir.path().join("app");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&app_data).unwrap();
        let paths = Paths::new(&home, &app_data);
        let db = UsageDb::open(&paths).unwrap();

        // 1. Grok unified.jsonl (Grok >= 0.2)
        let grok_logs = home.join(".grok").join("logs");
        fs::create_dir_all(&grok_logs).unwrap();
        fs::write(
            grok_logs.join("unified.jsonl"),
            r#"{"msg":"shell.turn.inference_done","sid":"grok-u1","timestamp":"2026-11-14T09:00:00Z","ctx":{"prompt_tokens":1000,"cached_prompt_tokens":200,"completion_tokens":150,"reasoning_tokens":30,"loop_index":0,"attempts":1,"model":"grok-4"}}"#,
        )
        .unwrap();

        // 2. OpenCode V2 (upgraded DB having BOTH old `message` and live `session_v2`/`session_message` with type column, no role in JSON)
        let oc_dir = home.join(".local").join("share").join("opencode");
        fs::create_dir_all(&oc_dir).unwrap();
        {
            let oc_conn = Connection::open(oc_dir.join("opencode.db")).unwrap();
            oc_conn
                .execute_batch(
                    "CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
                     INSERT INTO message VALUES ('old-v1', 's-old', 1794650000000, '{\"role\":\"assistant\",\"modelID\":\"old\",\"tokens\":{\"input\":10,\"output\":5,\"reasoning\":0,\"cache\":{\"read\":0,\"write\":0}}}');
                     CREATE TABLE session_v2 (id TEXT PRIMARY KEY, fork_session_id TEXT, time_created INTEGER);
                     CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, type TEXT, data TEXT);
                     INSERT INTO session_v2 VALUES ('oc-s2', NULL, 1794650000000);
                     INSERT INTO session_message VALUES ('oc-m2', 'oc-s2', 1794651000000, 'assistant', '{\"providerID\":\"openai\",\"modelID\":\"gpt-5\",\"time\":{\"created\":1794651000000,\"completed\":1794651002000},\"tokens\":{\"input\":400,\"output\":80,\"reasoning\":10,\"cache\":{\"read\":50,\"write\":0}}}');",
                )
                .unwrap();
        }

        // 3. Kimi Code (`usage.record` + `trees/*.jsonl`) & SubagentEvent
        let kimi_tree = home.join(".kimi-code").join("sessions").join("kimi-s2").join("trees");
        fs::create_dir_all(&kimi_tree).unwrap();
        fs::write(
            kimi_tree.join("main.jsonl"),
            r#"{"type":"usage.record","record":{"messageId":"km-1","time":"2026-11-14T09:05:00Z","model":{"model":"kimi-k2","provider":"moonshot"},"usage":{"inputOther":300,"output":45,"inputCacheRead":50,"inputCacheCreation":10}}}"#,
        )
        .unwrap();

        // 4. OpenClaw SQLite `transcript_events` under `agents/main/agent/openclaw-agent.sqlite`
        let oc_agent_dir = home.join(".openclaw").join("agents").join("main").join("agent");
        fs::create_dir_all(&oc_agent_dir).unwrap();
        {
            let claw_conn = Connection::open(oc_agent_dir.join("openclaw-agent.sqlite")).unwrap();
            claw_conn
                .execute_batch(
                    "CREATE TABLE transcript_events (session_id TEXT, seq INTEGER, event_json TEXT, created_at INTEGER);
                     INSERT INTO transcript_events VALUES ('claw-db-1', 1, '{\"id\":\"ev-1\",\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"provider\":\"anthropic\",\"model\":\"claude-sonnet-4\",\"usage\":{\"input\":250,\"output\":55,\"cacheRead\":25,\"cacheWrite\":0}}}', 1794652000000);",
                )
                .unwrap();
        }

        // 5. Hermes `session_model_usage` + `profiles/work/state.db`
        let hermes_profile = home.join(".hermes").join("profiles").join("work");
        fs::create_dir_all(&hermes_profile).unwrap();
        {
            let h_conn = Connection::open(hermes_profile.join("state.db")).unwrap();
            h_conn
                .execute_batch(
                    "CREATE TABLE sessions (id TEXT PRIMARY KEY, model TEXT, input_tokens INTEGER, output_tokens INTEGER);
                     CREATE TABLE session_model_usage (session_id TEXT, model TEXT, input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, api_call_count INTEGER, actual_cost_usd REAL, estimated_cost_usd REAL, billing_provider TEXT, billing_base_url TEXT, billing_mode TEXT, task TEXT, cost_status TEXT, first_seen INTEGER, last_seen INTEGER);
                     INSERT INTO session_model_usage VALUES ('hs-1', 'qwen3-coder', 900, 180, 100, 0, 2, 0.0042, 0.0, 'openrouter', '', '', '', 'actual', 1794652500, 1794652600);",
                )
                .unwrap();
        }

        // 6. Dsh real event schema + `session.v2.jsonl` generation selection + `session/end-seed` fork cutoff
        let dsh_sess_dir = home.join(".dsh").join("sessions").join("dsh-uuid-1");
        fs::create_dir_all(&dsh_sess_dir).unwrap();
        fs::write(
            dsh_sess_dir.join("session.jsonl"),
            "{\"type\":\"session\",\"id\":\"dsh-old\",\"version\":0}\n{\"type\":\"assistant/message\",\"time\":\"2026-11-14T09:10:00Z\",\"data\":{\"id\":\"old-gen\",\"usage\":{\"inputTokens\":9999,\"outputTokens\":9999}}}\n",
        )
        .unwrap();
        fs::write(
            dsh_sess_dir.join("session.v2.jsonl"),
            concat!(
                "{\"type\":\"session\",\"id\":\"dsh-uuid-1\",\"version\":2,\"parentSession\":\"../parent/session.v2.jsonl\"}\n",
                "{\"type\":\"assistant/message\",\"surfaceOp\":\"append\",\"time\":\"2026-11-14T09:09:00Z\",\"data\":{\"id\":\"inherited-1\",\"message\":{\"source\":{\"model\":\"deepseek-reasoner\",\"provider\":\"deepseek\"}},\"usage\":{\"inputTokens\":5000,\"outputTokens\":500}}}\n",
                "{\"type\":\"session/end-seed\",\"data\":{\"inherited\":true}}\n",
                "{\"type\":\"assistant/message\",\"surfaceOp\":\"append\",\"time\":\"2026-11-14T09:11:00Z\",\"data\":{\"id\":\"child-1\",\"message\":{\"source\":{\"model\":\"deepseek-reasoner\",\"provider\":\"deepseek\"}},\"usage\":{\"inputTokens\":320,\"outputTokens\":85,\"cacheReadTokens\":60,\"cacheWriteTokens\":0}}}\n",
                "{\"type\":\"assistant/message\",\"surfaceOp\":\"replace\",\"time\":\"2026-11-14T09:12:00Z\",\"data\":{\"id\":\"child-1-replay\",\"usage\":{\"inputTokens\":320,\"outputTokens\":85}}}\n"
            ),
        )
        .unwrap();

        // 7. Antigravity conversations/<uuid>.db protobuf fallback
        let agy_conv = home.join(".gemini").join("antigravity-ide").join("conversations");
        fs::create_dir_all(&agy_conv).unwrap();
        {
            let tokens = [
                pb_field_varint(2, 1200),
                pb_field_varint(3, 400),
                pb_field_varint(5, 300),
                pb_field_varint(9, 150),
                pb_field_varint(10, 250),
            ]
            .concat();
            let ts_inner = pb_field_varint(1, 1_794_653_000);
            let ts_outer = pb_field_bytes(4, &ts_inner);
            let gen_msg = [
                pb_field_bytes(19, b"Gemini 4 IDE (High)"),
                pb_field_bytes(4, &tokens),
                pb_field_bytes(9, &ts_outer),
            ]
            .concat();
            let outer_blob = pb_field_bytes(1, &gen_msg);
            let agy_conn = Connection::open(agy_conv.join("agy-ide-uuid-1.db")).unwrap();
            agy_conn
                .execute_batch(
                    "CREATE TABLE steps (idx INTEGER PRIMARY KEY, metadata BLOB);
                     CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);",
                )
                .unwrap();
            agy_conn
                .execute("INSERT INTO gen_metadata (idx, data) VALUES (0, ?1)", params![outer_blob])
                .unwrap();
        }

        // 8. Claude Desktop audit.jsonl fallback (when no sibling .claude/projects transcript covers it)
        let cd_space = home
            .join(".config")
            .join("Claude")
            .join("local-agent-mode-sessions")
            .join("proj")
            .join("space-1");
        fs::create_dir_all(&cd_space).unwrap();
        fs::write(
            cd_space.join("audit.jsonl"),
            r#"{"type":"result","uuid":"cd-audit-1","session_id":"cd-s1","timestamp":"2026-11-14T09:15:00Z","total_cost_usd":0.0033,"modelUsage":{"claude-sonnet-4":{}},"usage":{"input_tokens":450,"output_tokens":95,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}"#,
        )
        .unwrap();

        let rep = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep.imported, 8, "1 Grok + 1 OpenCode V2 + 1 Kimi Tree + 1 OpenClaw DB + 1 Hermes Profile + 1 Dsh + 1 Agy DB + 1 ClaudeDesktop audit");

        let grok = db.get_usage_summary(None, None, Some("grok"), None, None).unwrap();
        assert_eq!(grok.total_input_tokens, 800); // 1000 - 200 cached
        assert_eq!(grok.total_output_tokens, 150);
        assert_eq!(grok.total_cache_read_tokens, 200);

        let oc = db.get_usage_summary(None, None, Some("opencode"), None, None).unwrap();
        assert_eq!(oc.total_requests, 1);
        assert_eq!(oc.total_input_tokens, 400);
        assert_eq!(oc.total_output_tokens, 90);

        let kimi = db.get_usage_summary(None, None, Some("kimi"), None, None).unwrap();
        assert_eq!(kimi.total_requests, 1);
        assert_eq!(kimi.total_input_tokens, 300);

        let claw = db.get_usage_summary(None, None, Some("openclaw"), None, None).unwrap();
        assert_eq!(claw.total_requests, 1);
        assert_eq!(claw.total_input_tokens, 250);

        let hermes = db.get_usage_summary(None, None, Some("hermes"), None, None).unwrap();
        assert_eq!(hermes.total_requests, 1);
        assert_eq!(hermes.total_input_tokens, 900);
        assert_eq!(hermes.total_cost, "0.004200");

        let dsh = db.get_usage_summary(None, None, Some("dsh"), None, None).unwrap();
        assert_eq!(dsh.total_requests, 1);
        assert_eq!(dsh.total_input_tokens, 320);
        assert_eq!(dsh.total_output_tokens, 85);

        let agy = db.get_usage_summary(None, None, Some("agy"), None, None).unwrap();
        assert_eq!(agy.total_requests, 1);
        assert_eq!(agy.total_input_tokens, 1200);
        assert_eq!(agy.total_output_tokens, 250); // exact response size
        assert_eq!(agy.total_cache_read_tokens, 300);

        let cd = db.get_usage_summary(None, None, Some("claude_desktop"), None, None).unwrap();
        assert_eq!(cd.total_requests, 1);
        assert_eq!(cd.total_cost, "0.003300");
    }

    #[test]
    fn test_antigravity_display_model_pricing_orchestrator_native_repair_and_backfill() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let app_data = dir.path().join("app");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&app_data).unwrap();
        let paths = Paths::new(&home, &app_data);
        let db = UsageDb::open(&paths).unwrap();

        let agy_root = home.join(".gemini").join("antigravity-cli");
        let cid = "agy-fix-uuid-1";
        let logs_dir = agy_root.join("brain").join(cid).join(".system_generated").join("logs");
        let conv_dir = agy_root.join("conversations");
        fs::create_dir_all(&logs_dir).unwrap();
        fs::create_dir_all(&conv_dir).unwrap();

        // Write companion conversations/<cid>.db resolving Orchestrator step 3 -> gemini-4-carbon
        // and subagent/worker step 4 -> gemini-4-hydrogen (from gemini-flash-worker-agy).
        {
            let step3_ref = pb_field_varint(3, 0);
            let step3_meta = pb_field_bytes(20, &step3_ref);
            let step4_ref = pb_field_varint(3, 1);
            let step4_meta = pb_field_bytes(20, &step4_ref);
            let gen0_resp = pb_field_bytes(19, b"gemini-pro-orchestrator");
            let gen0_data = pb_field_bytes(1, &gen0_resp);
            let gen1_resp = pb_field_bytes(19, b"gemini-flash-worker-agy");
            let gen1_data = pb_field_bytes(1, &gen1_resp);

            let agy_conn = Connection::open(conv_dir.join(format!("{cid}.db"))).unwrap();
            agy_conn
                .execute_batch(
                    "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, metadata BLOB);
                     CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);",
                )
                .unwrap();
            agy_conn
                .execute("INSERT INTO steps VALUES (3, 15, ?1)", params![step3_meta])
                .unwrap();
            agy_conn
                .execute("INSERT INTO steps VALUES (4, 15, ?1)", params![step4_meta])
                .unwrap();
            agy_conn
                .execute("INSERT INTO gen_metadata VALUES (0, ?1)", params![gen0_data])
                .unwrap();
            agy_conn
                .execute("INSERT INTO gen_metadata VALUES (1, ?1)", params![gen1_data])
                .unwrap();
        }

        // Write transcript with:
        // - Step 1: USER_INPUT switching to Gemini 4 Hydrogen (XHigh)
        // - Step 2: GENERIC tool result containing source code `changed setting \`Model Selection\` from X to Y` (MUST NOT corrupt model!)
        // - Step 2 also logs PLANNER_RESPONSE tokens under Gemini 4 Hydrogen (XHigh)
        // - Step 3: USER_INPUT switching to Orchestrator (Carbon) -> PLANNER_RESPONSE resolved via native DB to gemini-4-carbon
        // - Step 4: USER_INPUT switching to Gemini 4 Neon (High) -> PLANNER_RESPONSE (wait: put step 4 BEFORE Neon switch or test Neon on step 5)
        let transcript_path = logs_dir.join("transcript_full.jsonl");
        fs::write(
            &transcript_path,
            concat!(
                r#"{"step_index":1,"type":"USER_INPUT","content":"The user changed setting `Model Selection` from Gemini 4 Argon (High) to Gemini 4 Hydrogen (XHigh). No need to comment on this change","created_at":"2026-11-18T10:00:00Z"}"#, "\n",
                r#"{"step_index":2,"type":"GENERIC","content":"line 2270: if let Some(idx) = content.find(\"Model Selection` from \") { let rest = \" to \" + fake; }","created_at":"2026-11-18T10:00:01Z"}"#, "\n",
                r#"{"step_index":2,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1000000,"output_tokens":100000,"cache_read_tokens":0,"created_at":"2026-11-18T10:00:02Z"}"#, "\n",
                r#"{"step_index":3,"type":"USER_INPUT","content":"The user changed setting `Model Selection` from Gemini 4 Hydrogen (XHigh) to Orchestrator (Carbon). No need to comment","created_at":"2026-11-18T10:00:03Z"}"#, "\n",
                r#"{"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1000000,"output_tokens":100000,"cache_read_tokens":0,"created_at":"2026-11-18T10:00:04Z"}"#, "\n",
                r#"{"step_index":5,"type":"USER_INPUT","content":"The user changed setting `Model Selection` from Orchestrator (Carbon) to Gemini 4 Neon (High). No need to comment","created_at":"2026-11-18T10:00:05Z"}"#, "\n",
                r#"{"step_index":5,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1000000,"output_tokens":100000,"cache_read_tokens":0,"created_at":"2026-11-18T10:00:06Z"}"#, "\n"
            ),
        )
        .unwrap();

        // Seed a corrupted historical row (`step_index:2`) & zero-cost orchestrator row (`step_index:3`)
        // to simulate existing v0.1.27 DB state and confirm re-sync repairs them automatically!
        {
            let conn = db.connect().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, request_model, input_tokens, output_tokens, total_cost_usd, status_code, session_id, data_source, created_at)
                 VALUES (?1, '_agy_session', 'agy', '\"-{-2110:-fake-code', 'bad code', 1000000, 100000, '0.000000', 200, ?2, 'agy_session', 1794996002)",
                params![format!("agy:{cid}:2"), cid],
            ).unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, request_model, input_tokens, output_tokens, total_cost_usd, status_code, session_id, data_source, created_at)
                 VALUES (?1, '_agy_session', 'agy', 'orchestrator-carbon', 'Orchestrator (Carbon)', 1000000, 100000, '0.000000', 200, ?2, 'agy_session', 1794996004)",
                params![format!("agy:{cid}:3"), cid],
            ).unwrap();
            // Seed another legacy zero-cost row for backfill_missing_usage_costs verification
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, request_model, input_tokens, output_tokens, total_cost_usd, status_code, session_id, data_source, created_at)
                 VALUES ('agy:legacy:zero', '_agy_session', 'agy', 'gemini-4-argon-high', 'Gemini 4 Argon (High)', 1000000, 100000, '0.000000', 200, 'legacy', 'agy_session', 1794996000)",
                [],
            ).unwrap();
        }

        let _ = db.sync_session_usage(&paths).unwrap();

        let agy = db.get_usage_summary(None, None, Some("agy"), None, None).unwrap();
        assert_eq!(agy.total_requests, 4);
        // Expected costs:
        // - Step 2 (Hydrogen: 1.50 in + 7.50*0.1 out = $2.25)
        // - Step 3 (Carbon via native DB: 2.00 in + 10.00*0.1 out = $3.00)
        // - Step 5 (Neon: 3.00 in + 15.00*0.1 out = $4.50)
        // - Legacy backfill (Argon: 2.00 in + 10.00*0.1 out = $3.00)
        // Total = $12.75
        let total: f64 = agy.total_cost.parse().unwrap();
        assert!(
            (total - 12.75).abs() < 0.01,
            "expected $12.75 total Antigravity cost across repaired + backfilled rows, got ${total} ({:?})",
            db.get_model_stats(None, None, Some("agy"), None, None).unwrap()
        );
    }

    #[test]
    fn test_opencode_v2_nested_model_id_and_compaction_repair() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        let oc_dir = home.join(".local").join("share").join("opencode");
        fs::create_dir_all(&oc_dir).unwrap();
        let oc_db = oc_dir.join("opencode.db");
        {
            let oc_conn = Connection::open(&oc_db).unwrap();
            oc_conn
                .execute_batch(
                    "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, title TEXT, directory TEXT, time_created INTEGER, time_updated INTEGER);
                     CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, seq INTEGER, type TEXT, time_created INTEGER, data TEXT);",
                )
                .unwrap();
            // Seed exact real OpenCode 2.0 `model: { id, providerID }` assistant + compaction + unfinished rows
            oc_conn
                .execute(
                    "INSERT INTO session_message VALUES ('msg_oc_done', 'ses_v2', 1, 'assistant', 1794651000000, ?)",
                    params![r#"{"model":{"id":"gpt-6.2-astra","providerID":"4b985aaf-e2e7-446d-a086-0c5433b9aa63","variant":"default"},"completed":1794651005000,"tokens":{"input":8513,"output":13,"reasoning":0,"cache":{"read":16512,"write":0}}}"#],
                )
                .unwrap();
            oc_conn
                .execute(
                    "INSERT INTO session_message VALUES ('msg_oc_compact', 'ses_v2', 2, 'compaction', 1794651010000, ?)",
                    params![r#"{"model":{"id":"gpt-6.2-astra","providerID":"4b985aaf-e2e7-446d-a086-0c5433b9aa63"},"status":"completed","tokens":{"input":1000,"output":200,"reasoning":0,"cache":{"read":0,"write":0}}}"#],
                )
                .unwrap();
            oc_conn
                .execute(
                    "INSERT INTO session_message VALUES ('msg_oc_pending', 'ses_v2', 3, 'assistant', 1794651020000, ?)",
                    params![r#"{"model":{"id":"gpt-6.2-astra","providerID":"4b985aaf-e2e7-446d-a086-0c5433b9aa63"},"completed":null,"tokens":{"input":0,"output":0}}"#],
                )
                .unwrap();
        }

        // Seed stale `"unknown"` row for `msg_oc_done` (`opencode:{msg_id}`) to simulate pre-fix DB and verify auto-repair
        {
            let conn = db.connect().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, request_model, input_tokens, output_tokens, total_cost_usd, status_code, session_id, data_source, created_at)
                 VALUES ('opencode:msg_oc_done', '4b985aaf-e2e7-446d-a086-0c5433b9aa63', 'opencode', 'unknown', 'unknown', 8513, 13, '0.000000', 200, 'ses_v2', 'opencode_session', 1794651000)",
                [],
            )
            .unwrap();
        }

        let _ = db.sync_session_usage(&paths).unwrap();
        let models = db
            .get_model_stats(None, None, Some("opencode"), None, None)
            .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].model, "gpt-6.2-astra");
        assert_eq!(models[0].request_count, 2, "assistant + compaction imported, incomplete skipped");

        // Now mark `msg_oc_pending` completed: because incomplete row prevented cursor advance, sync 2 imports it
        {
            let oc_conn = Connection::open(&oc_db).unwrap();
            oc_conn
                .execute(
                    "UPDATE session_message SET data = ?1 WHERE id = 'msg_oc_pending'",
                    params![r#"{"model":{"id":"gpt-6.2-astra","providerID":"4b985aaf-e2e7-446d-a086-0c5433b9aa63"},"completed":1794651025000,"tokens":{"input":500,"output":50,"reasoning":0,"cache":{"read":0,"write":0}}}"#],
                )
                .unwrap();
        }
        let _ = db.sync_session_usage(&paths).unwrap();
        let sum = db
            .get_usage_summary(None, None, Some("opencode"), None, None)
            .unwrap();
        assert_eq!(sum.total_requests, 3);
        assert_eq!(sum.total_input_tokens, 8513 + 1000 + 500);
        assert_eq!(sum.total_output_tokens, 13 + 200 + 50);

        let prov: String = db
            .connect()
            .unwrap()
            .query_row(
                "SELECT provider_id FROM proxy_request_logs WHERE request_id = 'opencode:msg_oc_done'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(prov, "_opencode_session");
    }

    #[test]
    fn test_cc_switch_parity_fixes_all_agents() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        // 1. Codex: `last_token_usage` per `rate_limits.limit_id`
        let codex_dir = home.join(".codex").join("sessions").join("2026").join("11").join("15");
        fs::create_dir_all(&codex_dir).unwrap();
        fs::write(
            codex_dir.join("rollout-2026-11-15T10-00-00-01a05c2c-d4b7-7e72-97a3-a4c70ec59001.jsonl"),
            concat!(
                r#"{"timestamp":"2026-11-15T10:00:00Z","type":"session_meta","payload":{"id":"01a05c2c-d4b7-7e72-97a3-a4c70ec59001"}}"#, "\n",
                r#"{"timestamp":"2026-11-15T10:00:01Z","type":"turn_context","payload":{"info":{"model":"gpt-5.3-codex"}}}"#, "\n",
                r#"{"timestamp":"2026-11-15T10:00:02Z","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":500,"cached_input_tokens":200,"output_tokens":50},"total_token_usage":{"input_tokens":500,"cached_input_tokens":200,"output_tokens":50}},"rate_limits":{"limit_id":"codex"}}}"#, "\n",
                r#"{"timestamp":"2026-11-15T10:00:03Z","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":300,"cached_input_tokens":100,"output_tokens":30},"total_token_usage":{"input_tokens":300,"cached_input_tokens":100,"output_tokens":30}},"rate_limits":{"limit_id":"codex_bengalfox"}}}"#, "\n",
            ),
        )
        .unwrap();

        // 2. Grok: `unified.jsonl` suppressed when `updates.jsonl` covers the session
        let grok_sess = home.join(".grok").join("sessions").join("proj").join("grok-dedup-s1");
        fs::create_dir_all(&grok_sess).unwrap();
        fs::write(
            grok_sess.join("updates.jsonl"),
            concat!(
                r#"{"type":"_x.ai/session/update","timestamp":"2026-11-15T10:05:00Z","update":{"type":"turn_completed","turnId":"t1","modelUsage":{"grok-3":{"inputTokens":600,"cachedInputTokens":100,"outputTokens":40,"reasoningTokens":10}}}}"#, "\n",
            ),
        )
        .unwrap();
        fs::write(
            grok_sess.join("unified.jsonl"),
            r#"{"timestamp":"2026-11-15T10:05:00Z","event":"llm.response.completed","model":"grok-3","usage":{"inputTokens":9999,"outputTokens":999}}"#,
        )
        .unwrap();

        // 3. Kimi: outer envelope timestamp + prompt_tokens cache subtraction
        let kimi_dir = home.join(".kimi").join("sessions").join("h1").join("kimi-outer");
        fs::create_dir_all(&kimi_dir).unwrap();
        fs::write(
            kimi_dir.join("wire.jsonl"),
            r#"{"id":"k-outer-1","timestamp":1760000010,"message":{"type":"StatusUpdate","model":"kimi-k2.5","payload":{"token_usage":{"input_other":250,"output":25,"input_cache_read":50,"input_cache_creation":0}}}}"#,
        )
        .unwrap();

        // 4. OpenClaw SQLite: prefer `transcript_events` ONLY without double-scanning legacy `messages`
        let claw_dir = home.join(".openclaw");
        fs::create_dir_all(&claw_dir).unwrap();
        {
            let claw_conn = Connection::open(claw_dir.join("openclaw-agent.sqlite")).unwrap();
            claw_conn
                .execute_batch(
                    "CREATE TABLE transcript_events (session_id TEXT, seq INTEGER, event_json TEXT, created_at INTEGER);
                     CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT, model TEXT, usage_json TEXT, created_at INTEGER);",
                )
                .unwrap();
            let ev = r#"{"id":"ev1","timestamp":"2026-11-15T10:10:00Z","message":{"role":"assistant","provider":"openai","model":"gpt-4o","usage":{"input":100,"output":20,"cacheRead":10,"cacheWrite":0,"cost":{"input":0.001,"output":0.002,"cacheRead":0.0,"cacheWrite":0.0}}}}"#;
            claw_conn
                .execute("INSERT INTO transcript_events VALUES ('oclaw-1', 1, ?1, 1763201400000)", params![ev])
                .unwrap();
            claw_conn
                .execute(
                    "INSERT INTO messages VALUES ('leg1', 'oclaw-1', 'gpt-4o', '{\"input\":9999,\"output\":999}', 1763201400000)",
                    [],
                )
                .unwrap();
        }

        // 5. Hermes SQLite: `status = 'included'` stays $0 AND `session_model_usage` deletes legacy row
        let hermes_dir = home.join(".hermes");
        fs::create_dir_all(&hermes_dir).unwrap();
        {
            let h_conn = Connection::open(hermes_dir.join("state.db")).unwrap();
            h_conn
                .execute_batch(
                    "CREATE TABLE sessions (id TEXT PRIMARY KEY, title TEXT, model TEXT, input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, estimated_cost_usd REAL, cost_status TEXT, started_at INTEGER);
                     CREATE TABLE session_model_usage (session_id TEXT, model TEXT, input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, estimated_cost_usd REAL, cost_status TEXT);
                     INSERT INTO sessions VALUES ('h-inc', 'Included', 'claude-sonnet-4', 1000, 100, 0, 0, 0.0, 'included', 1763201500);
                     INSERT INTO session_model_usage VALUES ('h-inc', 'claude-sonnet-4', 1000, 100, 0, 0, 0.0, 'included');",
                )
                .unwrap();
        }
        {
            let conn = db.connect().unwrap();
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, input_tokens, output_tokens, total_cost_usd, status_code, session_id, data_source, created_at)
                 VALUES ('hermes_session:h-inc', '_hermes_session', 'hermes', 'claude-sonnet-4', 500, 50, '0.010000', 200, 'h-inc', 'hermes_session', 1763201500)",
                [],
            )
            .unwrap();
            // Seed uncached Claude backfill row (`input_tokens = 1000`, `cache_read = 5000`, `total_cost = 0`)
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens, total_cost_usd, status_code, session_id, data_source, created_at)
                 VALUES ('claude:backfill:test', '_claude_session', 'claude', 'claude-sonnet-4-5-20250929', 1000, 100, 5000, 0, '0.000000', 200, 's-bf', 'claude_session', 1763201600)",
                [],
            )
            .unwrap();
        }

        // 6. DSH `prompt_cache_miss_tokens` -> fresh_input (not cache_creation)
        let dsh_dir = home.join(".dsh").join("sessions").join("dsh-miss");
        fs::create_dir_all(&dsh_dir).unwrap();
        fs::write(
            dsh_dir.join("session.jsonl"),
            r#"{"type":"assistant/message","time":1763201700000,"data":{"message":{"source":{"model":"gpt-5"},"usage":{"prompt_cache_miss_tokens":420,"cached_tokens":180,"completion_tokens":35}}}}"#,
        )
        .unwrap();

        let _ = db.sync_session_usage(&paths).unwrap();

        // Codex: 500-200 + 300-100 = 500 fresh input, 300 cached, 80 output across 2 limit_ids
        let codex_sum = db.get_usage_summary(None, None, Some("codex"), None, None).unwrap();
        assert_eq!(codex_sum.total_requests, 2);
        assert_eq!(codex_sum.total_input_tokens, 500);
        assert_eq!(codex_sum.total_cache_read_tokens, 300);
        assert_eq!(codex_sum.total_output_tokens, 80);

        // Grok: only `updates.jsonl` counted (not unified.jsonl's 9999)
        let grok_sum = db.get_usage_summary(None, None, Some("grok"), None, None).unwrap();
        assert_eq!(grok_sum.total_requests, 1);
        assert_eq!(grok_sum.total_input_tokens, 500);
        assert_eq!(grok_sum.total_output_tokens, 40);

        // Kimi: imported with outer envelope timestamp
        let kimi_sum = db.get_usage_summary(None, None, Some("kimi"), None, None).unwrap();
        assert_eq!(kimi_sum.total_requests, 1);
        assert_eq!(kimi_sum.total_input_tokens, 250);

        // OpenClaw: single event (`transcript_events` only), cost component-sum $0.003
        let claw_sum = db.get_usage_summary(None, None, Some("openclaw"), None, None).unwrap();
        assert_eq!(claw_sum.total_requests, 1);
        let claw_cost: f64 = claw_sum.total_cost.parse().unwrap();
        assert!((claw_cost - 0.003).abs() < 1e-6);

        // Hermes: legacy row removed + `status = 'included'` kept at $0.000000
        let hermes_sum = db.get_usage_summary(None, None, Some("hermes"), None, None).unwrap();
        assert_eq!(hermes_sum.total_requests, 1);
        assert_eq!(hermes_sum.total_cost, "0.000000");

        // Claude backfill: 1000 fresh input ($3/M = $0.003) + 100 output ($15/M = $0.0015) + 5000 cache_read ($0.3/M = $0.0015) = $0.006
        let claude_cost: f64 = db
            .connect()
            .unwrap()
            .query_row(
                "SELECT CAST(total_cost_usd AS REAL) FROM proxy_request_logs WHERE request_id = 'claude:backfill:test'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!((claude_cost - 0.006).abs() < 1e-4, "expected $0.006 Claude backfill cost, got {claude_cost}");

        // DSH: `prompt_cache_miss_tokens` mapped to `input_tokens` and NOT `cache_creation_tokens`
        let dsh_sum = db.get_usage_summary(None, None, Some("dsh"), None, None).unwrap();
        assert_eq!(dsh_sum.total_input_tokens, 420);
        assert_eq!(dsh_sum.total_cache_read_tokens, 180);
        assert_eq!(dsh_sum.total_cache_creation_tokens, 0);
    }

    #[test]
    fn test_mcode_sqlite_usage_watermark_reasoning_and_costs() {
        let tmp = tempdir().unwrap();
        let home = tmp.path().join("home");
        let app_data = tmp.path().join("appdata");
        let paths = Paths::new(home.clone(), app_data);
        let db = UsageDb::open(&paths).unwrap();

        let mcode_db = crate::adapters::mcode::sqlite_db_path(&paths);
        fs::create_dir_all(mcode_db.parent().unwrap()).unwrap();
        {
            let mc = Connection::open(&mcode_db).unwrap();
            mc.execute_batch(
                "CREATE TABLE local_runtime_token_usage (
                    id INTEGER PRIMARY KEY,
                    session_id TEXT NOT NULL,
                    model TEXT,
                    ts INTEGER NOT NULL,
                    input_tokens INTEGER NOT NULL,
                    output_tokens INTEGER NOT NULL,
                    reasoning_tokens INTEGER NOT NULL,
                    cache_read_tokens INTEGER NOT NULL,
                    cache_write_tokens INTEGER NOT NULL,
                    cost_usd REAL
                );
                INSERT INTO local_runtime_token_usage VALUES
                    (1, 'mc-s1', 'custom_provider:router/vendor/model-x', 1763201800000, 300, 40, 10, 50, 20, 0.0),
                    (2, 'mc-s1', 'minimax_api/MiniMax-M2', 1763201805000, 200, 30, 5, 0, 0, NULL);",
            )
            .unwrap();
        }

        let rep = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep.imported, 2);
        let sum = db.get_usage_summary(None, None, Some("mcode"), None, None).unwrap();
        assert_eq!(sum.total_requests, 2);
        assert_eq!(sum.total_input_tokens, 500);
        assert_eq!(sum.total_output_tokens, 85); // 40+10 + 30+5
        assert_eq!(sum.total_cache_read_tokens, 50);
        assert_eq!(sum.total_cache_creation_tokens, 20);

        let (m1, cost1): (String, String) = db
            .connect()
            .unwrap()
            .query_row(
                "SELECT model, total_cost_usd FROM proxy_request_logs WHERE request_id = 'mcode:mc-s1:1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(m1, "vendor/model-x");
        assert_eq!(cost1, "0.000000");

        // Watermark prevents re-importing id<=2 even after pruning id=1, while id=3 imports cleanly
        {
            let mc = Connection::open(&mcode_db).unwrap();
            mc.execute_batch(
                "DELETE FROM local_runtime_token_usage WHERE id = 1;
                 INSERT INTO local_runtime_token_usage VALUES
                    (3, 'mc-s1', 'minimax_api/MiniMax-M2', 1763201810000, 100, 20, 0, 0, 0, 0.012);",
            )
            .unwrap();
        }
        let rep2 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep2.imported, 1);
        let sum2 = db.get_usage_summary(None, None, Some("mcode"), None, None).unwrap();
        assert_eq!(sum2.total_requests, 3);
    }

    #[test]
    fn test_antigravity_incremental_seek_fingerprint_and_lazy_native_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let app_data = dir.path().join("app");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&app_data).unwrap();
        let paths = Paths::new(&home, &app_data);
        let db = UsageDb::open(&paths).unwrap();

        let agy_root = home.join(".gemini").join("antigravity-cli");
        let cid = "agy-inc-1";
        let logs_dir = agy_root.join("brain").join(cid).join(".system_generated").join("logs");
        let conv_dir = agy_root.join("conversations");
        fs::create_dir_all(&logs_dir).unwrap();
        fs::create_dir_all(&conv_dir).unwrap();

        // Native DB resolves step 2 -> gemini-4-carbon (even if transcript omits model / says Orchestrator)
        {
            let step2_ref = pb_field_varint(3, 0);
            let step2_meta = pb_field_bytes(20, &step2_ref);
            let gen0_resp = pb_field_bytes(19, b"gemini-pro-orchestrator");
            let gen0_data = pb_field_bytes(1, &gen0_resp);

            let agy_conn = Connection::open(conv_dir.join(format!("{cid}.db"))).unwrap();
            agy_conn
                .execute_batch(
                    "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, metadata BLOB);
                     CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB);",
                )
                .unwrap();
            agy_conn
                .execute("INSERT INTO steps VALUES (2, 15, ?1)", params![step2_meta])
                .unwrap();
            agy_conn
                .execute("INSERT INTO gen_metadata VALUES (0, ?1)", params![gen0_data])
                .unwrap();
        }

        let transcript = logs_dir.join("transcript.jsonl");
        let pad_comment = "A".repeat(400);
        let line1 = format!(
            r#"{{"step_index":1,"type":"GENERIC","content":"{pad_comment}","created_at":"2026-12-10T01:00:00Z"}}"#
        );
        let line2 = r#"{"step_index":1,"type":"USER_INPUT","content":"changed setting `Model Selection` from Gemini 4 Argon (High) to Gemini 4 Hydrogen (XHigh)","created_at":"2026-12-10T01:00:01Z"}"#;
        let line3 = r#"{"step_index":1,"type":"PLANNER_RESPONSE","input_tokens":1000,"output_tokens":100,"cache_read_tokens":0,"created_at":"2026-12-10T01:00:02Z"}"#;
        let padding_end = line1.len();
        let initial_content = format!("{line1}\n{line2}\n{line3}\n");
        fs::write(&transcript, &initial_content).unwrap();

        let rep1 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep1.imported, 1);
        let t_first = db.get_last_session_sync_at().expect("sync timestamp recorded");

        // Verify cursor stores exact consumed byte offset and non-null tail fingerprint
        let (boff, fp): (Option<i64>, Option<i64>) = db
            .connect()
            .unwrap()
            .query_row(
                "SELECT last_byte_offset, last_tail_fingerprint FROM session_log_sync WHERE file_path = ?1",
                [transcript.to_string_lossy().as_ref()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(boff, Some(initial_content.len() as i64));
        assert!(fp.is_some());

        // Overwrite an early non-tail section (outside last 256 bytes) with an extra token row
        // WITHOUT touching the tail fingerprint, and append two new lines:
        // - line4: same-length overwrite in early padding (must be skipped because seek jumps over prefix!)
        // - step 2 (Orchestrator -> lazy native DB resolves gemini-4-carbon)
        // - step 3 (falls back to seeded `current_request_model` = Gemini 4 Hydrogen)
        let mut bytes = initial_content.into_bytes();
        let fake_early = r#"{"step_index":99,"type":"PLANNER_RESPONSE","input_tokens":99999,"output_tokens":999,"created_at":"2026-12-10T01:00:00Z"}"#;
        assert!(fake_early.len() < padding_end - 260 || bytes.len() - padding_end >= 256);
        // Replace bytes [40 .. 40+fake_early.len()] cleanly while keeping total prefix length & last 256 bytes identical
        // Note: overwrite stays inside line1's GENERIC content bytes (`pad_comment`), far before tail window.
        let mut modified_prefix = format!(
            "{fake_early}\n{}",
            " ".repeat(padding_end - fake_early.len() - 1)
        )
        .into_bytes();
        bytes[..padding_end].swap_with_slice(&mut modified_prefix);

        let step2 = r#"{"step_index":2,"type":"PLANNER_RESPONSE","model":"Orchestrator (Carbon)","input_tokens":2000,"output_tokens":200,"cache_read_tokens":0,"created_at":"2026-12-10T01:00:05Z"}"#;
        let step3 = r#"{"step_index":3,"type":"PLANNER_RESPONSE","input_tokens":3000,"output_tokens":300,"cache_read_tokens":0,"created_at":"2026-12-10T01:00:06Z"}"#;
        let appended = format!("{step2}\n{step3}\n");
        bytes.extend_from_slice(appended.as_bytes());
        // Ensure mtime moves forward cleanly on Windows
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&transcript, &bytes).unwrap();

        let rep2 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep2.imported, 2, "must seek to tail and NOT re-read overwritten prefix");

        let rows: Vec<(String, String)> = {
            let conn = db.connect().unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT request_id, model FROM proxy_request_logs
                     WHERE app_type = 'agy' ORDER BY created_at ASC",
                )
                .unwrap();
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .flatten()
                .collect()
        };
        assert_eq!(
            rows,
            vec![
                (format!("agy:{cid}:1"), "gemini-4-hydrogen-xhigh".to_string()),
                (format!("agy:{cid}:2"), "gemini-4-carbon".to_string()),
                (format!("agy:{cid}:3"), "gemini-4-hydrogen-xhigh".to_string()),
            ]
        );

        // Truncate/rewrite file -> tail fingerprint mismatches -> full scan picks up step 99
        std::thread::sleep(std::time::Duration::from_millis(20));
        let rewritten = format!("{fake_early}\n{line2}\n{line3}\n");
        fs::write(&transcript, &rewritten).unwrap();
        let rep3 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep3.imported, 1, "fingerprint mismatch triggers full re-scan");

        // Simulate legacy cursor with inflated combined byte_size + NULL tail_fingerprint ->
        // safely transitions once to exact transcript byte_size + non-null fingerprint with 0 duplicates.
        {
            let conn = db.connect().unwrap();
            conn.execute(
                "UPDATE session_log_sync
                 SET last_byte_offset = ?1, last_tail_fingerprint = NULL
                 WHERE file_path = ?2",
                params![rewritten.len() as i64 + 500_000_000, transcript.to_string_lossy().as_ref()],
            )
            .unwrap();
        }
        let rep4 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep4.imported, 0);
        let (boff4, fp4): (Option<i64>, Option<i64>) = db
            .connect()
            .unwrap()
            .query_row(
                "SELECT last_byte_offset, last_tail_fingerprint FROM session_log_sync WHERE file_path = ?1",
                [transcript.to_string_lossy().as_ref()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(boff4, Some(rewritten.len() as i64));
        assert!(fp4.is_some());

        // Mid-write partial JSON line (no '\n', invalid JSON) must NOT advance cursor past completed prefix,
        // and once finished with '\n' on the next sync it imports cleanly.
        let mut with_partial = rewritten.as_bytes().to_vec();
        let partial_head = r#"{"step_index":4,"type":"PLANNER_RESPONSE","input_tokens":4000,"#;
        let partial_tail = r#""output_tokens":400,"created_at":"2026-12-10T01:00:10Z"}"#;
        with_partial.extend_from_slice(partial_head.as_bytes());
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&transcript, &with_partial).unwrap();
        let rep5 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep5.imported, 0);
        let boff5: Option<i64> = db
            .connect()
            .unwrap()
            .query_row(
                "SELECT last_byte_offset FROM session_log_sync WHERE file_path = ?1",
                [transcript.to_string_lossy().as_ref()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(boff5, Some(rewritten.len() as i64));

        with_partial.extend_from_slice(partial_tail.as_bytes());
        with_partial.push(b'\n');
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&transcript, &with_partial).unwrap();
        let rep6 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep6.imported, 1);

        // Re-sync with 0 changed files still keeps last run timestamp available
        let rep7 = db.sync_session_usage(&paths).unwrap();
        assert_eq!(rep7.imported, 0);
        assert!(db.get_last_session_sync_at().unwrap() >= t_first);
    }
}

fn ingest_mcode_sqlite(
    conn: &Connection,
    pricing: &PricingTable,
    db_path: &Path,
    last_id: i64,
    report: &mut SessionSyncResult,
) -> i64 {
    let Ok(mc_conn) = open_readonly_sqlite(db_path) else {
        return last_id;
    };
    if !table_has_columns(
        &mc_conn,
        "local_runtime_token_usage",
        &["id", "session_id", "ts", "input_tokens", "output_tokens"],
    ) {
        return last_id;
    }
    let cols = table_columns(&mc_conn, "local_runtime_token_usage");
    let reasoning_sel = if cols.contains("reasoning_tokens") {
        "COALESCE(reasoning_tokens, 0)"
    } else {
        "0"
    };
    let cr_sel = if cols.contains("cache_read_tokens") {
        "COALESCE(cache_read_tokens, 0)"
    } else {
        "0"
    };
    let cw_sel = if cols.contains("cache_write_tokens") {
        "COALESCE(cache_write_tokens, 0)"
    } else {
        "0"
    };
    let cost_sel = if cols.contains("cost_usd") {
        "cost_usd"
    } else {
        "NULL"
    };
    let sql = format!(
        "SELECT id, session_id, COALESCE(model, 'unknown'), ts, input_tokens, output_tokens, {reasoning_sel}, {cr_sel}, {cw_sel}, {cost_sel}
         FROM local_runtime_token_usage
         WHERE id > ?1
         ORDER BY id ASC"
    );
    let mut max_id = last_id;
    if let Ok(mut stmt) = mc_conn.prepare(&sql)
        && let Ok(rows) = stmt.query_map([last_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, Option<f64>>(9)?,
            ))
        })
    {
        for (id, session_id, raw_model, ts, inp, out_base, reasoning, cr, cw, cost_opt) in
            rows.flatten()
        {
            if id > max_id {
                max_id = id;
            }
            let inp_u = inp.max(0) as u32;
            let out_u = (out_base.max(0) as u32).saturating_add(reasoning.max(0) as u32);
            let cr_u = cr.max(0) as u32;
            let cw_u = cw.max(0) as u32;
            let explicit_cost = cost_opt.filter(|c| c.is_finite() && *c >= 0.0).map(|c| {
                CostBreakdown {
                    total: c,
                    authoritative_zero: c == 0.0,
                    ..CostBreakdown::default()
                }
            });
            if inp_u == 0 && out_u == 0 && cr_u == 0 && cw_u == 0 && explicit_cost.is_none() {
                continue;
            }
            let model = raw_model
                .trim()
                .split_once('/')
                .map(|(_, m)| m.trim())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| {
                    let t = raw_model.trim();
                    if t.is_empty() { "unknown" } else { t }
                })
                .to_string();
            let rec = UsageRecord {
                request_id: format!("mcode:{session_id}:{id}"),
                alternate_request_ids: Vec::new(),
                dedup_namespace: None,
                semantic_id: None,
                has_entry_id: true,
                provider_id: "_mcode_session".to_string(),
                app_type: "mcode".to_string(),
                model: model.clone(),
                request_model: model,
                fresh_input_tokens: inp_u,
                output_tokens: out_u,
                cache_read_tokens: cr_u,
                cache_creation_tokens: cw_u,
                cache_creation_1h_tokens: 0,
                explicit_cost,
                status_code: 200,
                error_message: None,
                session_id: Some(session_id),
                provider_type: "mcode_session",
                data_source: "mcode_session",
                is_streaming: false,
                created_at: normalize_unix_ts(ts),
                update_if_higher_output: false,
                reasoning_effort: None,
                service_tier: None,
            };
            let _ = insert_or_update_record(conn, pricing, &rec, report);
        }
    }
    max_id
}

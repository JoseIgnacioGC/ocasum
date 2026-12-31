use anyhow::{Context, Result};
use ocasum_core::perf_log::{PerfSpanRecord, perf_log_path};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpanSummary {
    pub count: usize,
    pub error_count: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub max_us: u64,
    pub avg_busy_us: u64,
    pub max_wait_us: u64,
    pub ws_delta_kb_total: i64,
    pub handles_delta_total: i64,
    pub gdi_delta_total: i64,
    pub threads: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfReport {
    pub file: String,
    pub total_spans: usize,
    pub total_errors: usize,
    pub overlapping_pairs: usize,
    pub spans: BTreeMap<String, SpanSummary>,
}

fn percentile(sorted: &[u64], pct: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub fn build_perf_report(custom_path: Option<&Path>) -> Result<PerfReport> {
    let path = custom_path
        .map(|p| p.to_path_buf())
        .unwrap_or_else(perf_log_path);
    if !path.exists() {
        return Ok(PerfReport {
            file: path.to_string_lossy().to_string(),
            total_spans: 0,
            total_errors: 0,
            overlapping_pairs: 0,
            spans: BTreeMap::new(),
        });
    }
    let text = fs::read_to_string(&path).context("failed to read dev-perf.jsonl")?;
    let mut records = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(rec) = serde_json::from_str::<PerfSpanRecord>(t) {
            records.push(rec);
        }
    }

    let mut overlapping_pairs = 0usize;
    let mut by_proc: BTreeMap<String, Vec<&PerfSpanRecord>> = BTreeMap::new();
    for r in &records {
        by_proc.entry(r.process.clone()).or_default().push(r);
    }
    for list in by_proc.values_mut() {
        list.sort_by_key(|r| r.start_us);
        for i in 0..list.len() {
            let end_i = list[i].start_us.saturating_add(list[i].dur_us);
            for rec in list.iter().skip(i + 1) {
                if rec.start_us >= end_i {
                    break;
                }
                if rec.thread_id != list[i].thread_id {
                    overlapping_pairs += 1;
                }
            }
        }
    }

    let mut groups: BTreeMap<String, Vec<&PerfSpanRecord>> = BTreeMap::new();
    let mut total_errors = 0usize;
    for r in &records {
        if r.status == "err" {
            total_errors += 1;
        }
        groups
            .entry(format!("{}:{}", r.process, r.name))
            .or_default()
            .push(r);
    }

    let mut spans = BTreeMap::new();
    for (key, group) in groups {
        let mut durs: Vec<u64> = group.iter().map(|r| r.dur_us).collect();
        durs.sort_unstable();
        let busy_sum: u64 = group.iter().map(|r| r.busy_us).sum();
        let max_wait_us = group.iter().map(|r| r.wait_us).max().unwrap_or(0);
        let ws_delta_kb_total: i64 = group.iter().map(|r| r.ws_delta_kb).sum();
        let handles_delta_total: i64 = group.iter().map(|r| r.handles_delta).sum();
        let gdi_delta_total: i64 = group.iter().map(|r| r.gdi_delta).sum();
        let error_count = group.iter().filter(|r| r.status == "err").count();
        let threads: BTreeSet<String> = group
            .iter()
            .map(|r| format!("{}:{}", r.thread_name, r.thread_id))
            .collect();
        spans.insert(
            key,
            SpanSummary {
                count: group.len(),
                error_count,
                p50_us: percentile(&durs, 0.5),
                p95_us: percentile(&durs, 0.95),
                max_us: *durs.last().unwrap_or(&0),
                avg_busy_us: busy_sum / group.len().max(1) as u64,
                max_wait_us,
                ws_delta_kb_total,
                handles_delta_total,
                gdi_delta_total,
                threads: threads.into_iter().collect(),
            },
        );
    }

    Ok(PerfReport {
        file: path.to_string_lossy().to_string(),
        total_spans: records.len(),
        total_errors,
        overlapping_pairs,
        spans,
    })
}

pub fn diff_perf_reports(baseline_path: &Path, current_path: &Path) -> Result<Value> {
    let base: PerfReport = serde_json::from_str(&fs::read_to_string(baseline_path)?)?;
    let cur: PerfReport = serde_json::from_str(&fs::read_to_string(current_path)?)?;
    let mut keys: BTreeSet<String> = base.spans.keys().cloned().collect();
    keys.extend(cur.spans.keys().cloned());

    let mut deltas = BTreeMap::new();
    for k in keys {
        let b = base.spans.get(&k);
        let c = cur.spans.get(&k);
        let b_p95 = b.map(|x| x.p95_us as i64).unwrap_or(0);
        let c_p95 = c.map(|x| x.p95_us as i64).unwrap_or(0);
        let pct = if b_p95 > 0 {
            ((c_p95 - b_p95) as f64 / b_p95 as f64) * 100.0
        } else {
            0.0
        };
        deltas.insert(
            k,
            json!({
                "baseline_p95_us": b_p95,
                "current_p95_us": c_p95,
                "delta_p95_us": c_p95 - b_p95,
                "delta_p95_pct": (pct * 10.0).round() / 10.0,
                "baseline_ws_delta_kb": b.map(|x| x.ws_delta_kb_total).unwrap_or(0),
                "current_ws_delta_kb": c.map(|x| x.ws_delta_kb_total).unwrap_or(0),
                "baseline_errors": b.map(|x| x.error_count).unwrap_or(0),
                "current_errors": c.map(|x| x.error_count).unwrap_or(0)
            }),
        );
    }

    Ok(json!({
        "total_spans_delta": cur.total_spans as i64 - base.total_spans as i64,
        "total_errors_delta": cur.total_errors as i64 - base.total_errors as i64,
        "overlapping_pairs_delta": cur.overlapping_pairs as i64 - base.overlapping_pairs as i64,
        "spans": deltas
    }))
}

pub fn summarize_dhat_json(path: &Path) -> Result<Value> {
    let raw = fs::read_to_string(path).context("failed to read dhat json")?;
    let val: Value = serde_json::from_str(&raw).context("failed to parse dhat json")?;
    let frames: Vec<&str> = val
        .get("ftbl")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut sites = Vec::new();
    let mut live_total = 0u64;
    if let Some(pps) = val.get("pps").and_then(Value::as_array) {
        for pp in pps {
            let tb = pp.get("tb").and_then(Value::as_u64).unwrap_or(0);
            let tbk = pp.get("tbk").and_then(Value::as_u64).unwrap_or(0);
            let mb = pp.get("mb").and_then(Value::as_u64).unwrap_or(0);
            let eb = pp.get("eb").and_then(Value::as_u64).unwrap_or(0);
            live_total = live_total.saturating_add(eb);
            let top_frames: Vec<&str> = pp
                .get("fs")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_u64)
                        .take(4)
                        .filter_map(|idx| frames.get(idx as usize).copied())
                        .collect()
                })
                .unwrap_or_default();
            sites.push((mb, tb, tbk, eb, top_frames));
        }
    }
    sites.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let top: Vec<Value> = sites
        .into_iter()
        .take(15)
        .map(|(mb, tb, tbk, eb, top_frames)| {
            json!({
                "peak_bytes": mb,
                "total_bytes": tb,
                "total_blocks": tbk,
                "end_live_bytes": eb,
                "frames": top_frames
            })
        })
        .collect();
    Ok(json!({
        "file": path,
        "end_live_total_bytes": live_total,
        "top_allocation_sites": top
    }))
}

//! Metrics from day one: one line per attempt, and a summary per run.

use crate::session::{Attempt, Record};
use serde::Serialize;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize)]
struct Line<'a> {
    time: u64,
    op: &'a str,
    spec_hash: &'a str,
    attempt: u32,
    generator: &'a str,
    accepted: bool,
    codes: Vec<&'a str>,
    lines: usize,
    complexity: usize,
    obligations: usize,
    verify_ms: u64,
    generation_ms: u64,
}

fn line<'a>(record: &'a Record, attempt: &'a Attempt, time: u64) -> Line<'a> {
    Line {
        time,
        op: &record.op,
        spec_hash: &record.spec_hash,
        attempt: attempt.number,
        generator: &attempt.generator,
        accepted: attempt.report.accepted(),
        codes: attempt.report.errors.iter().map(|error| error.code).collect(),
        lines: attempt.report.lines,
        complexity: attempt.report.complexity,
        obligations: attempt.report.obligations,
        verify_ms: attempt.report.verify_ms,
        generation_ms: attempt.generation_ms,
    }
}

/// Appends the attempts of `record` from index `from` on to `<dir>/metrics.jsonl`.
pub fn log(dir: &Path, record: &Record, from: usize) -> std::io::Result<()> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    std::fs::create_dir_all(dir)?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("metrics.jsonl"))?;
    for attempt in record.attempts.iter().skip(from) {
        let json = serde_json::to_string(&line(record, attempt, time)).expect("metrics serialize");
        writeln!(file, "{json}")?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Summary {
    pub operations: usize,
    pub accepted: usize,
    /// Operations that ran out of attempts and went to a human.
    pub escalated: usize,
    /// Share of operations accepted on the first attempt.
    pub first_attempt_rate: f64,
    /// Mean attempts until accepted, over accepted operations.
    pub mean_attempts: f64,
    pub mean_lines: f64,
    pub mean_complexity: f64,
    pub mean_verify_ms: f64,
    /// Attempts after the first that were written from scratch and judged.
    pub regenerations: usize,
    /// Attempts rejected for growing too much over the previous one (E0711).
    pub patches_blocked: usize,
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0, 0u32), |(sum, count), value| (sum + value, count + 1));
    if count == 0 {
        0.0
    } else {
        (sum / count as f64 * 100.0).round() / 100.0
    }
}

pub fn summarize(records: &[Record]) -> Summary {
    let accepted: Vec<&Attempt> = records.iter().filter(|r| r.accepted.is_some()).filter_map(|r| r.attempts.last()).collect();
    let retries = || records.iter().flat_map(|record| record.attempts.iter().skip(1));
    let blocked = |attempt: &&Attempt| attempt.report.errors.iter().any(|error| error.code == "E0711");
    Summary {
        operations: records.len(),
        accepted: accepted.len(),
        escalated: records.len() - accepted.len(),
        first_attempt_rate: mean(records.iter().map(|record| (record.accepted.is_some() && record.attempts.len() == 1) as u8 as f64)),
        mean_attempts: mean(accepted.iter().map(|attempt| attempt.number as f64)),
        mean_lines: mean(accepted.iter().map(|attempt| attempt.report.lines as f64)),
        mean_complexity: mean(accepted.iter().map(|attempt| attempt.report.complexity as f64)),
        mean_verify_ms: mean(accepted.iter().map(|attempt| attempt.report.verify_ms as f64)),
        regenerations: retries().filter(|attempt| !blocked(attempt)).count(),
        patches_blocked: retries().filter(blocked).count(),
    }
}

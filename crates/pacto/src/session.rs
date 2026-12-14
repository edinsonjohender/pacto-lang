//! The generation cycle and its record: every attempt, its verdict, and what was accepted.

use crate::diag::Diagnostic;
use crate::generate::{Generator, Request};
use crate::ir::Operation;
use crate::judge::{judge, Report};
use crate::limits::{self, Limits};
use crate::z3::Solver;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub max_attempts: u32,
    pub limits: Limits,
}

impl Default for Config {
    fn default() -> Self {
        Config { max_attempts: 5, limits: Limits::default() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub number: u32,
    pub generator: String,
    pub body: String,
    pub report: Report,
    pub generation_ms: u64,
    /// What the generator would change in the specification, if it said so.
    pub spec_change: Option<String>,
}

/// Traceability: ties an implementation to the specification version, the generator and the proof.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub op: String,
    pub spec_hash: String,
    pub attempts: Vec<Attempt>,
    pub accepted: Option<String>,
}

/// Hash of the operation's IR: changes exactly when the contract changes.
pub fn spec_hash(op: &Operation) -> String {
    let json = serde_json::to_vec(op).expect("the IR serializes");
    Sha256::digest(json).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn rejected(error: Diagnostic, body: &str) -> Report {
    Report { errors: vec![error], notes: Vec::new(), lines: limits::lines(body), complexity: 0, obligations: 0, verify_ms: 0 }
}

impl Record {
    pub fn new(op: &Operation) -> Record {
        Record { op: op.id.clone(), spec_hash: spec_hash(op), attempts: Vec::new(), accepted: None }
    }

    fn file(dir: &Path, op: &Operation) -> PathBuf {
        dir.join(format!("{}.json", op.id))
    }

    /// The stored record, or a fresh one if there is none or the contract changed since.
    pub fn load(dir: &Path, op: &Operation) -> Record {
        let stored = std::fs::read_to_string(Record::file(dir, op)).ok();
        let record: Option<Record> = stored.and_then(|text| serde_json::from_str(&text).ok());
        record.filter(|record| record.spec_hash == spec_hash(op)).unwrap_or_else(|| Record::new(op))
    }

    pub fn save(&self, dir: &Path, op: &Operation) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(Record::file(dir, op), serde_json::to_string_pretty(self).expect("records serialize"))
    }

    pub fn last_errors(&self) -> &[Diagnostic] {
        self.attempts.last().map(|attempt| attempt.report.errors.as_slice()).unwrap_or(&[])
    }

    /// Rules that reject a submission before it counts as an attempt.
    fn gate(&self, op: &Operation, body: &str, config: &Config) -> Option<Diagnostic> {
        if self.accepted.as_deref().is_some_and(|accepted| accepted.trim() != body.trim()) {
            let detail = "an accepted implementation exists and nothing shows it is wrong";
            return Some(Diagnostic::new("E0710", detail).on(&op.id));
        }
        (self.attempts.len() as u32 >= config.max_attempts).then(|| {
            let detail = format!("{} attempts used; a human must review the specification", config.max_attempts);
            Diagnostic::new("E0720", detail).on(&op.id)
        })
    }

    /// Judges one body and records it as an attempt, unless a protocol rule rejects it first.
    pub fn submit(&mut self, op: &Operation, generator: &str, body: &str, solver: &Solver, config: &Config) -> Report {
        if self.accepted.as_deref().is_some_and(|accepted| accepted.trim() == body.trim()) {
            return self.attempts.last().expect("accepted implies an attempt").report.clone();
        }
        if let Some(error) = self.gate(op, body, config) {
            return rejected(error, body);
        }
        let previous = self.attempts.last().map(|attempt| attempt.body.as_str());
        let patch = previous.and_then(|previous| limits::check_growth(&config.limits, previous, body, &op.id));
        let report = match patch {
            Some(error) => rejected(error, body),
            None => judge(op, body, solver, &config.limits),
        };
        if report.accepted() {
            self.accepted = Some(body.trim().to_string());
        }
        let number = self.attempts.len() as u32 + 1;
        let attempt = Attempt {
            number,
            generator: generator.to_string(),
            body: body.to_string(),
            report: report.clone(),
            generation_ms: 0,
            spec_change: None,
        };
        self.attempts.push(attempt);
        report
    }

    /// Why the case goes to a human, with the evidence of the last attempt.
    pub fn escalation(&self, op: &Operation) -> Option<Diagnostic> {
        if self.accepted.is_some() {
            return None;
        }
        let codes: Vec<&str> = self.last_errors().iter().map(|error| error.code).collect();
        let detail = format!("not met after {} attempts; last attempt failed with {}", self.attempts.len(), codes.join(", "));
        Some(Diagnostic::new("E0720", detail).on(&op.id))
    }
}

/// Generate, verify, and retry with the structured error until accepted or out of attempts.
pub fn run(op: &Operation, record: &mut Record, generator: &mut dyn Generator, solver: &Solver, config: &Config) {
    while record.accepted.is_none() && (record.attempts.len() as u32) < config.max_attempts {
        let attempt = record.attempts.len() as u32 + 1;
        let request = Request { op, attempt, feedback: record.last_errors(), limits: &config.limits };
        let started = Instant::now();
        let proposal = generator.generate(&request);
        let generation_ms = started.elapsed().as_millis() as u64;
        match proposal {
            Ok(proposal) => {
                record.submit(op, &generator.name(), &proposal.body, solver, config);
                let last = record.attempts.last_mut().expect("submit records an attempt here");
                last.generation_ms = generation_ms;
                last.spec_change = proposal.spec_change;
            }
            Err(error) => {
                let unavailable = error.code == "E0702";
                let report = rejected(error, "");
                record.attempts.push(Attempt {
                    number: attempt,
                    generator: generator.name(),
                    body: String::new(),
                    report,
                    generation_ms,
                    spec_change: None,
                });
                if unavailable {
                    return;
                }
            }
        }
    }
}

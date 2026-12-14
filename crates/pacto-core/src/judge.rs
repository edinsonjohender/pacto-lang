//! The proof half of acceptance: limits, then the contract. Compiling is the adapter's job.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::limits::{self, Limits};
use crate::smt::Prover;
use crate::{body, verify};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub errors: Vec<Diagnostic>,
    /// What the proof found and the contract or the project chose not to treat as an error.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Diagnostic>,
    pub lines: usize,
    pub complexity: usize,
    /// Proof obligations sent to the solver.
    pub obligations: usize,
    pub verify_ms: u64,
}

impl Report {
    pub fn accepted(&self) -> bool {
        self.errors.is_empty()
    }
}

fn stopped(report: Report, error: Diagnostic, op: &Operation) -> Report {
    Report { errors: vec![error.on(&op.id)], ..report }
}

/// Checks the limits and proves `source` against the contract of `op`. Stops at the first failing stage.
pub fn prove(op: &Operation, source: &str, prover: &dyn Prover, limits: &Limits) -> Report {
    let mut report =
        Report { errors: Vec::new(), notes: Vec::new(), lines: limits::lines(source), complexity: 0, obligations: 0, verify_ms: 0 };
    let block = match body::parse(source) {
        Ok(block) => block,
        Err(error) => return stopped(report, error, op),
    };
    report.complexity = limits::complexity(&block);
    report.errors = limits::check(limits, source, &block, &op.id);
    if !report.errors.is_empty() {
        return report;
    }
    let translated = match body::translate(op, &block) {
        Ok(translated) => translated,
        Err(error) => return stopped(report, error, op),
    };
    let (mut errors, obligations) = verify::verify_counted(op, &translated, prover);
    errors.extend(body::dropped_writes(op, &block));
    (report.errors, report.notes) = crate::atomic::settle(op, errors, limits.warn_non_atomic);
    report.obligations = obligations;
    report
}

//! The acceptance pipeline for one implementation: limits → proof → rustc.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::limits::{self, Limits};
use crate::smt::Solver;
use crate::{body, rustgen, verify};
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub errors: Vec<Diagnostic>,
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

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Compiles the function alone. rustc is the second verifier: types, moves, lints.
fn rustc(op: &Operation, source: &str) -> Option<Diagnostic> {
    let unique = format!("pacto-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed));
    let dir = std::env::temp_dir().join(unique);
    let failed = |why: String| Some(Diagnostic::new("E0540", why).on(&op.id));
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return failed(format!("could not create {}: {error}", dir.display()));
    }
    let file = dir.join("check.rs");
    let stubs: String = op.uses.iter().map(rustgen::stub).collect();
    let code = format!("#![forbid(unsafe_code)]\n{stubs}{}", rustgen::function(op, source));
    let output = std::fs::write(&file, code).and_then(|_| {
        Command::new("rustc")
            .args([
                "--edition",
                "2021",
                "--crate-type",
                "lib",
                "--emit",
                "metadata",
                "-D",
                "warnings",
                "-A",
                "unused_parens",
                "-A",
                "unused_doc_comments",
            ])
            .args(["--error-format", "short", "--out-dir"])
            .arg(&dir)
            .arg(&file)
            .output()
    });
    let _ = std::fs::remove_dir_all(&dir);
    match output {
        Ok(output) if output.status.success() => None,
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let first: Vec<&str> = stderr.lines().filter(|line| line.contains("error")).take(3).collect();
            failed(first.join("; ").replace(&format!("{}:", file.display()), ""))
        }
        Err(error) => failed(format!("could not run rustc: {error}")),
    }
}

/// Decides whether `source` is an acceptable body for `op`. Stops at the first failing stage.
pub fn judge(op: &Operation, source: &str, solver: &Solver, limits: &Limits) -> Report {
    let mut report = Report { errors: Vec::new(), lines: limits::lines(source), complexity: 0, obligations: 0, verify_ms: 0 };
    let block = match body::parse(source) {
        Ok(block) => block,
        Err(error) => return Report { errors: vec![error.on(&op.id)], ..report },
    };
    report.complexity = limits::complexity(&block);
    report.errors = limits::check(limits, source, &block, &op.id);
    if !report.errors.is_empty() {
        return report;
    }
    let translated = match body::translate(op, &block) {
        Ok(translated) => translated,
        Err(error) => return Report { errors: vec![error.on(&op.id)], ..report },
    };
    let started = Instant::now();
    let (errors, obligations) = verify::verify_counted(op, &translated, solver);
    report.verify_ms = started.elapsed().as_millis() as u64;
    report.obligations = obligations;
    report.errors = errors;
    if report.errors.is_empty() {
        report.errors.extend(rustc(op, source));
    }
    report
}

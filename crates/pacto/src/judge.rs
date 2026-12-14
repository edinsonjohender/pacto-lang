//! The acceptance pipeline for one implementation: limits → proof → rustc.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::limits::Limits;
use crate::rustgen;
pub use pacto_core::judge::Report;
use pacto_core::smt::Prover;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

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

/// Decides whether `source` is an acceptable body for `op`: limits, proof, then rustc.
pub fn judge(op: &Operation, source: &str, prover: &dyn Prover, limits: &Limits) -> Report {
    let started = Instant::now();
    let mut report = pacto_core::judge::prove(op, source, prover, limits);
    report.verify_ms = started.elapsed().as_millis() as u64;
    if report.errors.is_empty() {
        report.errors.extend(rustc(op, source));
    }
    report
}

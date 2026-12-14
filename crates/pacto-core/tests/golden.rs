//! Golden tests: what the core produces for every example, compared with files under `tests/golden`.
//!
//! A change in the AST, the IR, a diagnostic, a prompt or a proof script shows up as a diff to review.
//! Run with `PACTO_BLESS=1` to accept the new output.

// Tests read the examples from disk; the crate itself may not.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use pacto_core::diag::Diagnostic;
use pacto_core::limits::Limits;
use pacto_core::prompt::{prompt, Request};
use pacto_core::smt::{self, Answer, Prover, Query, Sort};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn examples(dir: &str) -> Vec<(String, String)> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(root().join(dir)).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    let stem = |path: &Path| path.file_stem().unwrap().to_string_lossy().to_string();
    paths.iter().map(|path| (stem(path), std::fs::read_to_string(path).unwrap().replace("\r\n", "\n"))).collect()
}

/// Compares with the stored file, or stores it when blessing. Returns what differs.
fn golden(kind: &str, name: &str, actual: &str) -> Option<String> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(kind).join(name);
    if std::env::var_os("PACTO_BLESS").is_some() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, actual).unwrap();
        return None;
    }
    let stored = std::fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    (stored != actual).then(|| format!("{kind}/{name}"))
}

fn settle(kind: &str, differing: Vec<String>) {
    assert!(differing.is_empty(), "{kind} changed for {differing:?}; review the diff and run with PACTO_BLESS=1");
}

#[test]
fn ast_of_every_valid_example() {
    let differing = examples("specs/valid").into_iter().filter_map(|(stem, text)| {
        let file = pacto_core::parser::parse(&text).unwrap();
        golden("ast", &format!("{stem}.txt"), &format!("{file:#?}\n"))
    });
    settle("AST", differing.collect());
}

#[test]
fn ir_of_every_valid_example() {
    let differing = examples("specs/valid").into_iter().filter_map(|(stem, text)| {
        let module = pacto_core::compile(&text).unwrap();
        golden("ir", &format!("{stem}.json"), &format!("{}\n", serde_json::to_string_pretty(&module).unwrap()))
    });
    settle("IR", differing.collect());
}

#[test]
fn diagnostics_of_every_invalid_example() {
    let differing = examples("specs/invalid").into_iter().filter_map(|(stem, text)| {
        let errors = pacto_core::compile(&text).unwrap_err();
        let rendered: Vec<String> = errors.iter().map(|error| error.render(&format!("{stem}.pacto"))).collect();
        let json = serde_json::to_string_pretty(&errors).unwrap();
        golden("diagnostics", &format!("{stem}.txt"), &format!("{}\n\n{json}\n", rendered.join("\n\n")))
    });
    settle("diagnostics", differing.collect());
}

#[test]
fn prompt_of_every_operation() {
    let limits = Limits::default();
    let mut differing = Vec::new();
    for (stem, text) in examples("specs/valid") {
        for op in &pacto_core::compile(&text).unwrap().ops {
            let request = Request { op, attempt: 1, feedback: &[], limits: &limits };
            differing.extend(golden("prompt", &format!("{stem}.{}.txt", op.name), &prompt(&request)));
        }
    }
    settle("prompts", differing);
}

/// Stands in for the solver: keeps the script it was asked to answer and proves everything.
struct Recorder(RefCell<String>);

impl Prover for Recorder {
    fn prove(&self, consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> Result<Vec<Answer>, Diagnostic> {
        self.0.borrow_mut().push_str(&smt::script(consts, base, queries));
        Ok(vec![Answer::Proved; queries.len()])
    }
}

/// The accepted body of an operation: the last recorded attempt.
fn accepted(stem: &str, op: &str) -> String {
    let dir = root().join("fixtures").join(stem).join(op);
    let last = (1..).take_while(|n| dir.join(format!("{n}.rs")).exists()).last().expect("every operation has a fixture");
    std::fs::read_to_string(dir.join(format!("{last}.rs"))).unwrap().replace("\r\n", "\n")
}

#[test]
fn proof_script_of_every_accepted_body() {
    let mut differing = Vec::new();
    for (stem, text) in examples("specs/valid") {
        for op in &pacto_core::compile(&text).unwrap().ops {
            let recorder = Recorder(RefCell::new(String::new()));
            let report = pacto_core::judge::prove(op, &accepted(&stem, &op.name), &recorder, &Limits::default());
            assert_eq!(report.errors, vec![], "{stem}.{}", op.name);
            differing.extend(golden("smt", &format!("{stem}.{}.smt2", op.name), &recorder.0.into_inner()));
        }
    }
    settle("proof scripts", differing);
}

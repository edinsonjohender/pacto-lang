//! The hard benchmark: every specification in `bench/hard` has a body that is accepted,
//! so a model that fails one failed something that can be done.

use pacto::commands::{self, Options};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_hard_specification_has_an_accepted_body() {
    let state = std::env::temp_dir().join(format!("pacto-hard-test-{}", std::process::id()));
    let options = Options { fixtures: Some(root().join("bench/hard/fixtures")), state: Some(state.clone()), ..Options::default() };
    let outcome = commands::bench(&root().join("bench/hard/specs"), &options);
    assert!(outcome.ok, "{}", outcome.text);
    let summary = &outcome.json["summary"];
    assert_eq!(summary["operations"], 10);
    assert_eq!(summary["accepted"], 10);
    assert_eq!(summary["mean_attempts"], 1.0);
    let _ = std::fs::remove_dir_all(state);
}

/// The bodies Kani is expected to refute are bodies Pacto refutes too: a control that both pass would compare nothing.
#[test]
fn every_control_body_is_rejected() {
    let dir = root().join("bench/kani-control");
    for (spec, op) in [("c01_debit", "debit"), ("c02_withdraw", "withdraw"), ("c03_half", "round_half_up")] {
        let module = pacto::compile(&std::fs::read_to_string(dir.join(format!("specs/{spec}.pacto"))).unwrap()).unwrap();
        let body = std::fs::read_to_string(dir.join(format!("fixtures/{spec}/{op}/1.rs"))).unwrap();
        let operation = module.ops.iter().find(|found| found.name == op).unwrap();
        let report = pacto::judge::judge(operation, &body, &pacto::z3::Solver::locate().unwrap(), &pacto::limits::Limits::default());
        assert!(!report.accepted(), "{spec} is accepted");
    }
}

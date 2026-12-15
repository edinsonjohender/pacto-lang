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

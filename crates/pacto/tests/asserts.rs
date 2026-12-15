//! `/// assert:` in a body: a step for the solver, proved where it is written.

use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;

const BROOD: &str = include_str!("../../../specs/valid/49_brood.pacto");

const SUMMED: &str = "let mut total: u64 = 0;
let mut i: usize = 0;
/// invariant: i <= len(brood) && total == sum(k in 0 .. i: brood[k].count)
/// decreases: len(brood) - i
while i < brood.len() {
    total += brood[i].count as u64;
    i += 1;
}
";

fn how_many(rest: &str) -> Report {
    let module = pacto::compile(BROOD).unwrap();
    let op = module.ops.iter().find(|op| op.name == "how_many").unwrap();
    judge(op, &format!("{SUMMED}{rest}"), &Solver::locate().unwrap(), &Limits::default())
}

#[test]
fn what_is_asserted_is_proved_where_it_is_written() {
    let plain = how_many("total");
    let stepped = how_many("/// assert: i == len(brood)\ntotal");
    assert!(plain.errors.is_empty() && stepped.errors.is_empty(), "{plain:?} {stepped:?}");
    assert_eq!(stepped.obligations, plain.obligations + 1);
    assert!(how_many("/// assert: i == len(brood)\nreturn total;").errors.is_empty());
}

#[test]
fn what_does_not_follow_is_refused_with_values() {
    let report = how_many("/// assert: total > 0\ntotal");
    let [error] = &report.errors[..] else { panic!("{report:?}") };
    assert_eq!((error.code, error.detail.as_str()), ("E0528", "`total > 0` does not follow where it is asserted"));
    assert!(error.counterexample.is_some());
}

#[test]
fn an_assertion_goes_where_rust_takes_it() {
    let report = how_many("/// assert: i == len(brood)\ntotal + 0");
    assert_eq!(report.errors[0].code, "E0802", "{report:?}");
    assert!(report.errors[0].detail.starts_with("`/// assert:` above an assignment or a call"));
    let report = how_many("/// assert: total\ntotal");
    assert_eq!(report.errors[0].detail, "`assert: total` is not a condition");
}

//! Generated Rust bodies against their contracts: Z3 first, then rustc.

use pacto::ir::Operation;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn inline(src: &str) -> Operation {
    pacto::compile(&format!("module m\n{src}")).unwrap().ops.remove(0)
}

fn run(op: &Operation, body: &str) -> Report {
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn codes(report: &Report) -> Vec<&str> {
    report.errors.iter().map(|e| e.code).collect()
}

/// (spec, operation, numbered attempts in order).
fn fixtures() -> Vec<(Operation, Vec<String>)> {
    let mut found = Vec::new();
    let mut specs: Vec<PathBuf> = std::fs::read_dir(root().join("specs/valid")).unwrap().map(|e| e.unwrap().path()).collect();
    specs.sort();
    for spec in specs {
        let stem = spec.file_stem().unwrap().to_string_lossy().to_string();
        for op in pacto::compile(&std::fs::read_to_string(&spec).unwrap()).unwrap().ops {
            let dir = root().join("fixtures").join(&stem).join(&op.name);
            let attempts = (1..).map_while(|n| std::fs::read_to_string(dir.join(format!("{n}.rs"))).ok()).collect();
            found.push((op, attempts));
        }
    }
    found
}

#[test]
fn last_fixture_of_every_spec_is_accepted() {
    let all = fixtures();
    assert_eq!(all.len(), 60);
    for (op, attempts) in all {
        let report = run(&op, attempts.last().unwrap());
        assert_eq!(report.errors, vec![], "{}", op.id);
        assert!(report.obligations > 0, "{}", op.id);
    }
}

#[test]
fn earlier_fixtures_are_rejected() {
    for (op, attempts) in fixtures() {
        for attempt in &attempts[..attempts.len() - 1] {
            assert!(!run(&op, attempt).accepted(), "{}:\n{attempt}", op.id);
        }
    }
}

/// The motivating bug: the target overflows after the source was already debited.
#[test]
fn transfer_overflow_is_caught_with_a_counterexample() {
    let (op, attempts) = fixtures().into_iter().find(|(op, _)| op.name == "transfer").unwrap();
    let report = run(&op, &attempts[0]);
    assert_eq!(codes(&report), vec!["E0522", "E0523"]);
    assert!(report.errors[0].detail.contains("target + amount"), "{}", report.errors[0].detail);
    let example = report.errors[0].counterexample.as_ref().unwrap();
    let number = |key: &str| example[key].replace("2^64-1", "18446744073709551615").parse::<u128>().unwrap();
    assert!(number("target") + number("amount") > u64::MAX as u128, "{example:?}");
}

#[test]
fn overflow_in_a_comparison_is_caught() {
    let (op, attempts) = fixtures().into_iter().find(|(op, _)| op.name == "credit").unwrap();
    assert_eq!(codes(&run(&op, &attempts[0])), vec!["E0522"]);
}

#[test]
fn forbidden_constructs_are_rejected_mechanically() {
    let op = inline("op f(a: u64) -> (r: u64)\n ensures: r == a\n");
    for body in ["unsafe { a }", "if a > 5 { panic!(\"no\") }\na", "Some(a).unwrap()", "todo!()"] {
        assert_eq!(codes(&run(&op, body)), vec!["E0801"], "{body}");
    }
}

#[test]
fn constructs_outside_the_subset_are_rejected() {
    let op = inline("op f(a: u64) -> (r: u64)\n ensures: r == a\n");
    for body in ["let mut r = 0u64;\nwhile r < a { r += 1; }\nr", "a.wrapping_add(0)", "let x = 5;\na", "a & a"] {
        assert_eq!(codes(&run(&op, body)), vec!["E0802"], "{body}");
    }
}

#[test]
fn mutation_and_merging_are_modelled() {
    let op = inline("op f(a: u64, b: u64) -> (r: u64)\n ensures: r >= a && r >= b && (r == a || r == b)\n");
    assert_eq!(run(&op, "let mut r = a;\nif b > r {\n    r = b;\n}\nr").errors, vec![]);
    assert_eq!(codes(&run(&op, "let mut r = a;\nif b < r {\n    r = b;\n}\nr")), vec!["E0520"]);
}

#[test]
fn early_return_narrows_what_follows() {
    let op = inline("op f(a: u64, b: u64) -> (r: u64)\n ensures: a >= b ==> r == a - b\n ensures: a < b ==> r == 0\n");
    assert_eq!(run(&op, "if a < b {\n    return 0;\n}\na - b").errors, vec![]);
    assert_eq!(codes(&run(&op, "a - b")), vec!["E0522", "E0520"]);
    assert_eq!(run(&op, "a.saturating_sub(b)").errors, vec![]);
}

#[test]
fn short_circuit_guards_the_right_side() {
    let op = inline("op f(a: u64, b: u64) -> (ok: bool)\n ensures: ok == (b != 0 && a / b > 1)\n");
    assert_eq!(run(&op, "b != 0 && a / b > 1").errors, vec![]);
    assert_eq!(codes(&run(&op, "a / b > 1 && b != 0")), vec!["E0522"]);
}

#[test]
fn lossy_casts_need_a_proof() {
    let op = inline("op f(a: u64 where value < 100) -> (r: u8)\n ensures: r == a\n");
    assert_eq!(run(&op, "a as u8").errors, vec![]);
    let wide = inline("op f(a: u64) -> (r: u8)\n");
    assert_eq!(codes(&run(&wide, "a as u8")), vec!["E0522"]);
}

/// What a real model wrote on its first attempt: widen to 128 bits instead of rearranging.
#[test]
fn wide_intermediates_are_supported() {
    let op = inline("op f(spent: u64, amount: u64, limit: u64) -> (ok: bool)\n ensures: ok == (spent + amount <= limit)\n");
    assert_eq!(run(&op, "let s: u128 = spent as u128;\nlet a: u128 = amount as u128;\ns + a <= limit as u128").errors, vec![]);
    let narrow = inline("op f(a: u64, b: u64) -> (r: u64)\n ensures: r == a + b\n");
    assert_eq!(codes(&run(&narrow, "(a as u128 + b as u128) as u64")), vec!["E0522"]);
    assert_eq!(codes(&run(&narrow, "let m = u128::MAX;\na")), vec!["E0802"]);
}

#[test]
fn signed_abs_diff_is_unsigned() {
    let op = inline("op f(a: i64, b: i64) -> (d: u64)\n ensures: a >= b ==> d == a - b\n ensures: a < b ==> d == b - a\n");
    assert_eq!(run(&op, "a.abs_diff(b)").errors, vec![]);
    assert_eq!(run(&op, "(a.abs_diff(b))").errors, vec![], "redundant parentheses are not an error");
}

#[test]
fn size_limits_are_enforced() {
    let op = inline("op f(a: u64) -> (r: u64)\n ensures: r == a\n");
    let long: String = (0..41).map(|i| format!("let x{i}: u64 = a;\n")).collect::<String>() + "a";
    let report = run(&op, &long);
    assert_eq!(codes(&report), vec!["E0610"]);
    assert_eq!(report.lines, 42);
    let branchy: String = (0..10).map(|i| format!("if a == {i} {{\n    return a;\n}}\n")).collect::<String>() + "a";
    let report = run(&op, &branchy);
    assert_eq!(codes(&report), vec!["E0610"]);
    assert_eq!(report.complexity, 11);
}

/// Proved correct, but rustc still has the last word (here: an unused variable).
#[test]
fn rustc_is_the_second_verifier() {
    let op = inline("op f(a: u64) -> (r: u64)\n ensures: r == a\n");
    assert_eq!(codes(&run(&op, "let unused = a;\na")), vec!["E0540"]);
}

//! Step 5: contracts → obligations → counterexamples. Bodies are hand-written in SMT.

use pacto::diag::Diagnostic;
use pacto::verify::{check_spec, verify, Body, Check, Outcome, Path};
use pacto::z3::Solver;
use std::path::PathBuf;

fn spec(name: &str) -> pacto::ir::Operation {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join("specs/valid").join(name);
    pacto::compile(&std::fs::read_to_string(path).unwrap()).unwrap().ops.remove(0)
}

fn inline(src: &str) -> pacto::ir::Operation {
    pacto::compile(&format!("module m\n{src}")).unwrap().ops.remove(0)
}

fn path(when: &[&str], outcome: Outcome) -> Path {
    Path { when: when.iter().map(|w| w.to_string()).collect(), outcome }
}

fn values(exprs: &[&str]) -> Outcome {
    Outcome::Values(exprs.iter().map(|e| e.to_string()).collect())
}

fn run(op: &pacto::ir::Operation, paths: Vec<Path>) -> Vec<Diagnostic> {
    verify(op, &Body { paths, ..Body::default() }, &Solver::locate().unwrap())
}

fn codes(errors: &[Diagnostic]) -> Vec<&str> {
    errors.iter().map(|e| e.code).collect()
}

#[test]
fn correct_body_with_error_path_is_proved() {
    let op = spec("05_debit.pacto");
    let paths = vec![
        path(&["(< |balance| |amount|)"], Outcome::Error("InsufficientBalance".into())),
        path(&["(>= |balance| |amount|)"], values(&["(- |balance| |amount|)"])),
    ];
    assert_eq!(run(&op, paths), vec![]);
}

#[test]
fn missing_error_check_gives_counterexample() {
    let op = spec("05_debit.pacto");
    let errors = run(&op, vec![path(&[], values(&["(- |balance| |amount|)"]))]);
    assert_eq!(codes(&errors), vec!["E0523"]);
    let example = errors[0].counterexample.as_ref().unwrap();
    let number = |key: &str| example[key].parse::<u64>().unwrap();
    assert!(number("balance") < number("amount"), "{example:?}");
}

#[test]
fn error_returned_outside_its_condition() {
    let op = spec("05_debit.pacto");
    let paths = vec![
        path(&["(<= |balance| |amount|)"], Outcome::Error("InsufficientBalance".into())),
        path(&["(> |balance| |amount|)"], values(&["(- |balance| |amount|)"])),
    ];
    let errors = run(&op, paths);
    assert_eq!(codes(&errors), vec!["E0523"]);
    assert_eq!(errors[0].node.as_deref(), Some("payments.debit.error.InsufficientBalance"));
    let example = errors[0].counterexample.as_ref().unwrap();
    assert_eq!(example["balance"], example["amount"]);
}

#[test]
fn wrong_result_names_the_broken_guarantee() {
    let op = spec("03_halve.pacto");
    let errors = run(&op, vec![path(&[], values(&["(div |total| 2)", "(div |total| 2)"]))]);
    assert_eq!(codes(&errors), vec!["E0520"]);
    assert_eq!(errors[0].node.as_deref(), Some("payments.halve.ensures.0"));
    let example = errors[0].counterexample.as_ref().unwrap();
    assert_eq!(example["total"].parse::<u64>().unwrap() % 2, 1, "{example:?}");
    assert!(example.contains_key("a") && example.contains_key("b"));
}

#[test]
fn correct_split_is_proved() {
    let op = spec("03_halve.pacto");
    let errors = run(&op, vec![path(&[], values(&["(- |total| (div |total| 2))", "(div |total| 2)"]))]);
    assert_eq!(errors, vec![]);
}

#[test]
fn nonlinear_fee_is_proved() {
    let op = spec("01_fee.pacto");
    assert_eq!(run(&op, vec![path(&[], values(&["(div (* |amount| |rate|) 10000)"]))]), vec![]);
}

#[test]
fn never_clause_has_its_own_code() {
    let op = spec("04_discount.pacto");
    let errors = run(&op, vec![path(&[], values(&["(+ |price| 1)"]))]);
    assert_eq!(codes(&errors), vec!["E0520", "E0521"]);
}

#[test]
fn undeclared_error_is_rejected() {
    let op = spec("05_debit.pacto");
    let errors = run(&op, vec![path(&[], Outcome::Error("Other".into()))]);
    assert_eq!(codes(&errors), vec!["E0523"]);
}

#[test]
fn internal_check_reports_overflow_at_type_limit() {
    let op = inline("op add(a: u64, b: u64) -> (r: u64)\n ensures: r == a + b\n");
    let check = Check {
        code: "E0522",
        show: Vec::new(),
        when: Vec::new(),
        goal: "(<= (+ |a| |b|) 18446744073709551615)".into(),
        detail: "`a + b` may overflow u64".into(),
    };
    let body = Body { paths: vec![path(&[], values(&["(+ |a| |b|)"]))], checks: vec![check], ..Body::default() };
    let errors = verify(&op, &body, &Solver::locate().unwrap());
    assert_eq!(codes(&errors), vec!["E0522"]);
    assert!(errors[0].counterexample.is_some());
}

#[test]
fn signed_division_truncates_like_rust() {
    let op = inline("op f(a: i64 where value == -7) -> (q: i64, r: i64)\n ensures: q == a / 2 && r == a % 2\n");
    assert_eq!(run(&op, vec![path(&[], values(&["(- 3)", "(- 1)"]))]), vec![]);
}

#[test]
fn output_refinement_is_an_obligation() {
    let op = inline("op f(a: u64) -> (r: u64 where value > 0)\n");
    let errors = run(&op, vec![path(&[], values(&["|a|"]))]);
    assert_eq!(codes(&errors), vec!["E0520"]);
    assert_eq!(errors[0].node.as_deref(), Some("m.f.r.where.0"));
    assert_eq!(errors[0].counterexample.as_ref().unwrap()["a"], "0");
}

#[test]
fn contradictory_requirements_are_rejected() {
    let op = inline("op f(a: u64 where value > 10) -> (r: u64)\n requires: a < 5\n");
    assert_eq!(codes(&check_spec(&op, &Solver::locate().unwrap())), vec!["E0501"]);
}

#[test]
fn division_by_possible_zero_in_contract() {
    let solver = Solver::locate().unwrap();
    let bad = inline("op f(a: u64, b: u64) -> (r: u64)\n ensures: r == a / b\n");
    let errors = check_spec(&bad, &solver);
    assert_eq!(codes(&errors), vec!["E0502"]);
    assert_eq!(errors[0].counterexample.as_ref().unwrap()["b"], "0");
    let by_requirement = inline("op f(a: u64, b: u64) -> (r: u64)\n requires: b > 0\n ensures: r == a / b\n");
    assert_eq!(check_spec(&by_requirement, &solver), vec![]);
    let by_guard = inline("op f(a: u64, b: u64) -> (r: u64)\n ensures: b != 0 ==> r == a / b\n");
    assert_eq!(check_spec(&by_guard, &solver), vec![]);
    let by_error = inline("op f(a: u64, b: u64) -> (r: u64)\n ensures: r == a / b\n error: Zero when b == 0\n");
    assert_eq!(check_spec(&by_error, &solver), vec![]);
}

#[test]
fn example_specs_are_well_formed() {
    let solver = Solver::locate().unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join("specs/valid");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let module = pacto::compile(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for op in &module.ops {
            assert_eq!(check_spec(op, &solver), vec![], "{}", path.display());
        }
    }
}

//! `while` loops, verified by the invariant and the measure the generator writes above them.

use pacto::ir::Operation;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::smt::Solver;

const SQUARE: &str = "op largest_square(area: u64 where value <= 1_000_000) -> (side: u64)
  ensures: side * side <= area
  ensures: area < (side + 1) * (side + 1)
";

fn inline(src: &str) -> Operation {
    pacto::compile(&format!("module m\n{src}")).unwrap().ops.remove(0)
}

fn run(spec: &str, body: &str) -> Report {
    judge(&inline(spec), body, &Solver::locate().unwrap(), &Limits::default())
}

fn codes(report: &Report) -> Vec<&str> {
    report.errors.iter().map(|e| e.code).collect()
}

fn square(invariant: &str, decreases: &str, condition: &str) -> String {
    format!(
        "let mut side: u64 = 0;\n/// invariant: {invariant}\n/// decreases: {decreases}\nwhile {condition} {{\n    side += 1;\n}}\nside"
    )
}

#[test]
fn a_loop_is_proved_from_its_invariant() {
    let body = square("side * side <= area && side <= 1000", "area - side * side", "(side + 1) * (side + 1) <= area");
    let report = run(SQUARE, &body);
    assert_eq!(report.errors, vec![]);
    assert_eq!(report.complexity, 2);
}

/// After the loop only the invariant is known: one that says too little proves nothing.
#[test]
fn a_weak_invariant_is_rejected_with_the_loop_state() {
    let body = square("side <= 1000", "1000 - side", "side < 1000 && (side + 1) * (side + 1) <= area");
    let report = run(SQUARE, &body);
    assert_eq!(codes(&report), vec!["E0520"]);
    assert_eq!(report.errors[0].node.as_deref(), Some("m.largest_square.ensures.0"));
}

#[test]
fn an_invariant_must_hold_on_entry() {
    let body = square("side >= 1 && side * side <= area", "area - side * side", "(side + 1) * (side + 1) <= area");
    assert!(codes(&run(SQUARE, &body)).contains(&"E0525"));
}

#[test]
fn an_invariant_must_be_preserved_and_the_counterexample_shows_the_loop_variables() {
    let body = square("side * side <= area && side <= 1000", "area - side * side", "side * side <= area");
    let report = run(SQUARE, &body);
    let broken = report.errors.iter().find(|e| e.code == "E0526").expect("E0526");
    let example = broken.counterexample.as_ref().unwrap();
    let (side, area): (u64, u64) = (example["side"].parse().unwrap(), example["area"].parse().unwrap());
    assert!(side * side <= area && (side + 1) * (side + 1) > area, "{example:?}");
}

#[test]
fn a_loop_must_terminate() {
    let stuck =
        "let mut side: u64 = 0;\n/// invariant: side == 0\n/// decreases: area\nwhile side * side < area {\n    side += 0;\n}\nside";
    assert!(codes(&run(SQUARE, stuck)).contains(&"E0527"));
    let unbounded = square("side * side <= area && side <= 1000", "side", "(side + 1) * (side + 1) <= area");
    assert!(codes(&run(SQUARE, &unbounded)).contains(&"E0527"));
}

#[test]
fn loops_without_annotations_or_outside_the_subset_are_rejected() {
    let bare = "let mut side: u64 = 0;\nwhile (side + 1) * (side + 1) <= area {\n    side += 1;\n}\nside";
    assert_eq!(codes(&run(SQUARE, bare)), vec!["E0802"]);
    let unknown = square("other <= 3", "area - side", "side < area");
    assert_eq!(codes(&run(SQUARE, &unknown)), vec!["E0802"]);
    let ill_typed = square("side + 1", "area - side", "side < area");
    assert_eq!(codes(&run(SQUARE, &ill_typed)), vec!["E0802"]);
    assert_eq!(codes(&run(SQUARE, "let mut side: u64 = 0;\nloop {\n    side += 1;\n}")), vec!["E0802"]);
    assert_eq!(codes(&run(SQUARE, "for _ in 0..3 {}\narea")), vec!["E0802"]);
}

#[test]
fn overflow_inside_a_loop_is_checked_for_every_turn() {
    let spec = "op total(step: u64, turns: u64) -> (sum: u64)\n ensures: sum == step * turns\n";
    let body = "let mut i: u64 = 0;\nlet mut sum: u64 = 0;\n/// invariant: i <= turns && sum == step * i\n/// decreases: turns - i\nwhile i < turns {\n    sum += step;\n    i += 1;\n}\nsum";
    assert!(codes(&run(spec, body)).contains(&"E0522"));
    let bounded = "op total(step: u64 where value <= 1000, turns: u64 where value <= 1000) -> (sum: u64)\n ensures: sum == step * turns\n";
    assert_eq!(run(bounded, body).errors, vec![]);
}

#[test]
fn an_early_return_inside_a_loop_is_a_path() {
    let spec = "op first_square_at_least(target: u64 where value <= 1_000_000) -> (side: u64)\n ensures: side * side >= target\n";
    let body = "let mut side: u64 = 0;\n/// invariant: side <= 1000\n/// decreases: 1000 - side\nwhile side < 1000 {\n    if side * side >= target {\n        return side;\n    }\n    side += 1;\n}\nside";
    assert_eq!(run(spec, body).errors, vec![]);
    let broken = body.replace("if side * side >= target", "if side * side + 1 >= target");
    assert_eq!(codes(&run(spec, &broken)), vec!["E0520"]);
}

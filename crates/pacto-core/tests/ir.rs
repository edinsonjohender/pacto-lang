// Tests read the example specifications from disk; the crate itself may not.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use pacto_core::ir::Term;
use std::path::PathBuf;

fn spec(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join("specs/valid").join(name);
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn aliases_are_inlined_and_value_is_substituted() {
    let module = pacto_core::compile(&spec("01_fee.pacto")).unwrap();
    let amount = &module.ops[0].inputs[0];
    assert_eq!(amount.ty.name(), "u64");
    assert_eq!(amount.refinements[0].text, "amount > 0 && amount <= 1000000000000");
}

#[test]
fn alias_and_inline_refinements_accumulate() {
    let src = "module m\ntype T = u64 where value > 1\nop f(a: T where value < 9) -> (r: u64)\n";
    let module = pacto_core::compile(src).unwrap();
    let texts: Vec<&str> = module.ops[0].inputs[0].refinements.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, vec!["a > 1", "a < 9"]);
}

#[test]
fn ids_are_stable_paths() {
    let module = pacto_core::compile(&spec("07_transfer.pacto")).unwrap();
    let op = &module.ops[0];
    assert_eq!(op.id, "payments.transfer");
    assert_eq!(op.ensures[1].id, "payments.transfer.ensures.1");
    assert_eq!(op.errors[0].id, "payments.transfer.error.InsufficientBalance");
    assert_eq!(op.inputs[2].refinements[0].id, "payments.transfer.amount.where.0");
}

#[test]
fn ids_do_not_depend_on_position_in_file() {
    let original = spec("05_debit.pacto");
    let shifted = original.replace("op debit", "\n\n// moved\nop other(a: u64) -> (r: u64)\n\nop debit");
    let before = pacto_core::compile(&original).unwrap();
    let after = pacto_core::compile(&shifted).unwrap();
    assert_eq!(before.ops[0].ensures[0].id, after.ops[1].ensures[0].id);
}

#[test]
fn serializes_to_json() {
    let module = pacto_core::compile(&spec("05_debit.pacto")).unwrap();
    let json = serde_json::to_value(&module).unwrap();
    let op = &json["ops"][0];
    assert_eq!(op["inputs"][0]["type"], "u64");
    assert_eq!(op["errors"][0]["name"], "InsufficientBalance");
    assert_eq!(op["ensures"][0]["term"]["bin"]["op"], "==");
    assert_eq!(op["ensures"][0]["term"]["bin"]["lhs"]["var"], "updated");
}

/// The canonical text of a term reads back as the same term.
#[test]
fn canonical_text_round_trips() {
    let cases = [
        "a - (b - c) == a - b + c",
        "(a + b) * c / (d % 2) > 0",
        "a > 0 ==> b > 0 ==> c > 0",
        "(a > 0 ==> b > 0) ==> c > 0",
        "!(a > 0 && b > 0) || c == -a",
        "(a == b) == (c == d)",
        "-(a + b) < - -c",
    ];
    for case in cases {
        let src = format!("module m\nop f(a: i64, b: i64, c: i64, d: i64) -> (r: i64)\n ensures: {case}\n");
        let first: Term = pacto_core::compile(&src).unwrap().ops[0].ensures[0].term.clone();
        let printed = src.replace(case, &first.text());
        let second = pacto_core::compile(&printed).unwrap().ops[0].ensures[0].term.clone();
        assert_eq!(first, second, "{case} → {}", first.text());
    }
    let src = "module m\nop f(a: i64, b: i64, c: i64) -> (r: i64)\n ensures: a - (b - c) == (a - b) + c\n";
    assert_eq!(pacto_core::compile(src).unwrap().ops[0].ensures[0].text, "a - (b - c) == a - b + c");
}

//! The example specifications are the tests of the parser and the checker.

// Tests read the example specifications from disk; the crate itself may not.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use pacto_core::diag::Diagnostic;
use std::path::PathBuf;

fn specs(dir: &str) -> Vec<(String, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join("specs").join(dir);
    let mut found: Vec<(String, String)> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            (name, std::fs::read_to_string(path).unwrap())
        })
        .collect();
    found.sort();
    found
}

fn diagnose(src: &str) -> Vec<Diagnostic> {
    pacto_core::compile(src).err().unwrap_or_default()
}

#[test]
fn valid_specs_are_accepted() {
    let all = specs("valid");
    assert_eq!(all.len(), 49);
    for (name, src) in all {
        assert_eq!(diagnose(&src), vec![], "{name}");
    }
}

#[test]
fn invalid_specs_fail_with_the_code_in_their_name() {
    let all = specs("invalid");
    assert!(all.len() >= 10);
    for (name, src) in all {
        let expected = name[..5].to_uppercase();
        let codes: Vec<&str> = diagnose(&src).iter().map(|d| d.code).collect();
        assert_eq!(codes, vec![expected.as_str()], "{name}");
    }
}

#[test]
fn errors_carry_location() {
    let errors = diagnose("module m\nop f(a: u64) -> (r: u64)\n  ensures: r == b\n");
    let span = errors[0].span.unwrap();
    assert_eq!((span.line, span.col), (3, 17));
}

#[test]
fn errors_serialize_as_json_and_text() {
    let error = &diagnose("module m\nop f(a: u64) -> (r: u64)\n  ensures: r == b\n")[0];
    let json = serde_json::to_value(error).unwrap();
    assert_eq!(json["code"], "E0201");
    assert_eq!(json["span"]["line"], 3);
    let text = error.render("m.pacto");
    assert!(text.starts_with("error[E0201]: undefined name\n"), "{text}");
    assert!(text.contains("at m.pacto:3:17"), "{text}");
}

#[test]
fn every_error_is_collected_not_just_the_first() {
    let errors = diagnose("module m\nop f(a: u64) -> (r: u64)\n  requires: r > 0\n  ensures: x == value\n");
    let codes: Vec<&str> = errors.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["E0205", "E0201", "E0204"]);
}

#[test]
fn comparisons_do_not_chain() {
    let errors = diagnose("module m\nop f(a: u64) -> (r: u64)\n  ensures: a < r < 5\n");
    assert_eq!(errors[0].code, "E0102");
}

#[test]
fn precedence_matches_rust() {
    use pacto_core::ast::{BinOp, ExprKind};
    let src = "module m\nop f(a: u64) -> (r: u64)\n  ensures: r == a + 2 * 3 || a > 1 ==> r > 0\n";
    let file = pacto_core::parser::parse(src).unwrap();
    let ExprKind::Binary(top, lhs, _) = &file.ops[0].ensures[0].kind else { panic!() };
    assert_eq!(*top, BinOp::Implies);
    let ExprKind::Binary(or, eq, _) = &lhs.kind else { panic!() };
    assert_eq!(*or, BinOp::Or);
    let ExprKind::Binary(eq_op, _, sum) = &eq.kind else { panic!() };
    assert_eq!(*eq_op, BinOp::Eq);
    let ExprKind::Binary(add, _, product) = &sum.kind else { panic!() };
    assert_eq!(*add, BinOp::Add);
    assert!(matches!(product.kind, ExprKind::Binary(BinOp::Mul, _, _)));
}

/// `store` and `wrapping` are words only where an item begins, so the fields of an entity end
/// where one of them does. Without that, the `store` after an entity with no invariant was read
/// as one more field and its name as that field's type. Every store in `specs/valid` follows an
/// entity that has an invariant, which is why none of them caught it.
#[test]
fn an_item_may_follow_an_entity_that_states_no_invariant() {
    let entity = "module m\ncapability Keeper\nentity Nest\n  balance: u64\n\n";
    let store = format!("{entity}store nests(n: u32) -> Nest\n  needs: Keeper\n");
    assert_eq!(diagnose(&store), vec![], "a store may follow it");
    let wrapping = format!("{entity}wrapping op next(seed: u64) -> (out: u64)\n  ensures: out == seed\n");
    assert_eq!(diagnose(&wrapping), vec![], "and so may a wrapping op");
}

/// The same words are ordinary names elsewhere, fields included.
#[test]
fn a_field_may_be_called_store_or_atomic_or_wrapping() {
    let src =
        "module m\nentity Thing\n  store: u64\n  atomic: u32\n  wrapping: u8\n\nop read(t: Thing) -> (n: u64)\n  ensures: n == t.store\n";
    assert_eq!(diagnose(src), vec![]);
}

//! Entities in the front end: what is accepted, what they lower to, what gets generated.

use pacto_core::ir::{slots, Module};
use pacto_core::{guard, prompt, rustgen};

const HEAD: &str = "module bank
entity Account
  balance: u64 where value <= 1000
  open: bool
  invariant: open ==> balance > 0
";

fn compile(rest: &str) -> Result<Module, Vec<&'static str>> {
    pacto_core::compile(&format!("{HEAD}{rest}")).map_err(|errors| errors.iter().map(|e| e.code).collect())
}

#[test]
fn a_parameter_that_is_an_entity_becomes_one_variable_per_field() {
    let module = compile("op close(account: Account, fee: u64) -> (after: Account)\n  ensures: !after.open\n").unwrap();
    let op = &module.ops[0];
    let names: Vec<&str> = op.inputs.iter().map(|var| var.name.as_str()).collect();
    assert_eq!(names, ["account.balance", "account.open", "fee"]);
    // The first field carries its own condition and the invariant, both over the dotted names.
    let texts: Vec<&str> = op.inputs[0].refinements.iter().map(|clause| clause.text.as_str()).collect();
    assert_eq!(texts, ["account.balance <= 1000", "account.open ==> account.balance > 0"]);
    assert_eq!(op.inputs[0].refinements[1].id, "bank.close.account.invariant.0");
    assert_eq!(op.inputs[0].id, "bank.close.account.balance");
    // The signature still has two parameters and one output.
    let shape: Vec<(&str, Option<&str>, usize)> = slots(&op.inputs).iter().map(|slot| (slot.name, slot.entity, slot.vars.len())).collect();
    assert_eq!(shape, [("account", Some("bank.Account"), 2), ("fee", None, 1)]);
    assert_eq!(rustgen::signature(op), "pub fn close(account: Account, fee: u64) -> Account");
    assert_eq!(module.entities[0].invariants[0].text, "open ==> balance > 0");
}

#[test]
fn what_a_contract_cannot_do_with_an_entity() {
    let rejected = |rest: &str| compile(rest).unwrap_err();
    // An entity is not a number, and two entities are not compared whole.
    assert_eq!(rejected("op f(a: Account) -> (r: u64)\n  ensures: r == a\n"), ["E0203"]);
    assert_eq!(rejected("op f(a: Account) -> (b: Account)\n  ensures: b == a\n"), ["E0214"]);
    assert_eq!(rejected("op f(a: Account) -> (r: u64)\n  ensures: r == a.missing\n"), ["E0201"]);
    assert_eq!(rejected("op f(a: Account where value > 0) -> (r: u64)\n"), ["E0214"]);
    // An entity can hold another, but not itself, directly or through a third.
    assert_eq!(rejected("entity Node\n  next: Node\n  size: u64\n"), ["E0214"]);
    assert_eq!(rejected("entity A\n  b: B\n  n: u64\nentity B\n  a: A\n  m: u64\n"), ["E0214", "E0214"]);
    assert_eq!(rejected("entity Pair\n  first: Account where value > 0\n  second: u64\n"), ["E0214"]);
    assert_eq!(rejected("entity Odd\n  new: u64\n"), ["E0202"]);
    assert_eq!(rejected("entity Odd\n  a: u64\n  a: u64\n"), ["E0202"]);
    assert_eq!(rejected("entity Odd\n  a: u64\n  invariant: a + 1\n"), ["E0203"]);
    assert_eq!(rejected("entity Odd\n  a: u64\n  invariant: b > 0\n"), ["E0201"]);
    assert_eq!(rejected("entity Account\n  a: u64\n"), ["E0202"]);
}

#[test]
fn the_generated_record_can_only_be_built_through_its_check() {
    let module = compile("op keep(account: Account) -> (after: Account)\n  ensures: after.balance == account.balance\n").unwrap();
    let code = pacto_core::surface::proved_module(&module, &["account".to_string()]);
    assert!(code.contains("    pub(crate) balance: u64,\n    pub(crate) open: bool,\n"), "{code}");
    assert!(code.contains("pub fn new(balance: u64, open: bool) -> Option<Self>"), "{code}");
    assert!(code.contains("guard::le(guard::int(self.balance as i128), guard::int(1000)),"), "{code}");
    assert!(code.contains("guard::implies(Some(self.open), || guard::gt(guard::int(self.balance as i128), guard::int(0))),"), "{code}");
    assert!(code.contains("pub fn balance(&self) -> u64"), "{code}");
    // On its own, for compiling one function, the record is plain.
    assert!(rustgen::isolated(&module.ops[0], "account").contains("pub struct Account {\n    pub balance: u64,\n    pub open: bool,\n}"));
}

#[test]
fn the_runtime_checks_are_valid_rust_that_never_wraps() {
    assert!(syn::parse_file(guard::RUNTIME).is_ok());
    assert!(!guard::RUNTIME.contains("wrapping"));
}

#[test]
fn the_prompt_shows_the_record_and_how_to_handle_it() {
    let module = compile("op keep(account: Account) -> (after: Account)\n  ensures: after.balance == account.balance\n").unwrap();
    let request = prompt::Request { op: &module.ops[0], limits: &Default::default(), attempt: 1, feedback: &[] };
    let text = prompt::prompt(&request);
    assert!(text.contains("## Records\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub struct Account {"), "{text}");
    assert!(text.contains("where: account.open ==> account.balance > 0"), "{text}");
}

//! Several modules checked together: names across files, the error catalog and the rules of a project.

use pacto_core::project::{compile, Project, Rules, Source};

const ERRORS: &str = "module errors\n\nerror InsufficientBalance\nerror LimitExceeded\n";
const MONEY: &str = "module money

type Amount = u64 where value <= 1_000_000

op fee(amount: Amount, rate: u64 where value <= 10_000) -> (charged: u64)
  ensures: charged == amount * rate / 10_000
";
const PAYMENTS: &str = "module payments

op debit(balance: money.Amount, amount: money.Amount where value > 0) -> (updated: u64)
  uses: money.fee
  ensures: updated <= balance
  error: InsufficientBalance when balance < amount
";

fn source(path: &str, text: &str) -> Source {
    Source { path: path.to_string(), text: text.to_string() }
}

fn shop(payments: &str) -> Vec<Source> {
    vec![source("errors/errors.pacto", ERRORS), source("payments.pacto", payments), source("shared/money.pacto", MONEY)]
}

fn built(sources: &[Source]) -> Project {
    compile(sources, &Rules::default()).unwrap()
}

/// (code, file) of every error.
fn rejected(sources: &[Source]) -> Vec<(&'static str, String)> {
    let errors = compile(sources, &Rules::default()).unwrap_err();
    errors.into_iter().map(|error| (error.code, error.file.unwrap_or_default())).collect()
}

#[test]
fn a_type_and_an_operation_of_another_module_are_named_with_its_module() {
    let project = built(&shop(PAYMENTS));
    let debit = project.op("payments.debit").unwrap();
    // The alias is resolved where it is used: the operation is self-contained.
    assert_eq!(debit.inputs[0].refinements[0].text, "balance <= 1000000");
    assert_eq!(debit.inputs[1].refinements.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["amount <= 1000000", "amount > 0"]);
    assert_eq!(debit.uses[0].id, "money.fee");
    assert_eq!(debit.uses[0].ensures[0].text, "charged == amount * rate / 10000");
    assert_eq!(debit.module(), "payments");
    assert_eq!(project.errors, ["InsufficientBalance", "LimitExceeded"]);
    assert!(project.units.iter().find(|unit| unit.module.id == "money").unwrap().shared);
}

#[test]
fn a_name_from_a_module_that_does_not_exist_is_rejected_in_its_file() {
    let unknown_type = PAYMENTS.replace("balance: money.Amount", "balance: cash.Amount");
    assert_eq!(rejected(&shop(&unknown_type)), [("E0206", "payments.pacto".to_string())]);
    let unknown_op = PAYMENTS.replace("uses: money.fee", "uses: money.tax");
    assert_eq!(rejected(&shop(&unknown_op)), [("E0201", "payments.pacto".to_string())]);
    // Unqualified, the name is looked up in the module itself.
    let unqualified = PAYMENTS.replace("uses: money.fee", "uses: fee");
    assert_eq!(rejected(&shop(&unqualified)), [("E0201", "payments.pacto".to_string())]);
}

#[test]
fn a_cycle_across_modules_is_rejected() {
    let a = "module a\nop first(x: u64) -> (r: u64)\n  uses: b.second\n  ensures: r == x\n";
    let b = "module b\nop second(x: u64) -> (r: u64)\n  uses: a.first\n  ensures: r == x\n";
    let found = rejected(&[source("a.pacto", a), source("b.pacto", b)]);
    assert_eq!(found, [("E0207", "a.pacto".to_string()), ("E0207", "b.pacto".to_string())]);
}

#[test]
fn an_operation_can_only_return_errors_of_the_catalog() {
    let invented = PAYMENTS.replace("InsufficientBalance", "NotEnoughMoney");
    assert_eq!(rejected(&shop(&invented)), [("E0209", "payments.pacto".to_string())]);
    // A lone file has no catalog and declares its errors where it uses them.
    assert!(pacto_core::compile("module m\nop f(a: u64) -> (r: u64)\n  ensures: r == a\n  error: Anything when a == 0\n").is_ok());
}

#[test]
fn errors_are_declared_only_in_the_catalog_and_only_once() {
    let outside = format!("{PAYMENTS}\nerror Stray\n");
    assert_eq!(rejected(&shop(&outside)), [("E0211", "payments.pacto".to_string())]);
    let mut twice = shop(PAYMENTS);
    twice.push(source("errors/more.pacto", "module more\nerror LimitExceeded\n"));
    assert_eq!(rejected(&twice), [("E0202", "errors/more.pacto".to_string())]);
}

#[test]
fn an_error_declaration_after_an_operation_is_not_one_of_its_clauses() {
    let catalog = "module errors\nerror First\nerror Second\n";
    let project = built(&[source("errors/errors.pacto", catalog)]);
    assert_eq!(project.errors, ["First", "Second"]);
    let file =
        pacto_core::parser::parse("module m\nop f(a: u64) -> (r: u64)\n  ensures: r == a\n  error: E when a == 0\nerror Later\n").unwrap();
    assert_eq!((file.ops[0].errors.len(), file.errors.len()), (1, 1));
}

#[test]
fn two_files_cannot_declare_the_same_module() {
    let mut sources = shop(PAYMENTS);
    sources.push(source("shared/cash.pacto", MONEY));
    assert_eq!(rejected(&sources), [("E0210", "shared/cash.pacto".to_string())]);
}

#[test]
fn repeating_a_shared_type_is_rejected() {
    let copy = PAYMENTS.replace("op debit", "type Money = u64 where value <= 1_000_000\n\nop debit");
    let errors = compile(&shop(&copy), &Rules::default()).unwrap_err();
    assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0213"]);
    assert_eq!(errors[0].detail, "type `Money` repeats `money.Amount`");
    // A different bound is a different type.
    let other = PAYMENTS.replace("op debit", "type Money = u64 where value <= 999\n\nop debit");
    assert!(compile(&shop(&other), &Rules::default()).is_ok());
}

#[test]
fn repeating_a_shared_contract_is_rejected_even_with_other_names() {
    let copy = format!("{PAYMENTS}\nop commission(base: u64 where value <= 1_000_000, pct: u64 where value <= 10_000) -> (out: u64)\n  ensures: out == base * pct / 10_000\n");
    let errors = compile(&shop(&copy), &Rules::default()).unwrap_err();
    assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0213"]);
    assert_eq!(errors[0].detail, "operation `commission` has the same contract as `money.fee`");
    let different = copy.replace("base * pct / 10_000", "base * pct / 100");
    assert!(compile(&shop(&different), &Rules::default()).is_ok());
}

#[test]
fn contract_files_and_modules_have_a_size_limit() {
    let rules = Rules { max_file_lines: 5, max_operations: 1, ..Rules::default() };
    let two = "module m\nop f(a: u64) -> (r: u64)\n  ensures: r == a\nop g(a: u64) -> (r: u64)\n  ensures: r == a\n\n\n";
    let errors = compile(&[source("m.pacto", two)], &rules).unwrap_err();
    assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0611", "E0611"]);
    assert_eq!(errors[0].detail, "7 lines; the limit is 5");
    assert_eq!(errors[1].detail, "module `m` has 2 operations; the limit is 1");
}

#[test]
fn every_file_with_a_syntax_error_is_reported() {
    let sources = [source("a.pacto", "module a\nop"), source("b.pacto", "module b\ntype"), source("c.pacto", "module c\n")];
    assert_eq!(rejected(&sources), [("E0102", "a.pacto".to_string()), ("E0102", "b.pacto".to_string())]);
}

#[test]
fn the_contract_of_a_dependency_is_part_of_the_dependent() {
    let before = built(&shop(PAYMENTS));
    let stricter = MONEY.replace("value <= 10_000", "value <= 5_000");
    let after =
        built(&[source("errors/errors.pacto", ERRORS), source("payments.pacto", PAYMENTS), source("shared/money.pacto", &stricter)]);
    assert_ne!(before.op("payments.debit"), after.op("payments.debit"));
    // A shared type is inlined, so changing it changes whoever uses it.
    let wider = MONEY.replace("value <= 1_000_000", "value <= 2_000_000");
    let after = built(&[source("errors/errors.pacto", ERRORS), source("payments.pacto", PAYMENTS), source("shared/money.pacto", &wider)]);
    assert_ne!(before.op("payments.debit").unwrap().inputs, after.op("payments.debit").unwrap().inputs);
}

#[test]
fn the_map_shows_contracts_and_dependencies_and_no_implementation() {
    let project = built(&shop(PAYMENTS));
    let status = [("money.fee".to_string(), "implemented".to_string())].into_iter().collect();
    let text = pacto_core::map::to_text("shop", &project, &status);
    assert!(text.contains("module money (shared/money.pacto)  [shared]"), "{text}");
    assert!(text.contains("pub fn fee(amount: u64, rate: u64) -> u64   [implemented]"), "{text}");
    assert!(text.contains("      used by: payments.debit"), "{text}");
    assert!(text.contains("      uses: money.fee"), "{text}");
    let json = pacto_core::map::to_json("shop", &project, &status);
    assert_eq!(json["modules"][1]["operations"][0]["uses"][0], "money.fee");
    assert_eq!(json["modules"][1]["operations"][0]["status"], "unknown");
    assert_eq!(json["errors"][1], "LimitExceeded");
}

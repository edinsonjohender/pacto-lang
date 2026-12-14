//! Stores and atomic operations, as far as the contract alone decides them. No solver here.

use pacto_core::architecture::Layer;
use pacto_core::project::{self, Rules, Source};
use pacto_core::{check, ir, parser, surface};

const BANK: &str = include_str!("../../../specs/valid/46_bank.pacto");

/// The codes and details of what is wrong with `BANK` after one piece of text is replaced.
fn broken(from: &str, to: &str) -> Vec<(&'static str, String)> {
    assert!(BANK.contains(from), "{from}");
    let file = parser::parse(&BANK.replace(from, to)).unwrap();
    check::check(&file).into_iter().map(|error| (error.code, error.detail)).collect()
}

fn one(from: &str, to: &str) -> (&'static str, String) {
    let found = broken(from, to);
    assert_eq!(found.len(), 1, "{found:?}");
    found.into_iter().next().unwrap()
}

#[test]
fn an_atomic_operation_is_lowered_with_everything_it_names() {
    let module = ir::lower(&parser::parse(BANK).unwrap());
    let store = &module.stores[0];
    assert_eq!(
        (store.id.as_str(), store.entity.as_str(), &store.needs),
        ("bank.accounts", "bank.Account", &vec!["bank.Teller".to_string()])
    );
    assert_eq!(store.key.iter().map(|var| var.name.as_str()).collect::<Vec<_>>(), ["branch", "number"]);
    let atomic = &module.atomics[0];
    assert_eq!(atomic.run.op.id, "bank.move_money");
    assert_eq!(
        atomic.loads.iter().map(|load| (load.name.as_str(), load.missing.as_str())).collect::<Vec<_>>(),
        [("source", "UnknownAccount"), ("target", "UnknownAccount")]
    );
    // What is loaded carries the invariants of its entity: they are what the proof may assume.
    let source: Vec<&str> = atomic.loads[0].vars.iter().map(|var| var.name.as_str()).collect();
    assert_eq!(source, ["source.balance", "source.limit"]);
    assert_eq!(atomic.loads[0].vars[0].refinements.last().unwrap().text, "source.balance <= source.limit");
    assert_eq!(atomic.outputs, ["left"]);
    // An atomic operation is not something a generator is asked to write.
    assert_eq!(module.ops.iter().map(|op| op.name.as_str()).collect::<Vec<_>>(), ["open_session", "move_money"]);
}

#[test]
fn everything_loaded_has_an_error_for_when_it_is_not_there() {
    let (code, detail) = one("  error: UnknownAccount when missing target\n", "");
    assert_eq!((code, detail.as_str()), ("E0460", "`target` may not be there: declare one `error: Name when missing target`"));
    let details: Vec<String> = broken("when missing target", "when missing amount").into_iter().map(|(_, detail)| detail).collect();
    assert_eq!(
        details,
        ["`target` may not be there: declare one `error: Name when missing target`", "`amount` is not something this operation loads"]
    );
}

#[test]
fn what_the_proved_operation_returns_replaces_something_that_was_loaded() {
    let (code, detail) = one(", target = credited", "");
    assert_eq!(
        (code, detail.as_str()),
        ("E0460", "`credited` is returned by `runs` and saved 0 time(s): what changes is saved once, or not returned")
    );
    // A save names what was loaded: there is no key to get wrong, and no entry that was not read first.
    let (_, detail) = one("saves: source = debited", "saves: amount = debited");
    assert_eq!(detail, "`amount` is not something this operation loads");
    let found = broken("target = credited", "source = credited");
    assert_eq!(found[0].1, "`source` is saved twice");
    let found = broken("saves: source = debited", "saves: source = left");
    assert_eq!(found[0].1, "`left` is not a result of `runs` of the entity `source` holds");
    // The old form, a store and a key written out, is no longer a save.
    let old = parser::parse(&BANK.replace("saves: source = debited", "saves: accounts(branch, from) = debited"));
    assert_eq!(old.err().map(|error| error.code), Some("E0102"));
}

#[test]
fn keys_and_arguments_are_checked_against_what_they_name() {
    let (code, detail) = one("accounts(branch, from), target", "accounts(from), target");
    assert_eq!((code, detail.as_str()), ("E0460", "the key of `accounts` has 2 part(s); 1 given"));
    let found = broken("accounts(branch, from), target", "accounts(from, branch), target");
    assert_eq!(found[0].1, "`from` is not an input of the type of `branch`, part of the key of `accounts`");
    let found = broken("move_money(source, target, amount)", "move_money(source, amount, target)");
    assert_eq!(found[0].1, "`amount` is not of the type of `target`, an input of `move_money`");
    assert_eq!(broken("source = accounts(branch, from)", "source = ledger(branch, from)")[0].0, "E0201");
    let found = broken("runs: move_money(source, target, amount) -> (debited, credited, left)", "runs: open_session(from) -> (left)");
    assert_eq!(found[0].1, "`runs` takes an operation with a body, no effects and no `grants`: `open_session` is not one");
    let (_, detail) = one("-> (left: u64)\n  needs: Teller", "-> (left: u32)\n  needs: Teller");
    assert_eq!(detail, "`left` is not a plain result of `runs` with this type and no `where`");
}

#[test]
fn a_transaction_is_opened_only_by_who_holds_the_capability_of_the_store() {
    let (code, detail) = one("-> (left: u64)\n  needs: Teller\n", "-> (left: u64)\n");
    assert_eq!(
        (code, detail.as_str()),
        ("E0430", "`transfer` opens a transaction on `accounts`, which needs `bank.Teller`; declare `needs: bank.Teller`")
    );
    let found = broken("-> Account\n  needs: Teller\n", "-> Account\n");
    assert_eq!(found[0], ("E0430", "store `accounts` says who may open a transaction on it: declare `needs`".to_string()));
}

#[test]
fn the_generated_code_returns_every_error_before_the_first_save() {
    let module = ir::lower(&parser::parse(BANK).unwrap());
    let public = surface::public_module(&module);
    let body = &public[public.find("pub fn transfer<S: proved::Stores>").unwrap()..];
    let at = |text: &str| body.find(text).unwrap_or_else(|| panic!("{text}\n{body}"));
    let order = [
        at("return Err(Error::Rejected)"),
        at("stores.begin()"),
        at("order_accounts.sort_by_key(|&index| [(branch, from,), (branch, to,)][index]);"),
        at("0 => transaction.load_accounts(branch, from),"),
        at("_ => transaction.load_accounts(branch, to),"),
        at(".map_err(|_| Error::Unavailable)?;"),
        at("let source = source.ok_or(Error::UnknownAccount)?;"),
        at("let target = target.ok_or(Error::UnknownAccount)?;"),
        at("crate::proved::bank::move_money(source, target, amount)?"),
        at("0 => transaction.save_accounts(branch, from, debited),"),
        at("_ => transaction.save_accounts(branch, to, credited),"),
        at("transaction.commit().map_err(|_| Error::Aborted)?;"),
        at("Ok(left)"),
    ];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{body}");
    assert!(body.contains("_held0: &crate::bank::Teller"));
    assert!(public.contains("Stores, Transaction}"));
    let proved = surface::proved_module(&module, &["true".to_string(), "todo!()".to_string()]);
    assert!(proved.contains(
        "fn load_accounts(&mut self, branch: u16, number: u32) -> Result<Option<crate::proved::bank::Account>, crate::errors::StoreFailure>;"
    ));
    let errors = surface::errors_module(&[], true);
    assert!(errors.contains("    Aborted,\n") && errors.contains("    Unavailable,\n") && errors.contains("pub struct StoreFailure;"));
    assert!(!surface::errors_module(&[], false).contains("Aborted"));
}

#[test]
fn an_atomic_operation_is_a_use_of_storage_for_its_layer() {
    let errors = "module errors\nerror Denied\nerror InsufficientBalance\nerror LimitExceeded\nerror UnknownAccount\n";
    let sources =
        [Source { path: "errors/errors.pacto".into(), text: errors.into() }, Source { path: "bank.pacto".into(), text: BANK.into() }];
    let layer = |effects: &[&str]| Layer {
        name: "core".into(),
        modules: vec!["bank".into()],
        uses: vec![],
        effects: Some(effects.iter().map(|e| e.to_string()).collect()),
    };
    assert!(project::compile(&sources, &Rules { layers: vec![layer(&["storage"])], ..Rules::default() }).is_ok());
    let refused = project::compile(&sources, &Rules { layers: vec![layer(&[])], ..Rules::default() }).err().unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].detail, "layer `core` may not have effect `storage`, and `transfer` is an atomic operation");
}

#[test]
fn a_chain_of_calls_too_long_to_follow_is_taken_to_write() {
    // 70 operations, each using the next; the last one uses an external that only reads.
    let mut text = "module deep\nextern op peek(key: u32) -> (found: bool)\n  effects: storage(read)\n".to_string();
    for index in 0..70 {
        let next = if index == 69 { "peek".to_string() } else { format!("step{}", index + 1) };
        text.push_str(&format!("op step{index}(key: u32) -> (found: bool)\n  uses: {next}\n  effects: storage\n"));
    }
    let module = ir::lower(&parser::parse(&text).unwrap());
    let writes = |name: &str| module.ops.iter().find(|op| op.name == name).unwrap().writes;
    assert!(!writes("step69") && !writes("step10"), "a short chain that only reads does not write");
    assert!(writes("step0"), "past the depth the walk follows, the answer is the safe one");
}

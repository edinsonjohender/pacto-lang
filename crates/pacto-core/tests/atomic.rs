//! Reading and writing storage, and `non_atomic`, as far as the contracts alone decide them. No solver here.

use pacto_core::diag::Diagnostic;
use pacto_core::{atomic, rustgen};

const HEAD: &str = "module ledger
extern op read_entry(id: u32) -> (amount: u64)
  effects: storage(read)
extern op write_entry(id: u32, amount: u64) -> (saved: bool)
  effects: storage(write)
extern op legacy(id: u32) -> (saved: bool)
  effects: storage
extern op now() -> (seconds: u64)
  effects: time
";

fn errors(rest: &str) -> Vec<(&'static str, String)> {
    pacto_core::compile(&format!("{HEAD}{rest}")).err().unwrap_or_default().into_iter().map(|e| (e.code, e.detail)).collect()
}

fn codes(rest: &str) -> Vec<&'static str> {
    errors(rest).into_iter().map(|(code, _)| code).collect()
}

#[test]
fn storage_is_read_or_written_and_an_unqualified_one_is_written() {
    let module = pacto_core::compile(&format!(
        "{HEAD}op lookup(id: u32) -> (amount: u64)\n  uses: read_entry\n  effects: storage\nop post(id: u32) -> (saved: bool)\n  uses: read_entry, write_entry\n  effects: storage\n"
    ))
    .unwrap();
    let writes: Vec<(&str, bool)> = module.externals.iter().chain(&module.ops).map(|op| (op.name.as_str(), op.writes)).collect();
    assert_eq!(writes, [("read_entry", false), ("write_entry", true), ("legacy", true), ("now", false), ("lookup", false), ("post", true)]);
    // Whoever reads the contract sees which it is, written or not.
    assert_eq!(rustgen::contract(&module.ops[0]), ["effects: storage(read)"]);
    assert_eq!(rustgen::contract(&module.ops[1]), ["effects: storage(write)"]);
}

#[test]
fn what_an_operation_says_about_storage_is_what_its_dependencies_make_it() {
    let reads = "op lookup(id: u32) -> (amount: u64)\n  uses: read_entry\n  effects: storage(write)\n";
    assert_eq!(errors(reads), [("E0420", "`lookup` declares `storage(write)`; what it uses makes it `storage(read)`".to_string())]);
    let writes = "op post(id: u32) -> (saved: bool)\n  uses: write_entry\n  effects: storage(read)\n";
    assert_eq!(codes(writes), ["E0420"]);
    assert_eq!(codes("op post(id: u32) -> (saved: bool)\n  uses: write_entry\n  effects: storage(write)\n"), Vec::<&str>::new());
    // Through another operation of the module, not only directly.
    let through = "op post(id: u32) -> (saved: bool)\n  uses: write_entry\n  effects: storage\nop batch(id: u32) -> (saved: bool)\n  uses: post\n  effects: storage(read)\n";
    assert_eq!(codes(through), ["E0420"]);
    assert_eq!(codes("extern op wipe() -> (done: bool)\n  effects: storage(erase)\n"), ["E0420"]);
    assert_eq!(codes("op age(born: u64) -> (seconds: u64)\n  uses: now\n  effects: time(read)\n"), ["E0420"]);
}

#[test]
fn an_exception_has_a_reason_and_something_to_excuse() {
    let post =
        |clause: &str| format!("op post(id: u32) -> (saved: bool)\n  uses: write_entry\n  effects: storage\n  non_atomic: {clause}\n");
    assert_eq!(codes(&post("several_writes \"the second write is idempotent\"")), Vec::<&str>::new());
    assert_eq!(codes(&post("several_writes \"  \"")), ["E0450"]);
    assert_eq!(codes(&post("several_writes idempotent")), ["E0102"]);
    assert_eq!(codes(&post("several_writes \"never closed")), ["E0101"]);
    // An exception names the one rule it leaves aside, and names it once.
    assert_eq!(codes(&post("\"no rule named\"")), ["E0102"]);
    assert_eq!(
        errors(&post("anything \"a reason\"")),
        [(
            "E0450",
            "`non_atomic` names the rule it leaves aside, `several_writes` or `write_before_error`: `anything` is neither".to_string()
        )]
    );
    assert_eq!(
        errors(&post("several_writes \"a\", several_writes \"b\"")),
        [("E0450", "`several_writes` is left aside twice".to_string())]
    );
    assert_eq!(codes(&post("several_writes \"a\", write_before_error \"b\"")), Vec::<&str>::new());
    let reads =
        "op lookup(id: u32) -> (amount: u64)\n  uses: read_entry\n  effects: storage\n  non_atomic: several_writes \"just in case\"\n";
    assert_eq!(
        errors(reads),
        [("E0450", "`lookup` does not write to storage through other operations: `non_atomic` excuses nothing".to_string())]
    );
    let module = pacto_core::compile(&format!("{HEAD}{}", post("several_writes \"the second write is idempotent\""))).unwrap();
    let excuse = &module.ops[0].non_atomic[0];
    assert_eq!((excuse.risk.as_str(), excuse.reason.as_str()), ("several_writes", "the second write is idempotent"));
    assert_eq!(
        rustgen::contract(&module.ops[0]),
        ["effects: storage(write)", "non_atomic: several_writes \"the second write is idempotent\""]
    );
}

fn risk(code: &'static str) -> Diagnostic {
    Diagnostic::new(code, "found by the proof")
}

#[test]
fn a_risk_is_an_error_unless_the_contract_takes_it_or_the_project_only_warns() {
    let module = pacto_core::compile(&format!(
        "{HEAD}op post(id: u32) -> (saved: bool)\n  uses: write_entry\n  effects: storage\nop settle(id: u32) -> (saved: bool)\n  uses: write_entry\n  effects: storage\n  non_atomic: several_writes \"on purpose\"\n"
    ))
    .unwrap();
    let (post, settle) = (&module.ops[0], &module.ops[1]);
    let codes = |found: &[Diagnostic]| found.iter().map(|e| e.code).collect::<Vec<_>>();
    let both = || vec![risk("E0520"), risk("E0570"), risk("E0571")];
    // Deny, the default: everything stands.
    let (errors, notes) = atomic::settle(post, both(), false);
    assert_eq!((codes(&errors), codes(&notes)), (vec!["E0570", "E0571", "E0520"], vec![]));
    // Warn: the two risks are notes; a broken contract is still an error.
    let (errors, notes) = atomic::settle(post, both(), true);
    assert_eq!((codes(&errors), codes(&notes)), (vec!["E0520"], vec!["E0570", "E0571"]));
    // One rule left aside on purpose: that risk is gone and nothing is said. The other rule still stands.
    let (errors, notes) = atomic::settle(settle, both(), false);
    assert_eq!((codes(&errors), codes(&notes)), (vec!["E0571", "E0520"], vec![]));
    // Taken on purpose and not there: the exception is the thing to remove.
    let (errors, notes) = atomic::settle(settle, Vec::new(), false);
    assert_eq!((codes(&errors), codes(&notes)), (vec![], vec!["W0572"]));
}

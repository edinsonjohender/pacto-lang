//! Atomic operations: what the solver proves about their contract, and the generated code at work.

use pacto::commands::Options;
use pacto::z3::Solver;
use pacto::{assemble, init};
use pacto_core::transaction;

const BANK: &str = include_str!("../../../specs/valid/46_bank.pacto");
const SHELL: &str = include_str!("data/bank_shell.rs");

/// What is proved false about `transfer` after one piece of the contract is replaced.
fn proved(from: &str, to: &str) -> Vec<(&'static str, String, Option<String>)> {
    assert!(BANK.contains(from), "{from}");
    let module = pacto::compile(&BANK.replace(from, to)).unwrap();
    let errors = transaction::check(&module.atomics[0], &Solver::locate().unwrap());
    errors.into_iter().map(|error| (error.code, error.detail, error.counterexample.map(|found| format!("{found:?}")))).collect()
}

#[test]
fn the_contract_as_written_is_proved() {
    assert_eq!(proved("module bank", "module bank"), vec![]);
}

#[test]
fn two_names_for_one_entry_are_found_with_the_input_that_makes_them_one() {
    let found = proved("  requires: from != to\n", "");
    let details: Vec<&str> = found.iter().map(|(_, detail, _)| detail.as_str()).collect();
    assert_eq!(details, ["`source` and `target` may be the same entry of `accounts`: require their keys to differ"]);
    assert!(found.iter().all(|(code, _, _)| *code == "E0573"));
    let example = found[0].2.clone().unwrap();
    assert!(example.contains(r#""from": "0""#) && example.contains(r#""to": "0""#), "{example}");
}

#[test]
fn a_composite_key_differs_when_any_of_its_parts_does() {
    // Same number in two branches: a different entry, as long as the branches differ.
    let between = "atomic op transfer(branch: u16, other: u16, number: u32, amount: u64) -> (left: u64)
  needs: Teller
  requires: amount > 0
  requires: branch != other
  loads: source = accounts(branch, number), target = accounts(other, number)
  runs: move_money(source, target, amount) -> (debited, credited, left)
  saves: source = debited, target = credited
  error: UnknownAccount when missing source
  error: UnknownAccount when missing target
";
    let whole = &BANK[BANK.find("atomic op transfer").unwrap()..];
    assert_eq!(proved(whole, between), vec![]);
    let found = proved(whole, &between.replace("  requires: branch != other\n", ""));
    assert_eq!(found.iter().map(|(code, _, _)| *code).collect::<Vec<_>>(), ["E0573"]);
}

#[test]
fn the_operation_it_runs_is_called_inside_its_contract() {
    let found = proved("  requires: amount > 0\n", "");
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].0, found[0].1.as_str()), ("E0524", "`bank.move_money` may be run outside what it requires"));
    assert!(found[0].2.clone().unwrap().contains(r#""amount": "0""#));
    // The same fact as a refined input instead of a `requires`.
    assert_eq!(
        proved(
            "amount: u64) -> (left: u64)\n  needs: Teller\n  requires: amount > 0",
            "amount: u64 where value > 0) -> (left: u64)\n  needs: Teller"
        ),
        vec![]
    );
}

#[test]
fn a_contract_nobody_can_meet_is_refused() {
    let found = proved("requires: from != to", "requires: from != to && from == to");
    assert_eq!(found.iter().map(|(code, _, _)| *code).collect::<Vec<_>>(), ["E0501"]);
}

#[test]
fn the_generated_transfer_is_all_or_nothing_against_a_real_shell() {
    let dir = std::env::temp_dir().join(format!("pacto-stores-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("bank")).ok);
    std::fs::remove_file(dir.join("contracts/payments.pacto")).unwrap();
    std::fs::remove_file(dir.join("contracts/shared/money.pacto")).unwrap();
    std::fs::write(dir.join("contracts/bank.pacto"), BANK).unwrap();
    let errors = "module errors\n\nerror Denied\nerror InsufficientBalance\nerror LimitExceeded\nerror UnknownAccount\n";
    std::fs::write(dir.join("contracts/errors/errors.pacto"), errors).unwrap();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/46_bank");
    for op in ["open_session", "move_money"] {
        std::fs::create_dir_all(dir.join("fx/bank").join(op)).unwrap();
        std::fs::copy(fixtures.join(op).join("1.rs"), dir.join("fx/bank").join(op).join("1.rs")).unwrap();
    }
    let built = assemble::build(&dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    assert!(pacto::project::map(&dir)
        .text
        .contains("  atomic op transfer(branch: u16, from: u32, to: u32, amount: u64)   [written by Pacto]"));
    // The shell written for the template no longer has its module; the test below is the shell.
    std::fs::write(dir.join("shell/src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::create_dir_all(dir.join("shell/tests")).unwrap();
    std::fs::write(dir.join("shell/tests/bank.rs"), SHELL).unwrap();
    let run =
        std::process::Command::new("cargo").args(["test", "-q", "-p", "bank-shell", "--test", "bank"]).current_dir(&dir).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    assert!(run.status.success() && text.contains("7 passed"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_swap_of_what_is_saved_is_a_sentence_of_the_contract_not_a_key_that_went_unnoticed() {
    // With keys written out, `accounts(branch, from) = credited` passed every rule and nothing tied it
    // to what was loaded. Now the contract says `source = credited` in so many words. It is still
    // accepted: which result replaces which entry is what the contract is there to state.
    let swapped = proved("saves: source = debited, target = credited", "saves: source = credited, target = debited");
    assert_eq!(swapped, vec![]);
}

#[test]
fn what_the_operation_it_runs_needs_the_atomic_operation_must_hold() {
    let text = BANK.replace("capability Teller", "capability Teller\ncapability Auditor").replacen(
        "  ensures: debited.balance + credited",
        "  needs: Auditor\n  ensures: debited.balance + credited",
        1,
    );
    let errors = pacto::compile(&text).err().unwrap();
    let details: Vec<&str> = errors.iter().map(|error| error.detail.as_str()).collect();
    assert_eq!(details, ["`transfer` runs `move_money`, which needs `bank.Auditor`; declare `needs: bank.Auditor`"]);
    assert_eq!(errors[0].code, "E0430");
}

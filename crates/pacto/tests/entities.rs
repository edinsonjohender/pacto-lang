//! Entities: records with invariants, proved field by field and guarded where hand-written code builds them.

use pacto::commands::{self, Options, Outcome};
use pacto::ir::Module;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto::{assemble, init};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const BANK: &str = "module bank
entity Account
  balance: u64
  limit: u64 where value <= 1_000_000
  invariant: balance <= limit
entity Wallet
  balance: u64
  limit: u64
op headroom(account: Account) -> (room: u64)
  ensures: room == account.limit - account.balance
op shrink(account: Account, limit: u64 where value <= 1_000_000) -> (after: Account)
  ensures: after.limit == limit && after.balance == account.balance
  error: BelowBalance when limit < account.balance
op room_for(balance: u64, limit: u64) -> (room: u64)
  uses: headroom
  ensures: balance <= limit && limit <= 1_000_000 ==> room == limit - balance
op pick(a: Account, b: Account) -> (richer: Account)
  ensures: richer.balance >= a.balance && richer.balance >= b.balance
op as_wallet(account: Account) -> (wallet: Wallet)
  ensures: wallet.balance == account.balance && wallet.limit == account.limit
op top_up(account: Account) -> (after: Account)
  ensures: after.balance == account.balance && after.limit == account.limit
";

fn bank() -> Module {
    pacto::compile(BANK).unwrap()
}

fn run(name: &str, body: &str) -> Report {
    let module = bank();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn codes(report: &Report) -> Vec<&str> {
    report.errors.iter().map(|e| e.code).collect()
}

#[test]
fn an_invariant_of_an_input_can_be_relied_on() {
    // Without `balance <= limit` this subtraction could underflow.
    assert_eq!(run("headroom", "account.limit - account.balance").errors, vec![]);
}

#[test]
fn an_invariant_of_an_output_has_to_be_proved() {
    let report = run("top_up", "Account { balance: account.limit + 1, ..account }");
    let details: Vec<&str> = report.errors.iter().filter(|e| e.code == "E0520").map(|e| e.detail.as_str()).collect();
    assert!(details.iter().any(|detail| detail.contains("after.balance <= after.limit")), "{:?}", report.errors);
    // With an error declared for it, the same slip is a missing error.
    assert_eq!(codes(&run("shrink", "Ok(Account { limit, ..account })")), vec!["E0523"]);
    let good = "if limit < account.balance {\n    return Err(ShrinkError::BelowBalance);\n}\nOk(Account { limit, ..account })";
    assert_eq!(run("shrink", good).errors, vec![]);
}

#[test]
fn a_record_passed_to_an_operation_must_meet_its_invariant() {
    let report = run("room_for", "headroom(Account { balance, limit })");
    assert_eq!(codes(&report)[0], "E0524", "{:?}", report.errors);
    let good = "if balance <= limit && limit <= 1_000_000 {\n    headroom(Account { balance, limit })\n} else {\n    0\n}";
    assert_eq!(run("room_for", good).errors, vec![]);
}

#[test]
fn a_record_can_be_the_value_of_an_if() {
    let good = "let richer = if a.balance >= b.balance { a } else { b };\nricher";
    assert_eq!(run("pick", good).errors, vec![]);
    assert_eq!(codes(&run("pick", "let richer = if a.balance <= b.balance { a } else { b };\nricher")), vec!["E0520"]);
}

/// The proof matches fields by name, so it cannot tell two entities with the same fields apart. rustc can.
#[test]
fn rustc_rejects_a_record_of_the_wrong_entity() {
    assert_eq!(codes(&run("as_wallet", "account")), vec!["E0540"]);
    assert_eq!(run("as_wallet", "Wallet { balance: account.balance, limit: account.limit }").errors, vec![]);
}

/// A field assigned inside a loop is unknown after it, whether assigned alone or with its whole record.
#[test]
fn a_loop_forgets_the_fields_it_assigns() {
    let by_field = "let mut after = account;
/// invariant: after.limit == account.limit && after.balance <= after.limit
/// decreases: after.limit - after.balance
while after.balance < after.limit {
    after.balance += 1;
}
after";
    assert_eq!(codes(&run("top_up", by_field)), vec!["E0520"]);
    let whole = by_field.replace("after.balance += 1;", "after = Account { balance: after.balance + 1, ..after };");
    assert_eq!(codes(&run("top_up", &whole)), vec!["E0520"]);
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const ACCOUNTS: &str = "module accounts

entity Account
  balance: money.Amount
  limit: money.Amount
  invariant: balance <= limit

op deposit(account: Account, amount: u64 where value > 0) -> (after: Account)
  ensures: after.balance == account.balance + amount && after.limit == account.limit
  error: InsufficientBalance when account.balance + amount > account.limit
";

const DEPOSIT: &str = "if amount > account.limit - account.balance {
    return Err(DepositError::InsufficientBalance);
}
Ok(Account { balance: account.balance + amount, ..account })
";

const MAIN: &str = "use bank::accounts::{self, Account};

fn main() {
    let account = Account::new(500, 1000).expect(\"valid\");
    println!(\"{:?}\", Account::new(2000, 1000).is_none());
    println!(\"{:?}\", Account::new(5, 2_000_000_000).is_none());
    println!(\"{:?}\", accounts::deposit(account, 100).map(|after| after.balance()));
    println!(\"{:?}\", accounts::deposit(account, 501).is_err());
}
";

/// A project with one entity, built from a fixture, and a shell that uses it.
fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pacto-entities-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("bank")).ok);
    std::fs::write(dir.join("contracts/accounts.pacto"), ACCOUNTS).unwrap();
    std::fs::create_dir_all(dir.join("fx/accounts/deposit")).unwrap();
    std::fs::write(dir.join("fx/accounts/deposit/1.rs"), DEPOSIT).unwrap();
    std::fs::write(dir.join("shell/src/main.rs"), MAIN).unwrap();
    let built = build(&dir);
    assert!(built.ok, "{}", built.text);
    dir
}

fn build(dir: &Path) -> Outcome {
    assemble::build(dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() })
}

fn cargo(dir: &Path, command: &str) -> std::process::Output {
    std::process::Command::new("cargo").args([command, "-q", "-p", "bank-shell"]).current_dir(dir).output().unwrap()
}

#[test]
fn hand_written_code_gets_an_entity_only_through_its_checked_constructor() {
    let dir = project();
    let run = cargo(&dir, "run");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    // Invariant broken; type of a field broken; a proved operation; its declared error.
    assert_eq!(String::from_utf8_lossy(&run.stdout).lines().collect::<Vec<_>>(), ["true", "true", "Ok(600)", "true"]);
    // Building the record directly, around the constructor, does not compile.
    let main = dir.join("shell/src/main.rs");
    std::fs::write(&main, MAIN.replace("Account::new(500, 1000).expect(\"valid\")", "Account { balance: 2000, limit: 1000 }")).unwrap();
    let refused = cargo(&dir, "check");
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("private"), "{}", String::from_utf8_lossy(&refused.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_changed_entity_leaves_generated_code_behind_until_the_next_build() {
    let dir = project();
    let locked = Options { locked: true, ..Options::default() };
    assert!(commands::check(&dir, &locked).ok);
    // A new entity no operation handles: every implementation is still valid, the generated file is not.
    let contract = dir.join("contracts/accounts.pacto");
    std::fs::write(&contract, format!("{ACCOUNTS}\nentity Card\n  spent: u64\n  cap: u64\n  invariant: spent <= cap\n")).unwrap();
    assert!(commands::check(&dir, &Options::default()).ok);
    let behind = commands::check(&dir, &locked);
    assert_eq!(behind.json["errors"][0]["code"], "E0732", "{}", behind.text);
    assert_eq!(behind.json["errors"][0]["file"], "impl/src/accounts.rs");
    assert!(build(&dir).ok);
    assert!(commands::check(&dir, &locked).ok);
    assert!(std::fs::read_to_string(dir.join("impl/src/proved/accounts.rs")).unwrap().contains("pub struct Card"));
    let _ = std::fs::remove_dir_all(&dir);
}

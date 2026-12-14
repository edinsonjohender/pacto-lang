//! Quotas proved, capabilities enforced by the compiler, layers read from `pacto.toml`.

use pacto::commands::{self, Options};
use pacto::ir::Module;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto::{assemble, init};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const STORE: &str = "module store
extern op write(key: u32, amount: u64) -> (saved: bool)
  effects: storage
op save_pair(key: u32, amount: u64) -> (saved: bool)
  uses: write
  effects: storage
  quota: storage <= 2
op save_one(key: u32, amount: u64, urgent: bool) -> (saved: bool)
  uses: write
  effects: storage
  quota: storage <= 1
op unmetered(key: u32, amount: u64) -> (saved: bool)
  uses: write
  effects: storage
op save_many(key: u32, amount: u64) -> (saved: bool)
  uses: save_pair, unmetered, write
  effects: storage
  quota: storage <= 5
op fill(key: u32, times: u8) -> (saved: bool)
  uses: write
  effects: storage
  quota: storage <= 200
op always(key: u32, amount: u64, urgent: bool) -> (saved: bool)
  uses: write
  effects: storage
  quota: storage >= 1, storage <= 1
op relay(key: u32, amount: u64, urgent: bool) -> (saved: bool)
  uses: always, save_one
  effects: storage
  quota: storage >= 1
";

fn store() -> Module {
    pacto::compile(STORE).unwrap()
}

fn run(name: &str, body: &str) -> Report {
    let module = store();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    // These tests are about counting uses. Writing more than once is another rule, with its own tests.
    judge(op, body, &Solver::locate().unwrap(), &Limits { warn_non_atomic: true, ..Limits::default() })
}

fn quota(report: &Report) -> Vec<&str> {
    assert!(report.errors.iter().all(|e| e.code == "E0560"), "{:?}", report.errors);
    report.errors.iter().map(|e| e.detail.as_str()).collect()
}

#[test]
fn a_quota_counts_what_one_execution_does() {
    // Two branches, one write each: any single call writes once.
    let either = "if urgent {\n    write(host, key, amount)\n} else {\n    write(host, key + 0, amount)\n}";
    assert_eq!(run("save_one", either).errors, vec![]);
    let both = "let first: bool = write(host, key, amount);\nif urgent {\n    write(host, key, amount)\n} else {\n    first\n}";
    let report = run("save_one", both);
    assert_eq!(quota(&report), ["may use `storage` more than 1 time(s) in one call"]);
    // The counterexample is the input that takes the path with two writes.
    assert_eq!(report.errors[0].counterexample.as_ref().unwrap()["urgent"], "true");
}

#[test]
fn a_call_to_an_operation_with_a_quota_spends_all_of_it() {
    let within = "let first: bool = save_pair(host, key, amount);\nlet second: bool = save_pair(host, key, amount);\nlet third: bool = write(host, key, amount);\nfirst && second && third";
    assert_eq!(run("save_many", within).errors, vec![]);
    let over = within.replace("let third: bool = write(host, key, amount);", "let third: bool = save_pair(host, key, amount);");
    assert_eq!(quota(&run("save_many", &over)), ["may use `storage` more than 5 time(s) in one call"]);
}

#[test]
fn what_cannot_be_counted_is_not_within_a_quota() {
    let through = "unmetered(host, key, amount)";
    assert_eq!(quota(&run("save_many", through)), ["`store.unmetered` has effect `storage` and no quota for it"]);
    let looped = "let mut left: u8 = times;\nlet mut saved: bool = true;\n/// invariant: true\n/// decreases: left\nwhile left > 0 {\n    saved = write(host, key, 0);\n    left -= 1;\n}\nsaved";
    assert_eq!(quota(&run("fill", looped)), ["`store.write` is called inside a loop: its uses of `storage` are not bounded"]);
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const CONTRACTS: [(&str, &str); 3] = [
    ("contracts/store.pacto", "module store\n\nextern op read_balance(account: u32) -> (found: bool, balance: money.Amount)\n  effects: storage(read)\n\nextern op write_balance(account: u32, balance: money.Amount) -> (saved: bool)\n  effects: storage\n"),
    ("contracts/auth.pacto", "module auth\n\ncapability Session\n\nop login(pin: secret u32, stored: secret u32) -> (attempts_left: u8)\n  grants: Session\n  reveals: pin == stored\n  ensures: attempts_left == 3\n  error: WrongPin when pin != stored\n"),
    ("contracts/teller.pacto", "module teller\n\nop withdraw(account: u32, amount: money.Amount where value > 0) -> (done: bool, left: money.Amount)\n  uses: store.read_balance, store.write_balance\n  effects: storage\n  quota: storage <= 2\n  needs: auth.Session\n"),
];

const LAYERS: &str = "
[[layer]]
name = \"core\"
modules = [\"money\", \"auth\"]
effects = []

[[layer]]
name = \"ports\"
modules = [\"store\"]
uses = [\"core\"]

[[layer]]
name = \"services\"
modules = [\"teller\"]
uses = [\"core\", \"ports\"]
effects = [\"storage\"]
";

const WITHDRAW: &str = "let (found, balance) = store::read_balance(host, account);
if !found || balance < amount {
    return (false, 0);
}
let left: u64 = balance - amount;
let saved: bool = store::write_balance(host, account, left);
(saved, left)
";

const SHELL: &str = "use teller::secret::Secret;
use teller::{auth, store, teller as desk};

struct Vault(u64);

impl store::Host for Vault {
    fn read_balance(&mut self, _account: u32) -> (bool, u64) {
        (true, self.0)
    }

    fn write_balance(&mut self, _account: u32, balance: u64) -> bool {
        self.0 = balance;
        true
    }
}

fn main() {
    let mut vault = Vault(500);
    println!(\"{:?}\", auth::login(Secret::new(1), Secret::new(2)).map(|(left, _)| left));
    let (_, session) = auth::login(Secret::new(7), Secret::new(7)).expect(\"right pin\");
    println!(\"{:?}\", desk::withdraw(&mut vault, &session, 1, 200));
    println!(\"{:?}\", desk::withdraw(&mut vault, &session, 1, 400));
}
";

/// A project with three layers, a capability and a quota, built from recorded bodies.
fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pacto-architecture-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("teller")).ok);
    std::fs::remove_file(dir.join("contracts/payments.pacto")).unwrap();
    for (path, text) in CONTRACTS {
        std::fs::write(dir.join(path), text).unwrap();
    }
    std::fs::write(dir.join("contracts/errors/errors.pacto"), "module errors\n\nerror WrongPin\n").unwrap();
    let manifest = std::fs::read_to_string(dir.join("pacto.toml")).unwrap();
    std::fs::write(dir.join("pacto.toml"), format!("{manifest}{LAYERS}")).unwrap();
    let login = "if pin != stored {\n    return Err(LoginError::WrongPin);\n}\nOk(3)\n";
    for (op, body) in [("auth/login", login), ("teller/withdraw", WITHDRAW)] {
        std::fs::create_dir_all(dir.join(format!("fx/{op}"))).unwrap();
        std::fs::write(dir.join(format!("fx/{op}/1.rs")), body).unwrap();
    }
    std::fs::write(dir.join("shell/src/main.rs"), SHELL).unwrap();
    let built = assemble::build(&dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    dir
}

fn cargo(dir: &Path, command: &str) -> std::process::Output {
    std::process::Command::new("cargo").args([command, "-q", "-p", "teller-shell"]).current_dir(dir).output().unwrap()
}

#[test]
fn an_operation_that_needs_a_capability_is_out_of_reach_without_it() {
    let dir = project();
    let run = cargo(&dir, "run");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let printed = String::from_utf8_lossy(&run.stdout);
    assert_eq!(printed.lines().collect::<Vec<_>>(), ["Err(WrongPin)", "Ok((true, 300))", "Ok((false, 0))"]);
    // Without logging in there is no session to pass, and one cannot be made by hand.
    let main = dir.join("shell/src/main.rs");
    let forged = SHELL.replace(
        "let (_, session) = auth::login(Secret::new(7), Secret::new(7)).expect(\"right pin\");",
        "let session = auth::Session { _granted: () };",
    );
    std::fs::write(&main, forged).unwrap();
    let refused = cargo(&dir, "check");
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("private"), "{}", String::from_utf8_lossy(&refused.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_layers_of_pacto_toml_are_enforced_on_every_check() {
    let dir = project();
    assert!(commands::check(&dir, &Options { locked: true, ..Options::default() }).ok);
    assert!(pacto::project::map(&dir).text.contains("module teller (teller.pacto)  [layer services]"));
    // The core starts to read storage: two rules broken, each reported in the contract.
    let auth = dir.join("contracts/auth.pacto");
    let text = std::fs::read_to_string(&auth).unwrap();
    std::fs::write(
        &auth,
        format!("{text}\nop peek(account: u32) -> (found: bool, balance: money.Amount)\n  uses: store.read_balance\n  effects: storage\n"),
    )
    .unwrap();
    let checked = commands::check(&dir, &Options::default());
    let errors = checked.json["errors"].as_array().unwrap();
    let details: Vec<&str> = errors.iter().map(|error| error["detail"].as_str().unwrap()).collect();
    assert_eq!(
        details,
        ["`auth` is in layer `core`, which may not depend on layer `ports` (`store`)", "layer `core` may not have effect `storage`"]
    );
    assert!(errors.iter().all(|error| error["code"] == "E0440" && error["file"] == "contracts/auth.pacto"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_layer_table_with_an_unknown_key_is_rejected() {
    let dir = project();
    let manifest = std::fs::read_to_string(dir.join("pacto.toml")).unwrap();
    std::fs::write(dir.join("pacto.toml"), manifest.replace("uses = [\"core\"]\n", "depends = [\"core\"]\n")).unwrap();
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(checked.json["errors"][0]["code"], "E0003", "{}", checked.text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_quota_can_ask_that_an_effect_is_used() {
    let either = "if urgent {\n    write(host, key, amount)\n} else {\n    write(host, key, 0)\n}";
    assert_eq!(run("always", either).errors, vec![]);
    let sometimes = "if urgent {\n    write(host, key, amount)\n} else {\n    false\n}";
    let report = run("always", sometimes);
    assert_eq!(quota(&report), ["may end without using `storage` at least 1 time(s)"]);
    assert_eq!(report.errors[0].counterexample.as_ref().unwrap()["urgent"], "false");
    // What a callee promises counts: `always` uses it at least once, `save_one` promises nothing.
    assert_eq!(run("relay", "always(host, key, amount, urgent)").errors, vec![]);
    assert_eq!(quota(&run("relay", "save_one(host, key, amount, urgent)")), ["may end without using `storage` at least 1 time(s)"]);
    // Asking for more than is allowed is a mistake in the contract.
    let errors = pacto::compile("module m\nextern op write(key: u32) -> (saved: bool)\n  effects: storage\nop twice(key: u32) -> (saved: bool)\n  uses: write\n  effects: storage\n  quota: storage >= 2, storage <= 1\n").err().unwrap();
    assert_eq!(errors[0].detail, "`quota` asks for at least 2 and at most 1 uses of `storage`");
}

//! Effects and secrets, proved: what the host is asked, and what never depends on a secret.

use pacto::commands::Options;
use pacto::ir::Module;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto::{assemble, init};

const VAULT: &str = "module vault
extern op now() -> (seconds: u64 where value <= 4_000_000_000)
  effects: time
extern op audit(event: u32, at: u64) -> (done: bool)
  effects: log
op check_pin(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  reveals: pin == stored
  ensures: left == 2 - tries
  error: WrongPin when pin != stored
op silent_check(pin: secret u32, stored: secret u32) -> (same: bool)
  ensures: same == (pin == stored)
op strength(pin: secret u32) -> (digits: u8)
  ensures: digits == 3 || digits == 4
op mask(pin: secret u32) -> (masked: secret u32, digits: u8)
  ensures: masked == pin % 100 && digits == 4
op notify(pin: secret u32, at: u64) -> (sent: bool)
  uses: audit
  effects: log
op login(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  uses: check_pin, now, audit
  effects: time, log
  reveals: pin == stored
  ensures: left == 2 - tries
  error: WrongPin when pin != stored
op quiet_login(pin: secret u32, stored: secret u32) -> (ok: bool)
  uses: check_pin
op elapsed(since: u64) -> (zero: u64)
  uses: now
  effects: time
  ensures: zero == 0
op countdown(pin: secret u32, from: u8) -> (zero: u8)
  ensures: zero == 0
extern op read_pin() -> (pin: secret u32)
  effects: secrets
extern op is_weak(pin: secret u32) -> (weak: bool)
  effects: secrets
  reveals: pin < 1000
op record(event: u32) -> (done: bool)
  uses: audit
  effects: log
op relay(pin: secret u32) -> (ok: bool)
  uses: record
  effects: log
  ensures: ok
op show() -> (pin: u32)
  uses: read_pin
  effects: secrets
op hide() -> (pin: secret u32, ok: bool)
  uses: read_pin
  effects: secrets
op weak(pin: secret u32) -> (weak: bool)
  uses: is_weak
  effects: secrets
op weak_declared(pin: secret u32) -> (weak: bool)
  uses: is_weak
  effects: secrets
  reveals: pin < 1000
";

const LOGIN: &str = "let at = now(host);
match check_pin(pin, stored, tries) {
    Ok(left) => {
        let _done: bool = audit(host, 1, at);
        Ok(left)
    }
    Err(CheckPinError::WrongPin) => {
        let _done: bool = audit(host, 2, at);
        Err(LoginError::WrongPin)
    }
}";

fn vault() -> Module {
    pacto::compile(VAULT).unwrap()
}

fn run(name: &str, body: &str) -> Report {
    let module = vault();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn leaks(report: &Report) -> Vec<&str> {
    assert!(report.errors.iter().all(|e| e.code == "E0550"), "{:?}", report.errors);
    report.errors.iter().map(|e| e.detail.as_str()).collect()
}

const CHECK_PIN: &str = "if pin != stored {\n    return Err(CheckPinError::WrongPin);\n}\nOk(2 - tries)";

#[test]
fn what_the_contract_says_may_be_revealed_may_be_revealed() {
    assert_eq!(run("check_pin", CHECK_PIN).errors, vec![]);
    // The same comparison, with no `reveals` to allow it: the contract cannot be implemented.
    let report = run("silent_check", "pin == stored");
    assert_eq!(leaks(&report), ["`same` depends on a secret"]);
    let example = report.errors[0].counterexample.as_ref().unwrap();
    // Two runs that differ only in a secret.
    assert_ne!((&example["pin"], &example["stored"]), (&example["pin'"], &example["stored'"]), "{example:?}");
}

#[test]
fn a_public_output_cannot_depend_on_a_secret() {
    assert_eq!(leaks(&run("strength", "if pin >= 1000 { 4 } else { 3 }")), ["`digits` depends on a secret"]);
    // What matters is the value, not the shape of the code: both sides give the same answer.
    assert_eq!(run("strength", "let four: u8 = 4;\nif pin >= 1000 { four } else { four + 0 }").errors, vec![]);
    // A secret output may depend on it.
    assert_eq!(run("mask", "(pin % 100, 4)").errors, vec![]);
}

#[test]
fn a_secret_cannot_reach_the_host_or_decide_whether_it_is_called() {
    assert_eq!(run("login", LOGIN).errors, vec![]);
    let sent = LOGIN.replace("audit(host, 1, at)", "audit(host, pin, at)");
    assert_eq!(leaks(&run("login", &sent)), ["a secret may reach `vault.audit` through its argument `event`"]);
    let decided = "if pin == 0 {\n    audit(host, 7, at)\n} else {\n    true\n}";
    assert_eq!(leaks(&run("notify", decided)), ["`sent` depends on a secret", "whether `vault.audit` is called depends on a secret"]);
}

/// A caller is proved from what its callee may reveal, and has to be allowed to reveal it too.
#[test]
fn what_a_callee_reveals_its_caller_must_declare() {
    let body = "match check_pin(pin, stored, 0) {\n    Ok(_) => true,\n    Err(CheckPinError::WrongPin) => false,\n}";
    assert_eq!(leaks(&run("quiet_login", body)), ["`ok` depends on a secret"]);
}

#[test]
fn the_host_is_passed_along_and_promises_only_its_contract() {
    assert_eq!(run("elapsed", "now() - now()").errors[0].code, "E0802");
    // Two readings of the clock are two values.
    let codes: Vec<&str> = run("elapsed", "now(host) - now(host)").errors.iter().map(|e| e.code).collect();
    assert!(codes.contains(&"E0522") && codes.contains(&"E0520"), "{codes:?}");
    assert_eq!(run("elapsed", "let _once: u64 = now(host);\nsince - since").errors, vec![]);
}

#[test]
fn no_loops_where_secrets_are_handled() {
    let body = "let mut left: u8 = from;\n/// invariant: true\n/// decreases: left\nwhile left > 0 {\n    left -= 1;\n}\nif pin == pin { left } else { left }";
    let report = run("countdown", body);
    assert_eq!(report.errors[0].code, "E0802", "{:?}", report.errors);
}

/// The part of the vault a small project needs.
const SAFE: &str = "module vault

extern op now() -> (seconds: u64 where value <= 4_000_000_000)
  effects: time

extern op audit(event: u32, at: u64) -> (done: bool)
  effects: log

op check_pin(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  reveals: pin == stored
  ensures: left == 2 - tries
  error: WrongPin when pin != stored

op login(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  uses: check_pin, now, audit
  effects: time, log
  reveals: pin == stored
  ensures: left == 2 - tries
  error: WrongPin when pin != stored
";

const SHELL: &str = "use safe::secret::Secret;
use safe::vault::{self, Host};

struct World {
    clock: u64,
    events: Vec<(u32, u64)>,
}

impl Host for World {
    fn now(&mut self) -> u64 {
        self.clock
    }

    fn audit(&mut self, event: u32, at: u64) -> bool {
        self.events.push((event, at));
        true
    }
}

fn main() {
    let mut world = World { clock: 1_700_000_000, events: Vec::new() };
    let pin = Secret::new(1234);
    println!(\"{:?}\", vault::login(&mut world, pin, Secret::new(1234), 0));
    println!(\"{:?}\", vault::login(&mut world, pin, Secret::new(9999), 1));
    println!(\"{:?}\", vault::login(&mut world, pin, Secret::new(1234), 7));
    println!(\"{:?} {:?}\", pin, world.events);
    world.clock = 5_000_000_000;
    println!(\"{:?}\", vault::login(&mut world, pin, Secret::new(1234), 0));
}
";

/// The whole way: contracts with effects and secrets, a generated crate, and a shell that is the host.
#[test]
fn a_shell_provides_the_host_and_is_held_to_its_contract() {
    let dir = std::env::temp_dir().join(format!("pacto-effects-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("safe")).ok);
    std::fs::write(dir.join("contracts/vault.pacto"), SAFE).unwrap();
    std::fs::write(dir.join("contracts/errors/errors.pacto"), "module errors\n\nerror InsufficientBalance\nerror WrongPin\n").unwrap();
    for (op, body) in [("check_pin", CHECK_PIN), ("login", LOGIN)] {
        std::fs::create_dir_all(dir.join(format!("fx/vault/{op}"))).unwrap();
        std::fs::write(dir.join(format!("fx/vault/{op}/1.rs")), body).unwrap();
    }
    std::fs::write(dir.join("shell/src/main.rs"), SHELL).unwrap();
    let built = assemble::build(&dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    let run = std::process::Command::new("cargo").args(["run", "-q", "-p", "safe-shell"]).current_dir(&dir).output().unwrap();
    let printed = String::from_utf8_lossy(&run.stdout);
    // A right pin, a wrong one, a call outside the contract; the secret never printed, the log without it.
    let expected = ["Ok(2)", "Err(WrongPin)", "Err(Rejected)", "[secret] [(1, 1700000000), (2, 1700000000)]"];
    assert_eq!(printed.lines().collect::<Vec<_>>(), expected, "{}", String::from_utf8_lossy(&run.stderr));
    // Then the clock answers outside its contract: proved code stops instead of running on it.
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("the host broke the contract of `vault.now`"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_secret_cannot_reach_the_host_through_another_operation() {
    // `record` hands its argument to the log. It has no secret of its own, so only its caller can be held to it.
    let handed = run("relay", "let _done: bool = record(host, pin);\ntrue");
    assert_eq!(leaks(&handed), ["a secret may reach `vault.record` through its argument `event`"]);
    let decided = run("relay", "if pin == 7 {\n    let _done: bool = record(host, 1);\n}\ntrue");
    assert_eq!(leaks(&decided), ["whether `vault.record` is called depends on a secret"]);
    assert_eq!(run("relay", "record(host, 1)").errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0520"]);
    assert_eq!(run("relay", "let _kept = pin;\nlet _done: bool = record(host, 1);\ntrue").errors, vec![]);
}

#[test]
fn a_secret_that_a_call_hands_back_is_still_a_secret() {
    // No secret input: the secret arrives as the result of a call.
    assert_eq!(leaks(&run("show", "read_pin(host)")), ["`pin` depends on a secret"]);
    assert_eq!(run("hide", "let pin = read_pin(host);\n(pin, true)").errors, vec![]);
    assert_eq!(leaks(&run("hide", "let pin = read_pin(host);\n(pin, pin > 5)")), ["`ok` depends on a secret"]);
}

#[test]
fn what_a_host_reveals_its_caller_must_declare() {
    assert_eq!(leaks(&run("weak", "is_weak(host, pin)")), ["`weak` depends on a secret"]);
    assert_eq!(run("weak_declared", "is_weak(host, pin)").errors, vec![]);
}

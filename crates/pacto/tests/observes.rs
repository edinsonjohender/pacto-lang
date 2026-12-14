//! `observes`: a contract that speaks of what the outside answered, proved against the body.

use pacto::ir::Module;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;

const CLOCK: &str = "module clock
extern op now() -> (seconds: u64 where value <= 4_000_000_000)
  effects: time
extern op read(key: u32) -> (found: bool, amount: u64 where value <= 1000)
  effects: storage(read)
extern op write(key: u32, amount: u64) -> (saved: bool)
  effects: storage(write)
op is_expired(issued: u64 where value <= 4_000_000_000, ttl: u64 where value <= 86_400) -> (expired: bool)
  uses: now
  effects: time
  observes: at = now()
  ensures: expired == (at - issued > ttl)
op check(issued: u64 where value <= 4_000_000_000, ttl: u64 where value <= 86_400) -> (ok: bool)
  uses: now
  effects: time
  observes: at = now()
  error: Expired when at - issued > ttl
op guarded(issued: u64 where value <= 4_000_000_000) -> (fresh: bool)
  uses: is_expired
  effects: time
  ensures: issued == 4_000_000_000 ==> fresh
op bump(key: u32) -> (done: bool)
  uses: read, write
  effects: storage
  observes: found, amount = read(key)
  observes: saved = write(key, amount + 1)
  ensures: done == (found && saved)
";

fn module() -> Module {
    pacto::compile(CLOCK).unwrap()
}

fn run(name: &str, body: &str) -> Report {
    let module = module();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn found(report: &Report) -> Vec<(&str, &str)> {
    report.errors.iter().map(|e| (e.code, e.detail.as_str())).collect()
}

#[test]
fn a_guarantee_can_speak_of_what_the_clock_answered() {
    assert_eq!(run("is_expired", "let seconds = now(host);\nseconds > issued && seconds - issued > ttl").errors, vec![]);
    // Off by one: before `observes` no contract could tell these two bodies apart.
    let wrong = run("is_expired", "let seconds = now(host);\nseconds > issued && seconds - issued >= ttl");
    assert_eq!(found(&wrong), [("E0520", "`expired == (at - issued > ttl)` does not hold")]);
    // A body that never asks: `at` stands for anything, so nothing about it can be proved.
    assert_eq!(found(&run("is_expired", "issued > ttl")), [("E0520", "`expired == (at - issued > ttl)` does not hold")]);
}

#[test]
fn the_name_is_one_answer_not_two() {
    let twice = "let first = now(host);\nlet second = now(host);\nfirst > issued && second > issued && second - issued > ttl";
    let report = run("is_expired", twice);
    assert!(found(&report).contains(&("E0580", "may call `clock.now` more than once: the contract observes one call")), "{report:?}");
    // One call in each branch is one call.
    let either = "if ttl > 10 {\n    let a = now(host);\n    a > issued && a - issued > ttl\n} else {\n    let b = now(host);\n    b > issued && b - issued > ttl\n}";
    assert_eq!(run("is_expired", either).errors, vec![]);
}

#[test]
fn an_error_can_depend_on_what_was_observed() {
    let body =
        "let seconds = now(host);\nif seconds > issued && seconds - issued > ttl {\n    return Err(CheckError::Expired);\n}\nOk(true)";
    assert_eq!(run("check", body).errors, vec![]);
    let never = run("check", "let _seconds = now(host);\nOk(true)");
    assert_eq!(never.errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0523"]);
}

#[test]
fn a_caller_knows_of_an_observation_only_what_the_host_promises() {
    // The clock never answers more than 4_000_000_000, so a token issued then cannot have expired.
    assert_eq!(run("guarded", "!is_expired(host, issued, 60)").errors, vec![]);
    // Nothing says what the clock answers otherwise: the same body cannot promise more.
    let module = pacto::compile(&CLOCK.replace("issued == 4_000_000_000 ==> fresh", "issued >= 3_999_999_000 ==> fresh")).unwrap();
    let op = module.ops.iter().find(|op| op.name == "guarded").unwrap();
    let report = judge(op, "!is_expired(host, issued, 60)", &Solver::locate().unwrap(), &Limits::default());
    assert_eq!(report.errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0520"]);
}

#[test]
fn an_argument_can_be_what_an_earlier_call_answered() {
    let good = "let (found, amount) = read(host, key);\nif !found {\n    return false;\n}\nwrite(host, key, amount + 1)";
    assert_eq!(run("bump", good).errors, vec![]);
    // Writes something else than the contract says is written.
    let other = "let (found, amount) = read(host, key);\nif !found {\n    return false;\n}\nwrite(host, key, amount)";
    assert_eq!(found(&run("bump", other)), [("E0580", "calls `clock.write` with other arguments than the contract observes")]);
    // Listens to the write and says the opposite: `E0574` let this through, the guarantee does not.
    let deaf = "let (found, amount) = read(host, key);\nif !found {\n    return false;\n}\n!write(host, key, amount + 1)";
    assert_eq!(run("bump", deaf).errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0520"]);
}

#[test]
fn the_prompt_and_the_contract_show_what_is_observed() {
    let module = module();
    let op = module.ops.iter().find(|op| op.name == "bump").unwrap();
    let contract = pacto_core::rustgen::contract(op);
    assert!(contract.contains(&"observes: found, amount = clock.read(key)".to_string()), "{contract:?}");
    assert!(contract.contains(&"observes: saved = clock.write(key, amount + 1)".to_string()));
    let prompt = pacto_core::prompt::prompt(&pacto_core::prompt::Request { op, attempt: 1, feedback: &[], limits: &Limits::default() });
    assert!(prompt.contains("Call `clock.write` at most once on any path, with exactly these arguments: (key, amount + 1)."), "{prompt}");
}

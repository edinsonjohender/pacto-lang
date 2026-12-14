//! Writes that can stop halfway, found by the proof: more than one in a call, or one before an error.

use pacto::commands::{self, Options};
use pacto::ir::Module;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto::{assemble, init};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ledger() -> Module {
    pacto::compile(&std::fs::read_to_string(root().join("specs/valid/45_ledger.pacto")).unwrap()).unwrap()
}

fn run_with(name: &str, body: &str, limits: &Limits) -> Report {
    let module = ledger();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), limits)
}

fn run(name: &str, body: &str) -> Report {
    run_with(name, body, &Limits::default())
}

/// What `settle` says about the answers of its two writes. Some tests are about writing once, which that forbids.
const SETTLE_SAYS: &str =
    "  observes: entry = write_entry(id, amount)\n  observes: audited = write_audit(id)\n  ensures: saved == (entry && audited)\n";

/// The ledger with a `settle` that promises nothing about what it returns.
fn silent_ledger() -> String {
    let text = std::fs::read_to_string(root().join("specs/valid/45_ledger.pacto")).unwrap();
    assert!(text.contains(SETTLE_SAYS));
    text.replace(SETTLE_SAYS, "")
}

fn found(report: &Report) -> Vec<(&str, &str)> {
    report.errors.iter().map(|e| (e.code, e.detail.as_str())).collect()
}

const CHECK: &str = "if amount > 500_000 {\n    return Err(PostError::TooLarge);\n}\n";
const WRITE: &str = "let (_found, before) = read_entry(host, id);\nlet saved: bool = write_entry(host, id, amount);\n";

#[test]
fn nothing_is_written_on_a_path_that_ends_in_an_error() {
    let late = run("post", &format!("{WRITE}{CHECK}Ok(saved && before <= amount)"));
    assert_eq!(found(&late), [("E0571", "may write to storage and then return an error")]);
    // The input that writes and then fails.
    assert_eq!(late.errors[0].counterexample.as_ref().unwrap()["amount"], "500001");
    assert_eq!(run("post", &format!("{CHECK}{WRITE}Ok(saved && before <= amount)")).errors, vec![]);
}

#[test]
fn one_call_writes_at_most_once_on_any_path() {
    let twice = "let one: bool = write_entry(host, first, amount);\nif !both {\n    return one;\n}\nlet two: bool = write_entry(host, second, amount);\none && two";
    let report = run("post_all", twice);
    assert_eq!(report.errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0570"]);
    assert_eq!(report.errors[0].counterexample.as_ref().unwrap()["both"], "true");
    // A write in each branch is one write.
    let either = "if both {\n    write_entry(host, second, amount)\n} else {\n    write_entry(host, first, amount)\n}";
    assert_eq!(run("post_all", either).errors, vec![]);
    // Reads are not counted.
    assert_eq!(run("lookup", "let (found, amount) = read_entry(host, id);\n(found, amount)").errors, vec![]);
}

#[test]
fn what_cannot_be_counted_as_one_write_is_a_risk() {
    let looped = "let mut left: u8 = 3;\nlet mut saved: bool = true;\n/// invariant: true\n/// decreases: left\nwhile left > 0 {\n    saved = write_entry(host, first, amount);\n    left -= 1;\n}\nsaved && both";
    assert_eq!(
        found(&run("post_all", looped)),
        [("E0570", "`ledger.write_entry` writes to storage inside a loop: how many times is not known")]
    );
    // `settle` may write twice, so one call to it is not one write. `close` says so; `post_all` does not.
    let module = pacto::compile(
        &std::fs::read_to_string(root().join("specs/valid/45_ledger.pacto"))
            .unwrap()
            .replace("\n  non_atomic: several_writes \"inherits the risk of settle\"", ""),
    )
    .unwrap();
    let close = module.ops.iter().find(|op| op.name == "close").unwrap();
    let report = judge(close, "settle(host, id, 0)", &Solver::locate().unwrap(), &Limits::default());
    assert_eq!(found(&report), [("E0570", "`ledger.settle` is `non_atomic`: one call to it may write more than once")]);
    assert_eq!(run("close", "settle(host, id, 0)").errors, vec![]);
}

#[test]
fn a_contract_can_take_the_risk_and_is_told_when_it_did_not_need_to() {
    let both = "let entry: bool = write_entry(host, id, amount);\nlet audit: bool = write_audit(host, id);\nentry && audit";
    let taken = run("settle", both);
    assert!(taken.accepted() && taken.notes.is_empty(), "{taken:?}");
    let module = pacto::compile(&silent_ledger()).unwrap();
    let settle = module.ops.iter().find(|op| op.name == "settle").unwrap();
    let once = judge(settle, "write_entry(host, id, amount)", &Solver::locate().unwrap(), &Limits::default());
    assert!(once.accepted(), "{once:?}");
    assert_eq!(once.notes.iter().map(|note| note.code).collect::<Vec<_>>(), ["W0572"]);
}

#[test]
fn a_project_that_only_warns_accepts_the_body_and_keeps_the_finding() {
    let twice = "let one: bool = write_entry(host, first, amount);\nlet two: bool = write_entry(host, second, amount);\none && two && both";
    let warned = run_with("post_all", twice, &Limits { warn_non_atomic: true, ..Limits::default() });
    assert!(warned.accepted());
    assert_eq!(warned.notes.iter().map(|note| note.code).collect::<Vec<_>>(), ["E0570"]);
    assert!(!run("post_all", twice).accepted());
}

/// A project built from the ledger contracts: `check` is where the exceptions are read.
fn project(manifest_extra: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pacto-atomic-{}-{}", std::process::id(), manifest_extra.len()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("books")).ok);
    std::fs::remove_file(dir.join("contracts/payments.pacto")).unwrap();
    std::fs::write(dir.join("contracts/ledger.pacto"), std::fs::read_to_string(root().join("specs/valid/45_ledger.pacto")).unwrap())
        .unwrap();
    std::fs::write(dir.join("contracts/errors/errors.pacto"), "module errors\n\nerror TooLarge\n").unwrap();
    let manifest = std::fs::read_to_string(dir.join("pacto.toml")).unwrap();
    std::fs::write(dir.join("pacto.toml"), format!("{manifest}{manifest_extra}")).unwrap();
    dir
}

#[test]
fn check_lists_every_exception_with_its_reason() {
    let dir = project("");
    let checked = commands::check(&dir, &Options::default());
    assert!(checked.ok, "{}", checked.text);
    assert!(checked
        .text
        .contains("non_atomic: ledger.settle: several_writes: \"the audit record is advisory; an entry without one is repaired by the nightly job\"\n"));
    assert!(checked.text.contains("non_atomic: ledger.close: several_writes: \"inherits the risk of settle\"\n"));
    assert_eq!(checked.json["exceptions"].as_array().unwrap().len(), 2);
    // Built with a body for `settle` that writes once: the locked check says the exception is not needed.
    let fixtures = dir.join("fx");
    for entry in std::fs::read_dir(root().join("fixtures/45_ledger")).unwrap() {
        let name = entry.unwrap().file_name();
        let last = (1..)
            .map_while(|n| std::fs::read_to_string(root().join("fixtures/45_ledger").join(&name).join(format!("{n}.rs"))).ok())
            .last()
            .unwrap();
        std::fs::create_dir_all(fixtures.join("ledger").join(&name)).unwrap();
        std::fs::write(fixtures.join("ledger").join(&name).join("1.rs"), last).unwrap();
    }
    std::fs::write(fixtures.join("ledger/settle/1.rs"), "write_entry(host, id, amount)\n").unwrap();
    std::fs::write(dir.join("contracts/ledger.pacto"), silent_ledger()).unwrap();
    let built = assemble::build(&dir, &Options { fixtures: Some(fixtures), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    let locked = commands::check(&dir, &Options { locked: true, ..Options::default() });
    assert!(locked.ok, "{}", locked.text);
    assert!(locked.text.contains("note[W0572]: ledger.settle: "), "{}", locked.text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_level_is_read_from_pacto_toml() {
    let dir = project("\n[atomicity]\nlevel = \"warn\"\n");
    let twice =
        "let one: bool = write_entry(host, first, amount);\nlet two: bool = write_entry(host, second, amount);\none && two && both\n";
    let verified = pacto::project::verify_body(&dir, "ledger.post_all", twice);
    assert!(verified.ok, "{}", verified.text);
    assert!(verified.text.contains("note[E0570]: "), "{}", verified.text);
    std::fs::write(dir.join("pacto.toml"), std::fs::read_to_string(dir.join("pacto.toml")).unwrap().replace("\"warn\"", "\"sometimes\""))
        .unwrap();
    assert_eq!(commands::check(&dir, &Options::default()).json["errors"][0]["code"], "E0003");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_rule_has_its_own_exception() {
    // A `settle` that can also fail, written after both writes.
    let text = silent_ledger();
    let line = "  non_atomic: several_writes \"the audit record is advisory; an entry without one is repaired by the nightly job\"\n";
    assert!(text.contains(line));
    let late = "let entry: bool = write_entry(host, id, amount);\nlet audit: bool = write_audit(host, id);\nif amount > 500_000 {\n    return Err(SettleError::TooLarge);\n}\nOk(entry && audit)";
    let judged = |aside: &str| {
        let module = pacto::compile(&text.replace(line, &format!("{aside}  error: TooLarge when amount > 500_000\n"))).unwrap();
        let op = module.ops.iter().find(|op| op.name == "settle").unwrap();
        let report = judge(op, late, &Solver::locate().unwrap(), &Limits::default());
        report.errors.iter().map(|error| error.code).collect::<Vec<_>>()
    };
    // Each exception leaves aside its own rule and no other.
    assert_eq!(judged(""), ["E0570", "E0571"]);
    assert_eq!(judged("  non_atomic: several_writes \"the audit is advisory\"\n"), ["E0571"]);
    assert_eq!(judged("  non_atomic: write_before_error \"the entry is kept and reported\"\n"), ["E0570"]);
    assert_eq!(
        judged("  non_atomic: several_writes \"the audit is advisory\", write_before_error \"the entry is kept\"\n"),
        Vec::<&str>::new()
    );
}

#[test]
fn what_a_write_answered_changes_something() {
    let ignored =
        ("E0574", "nothing this operation returns or does depends on the result of `write_audit`: it says whether the write happened");
    // Named so that the compiler does not complain, and never read.
    let named = "let entry: bool = write_entry(host, id, amount);\nlet _audit: bool = write_audit(host, id);\nentry";
    assert!(found(&run("settle", named)).contains(&ignored));
    // Read, in a way that changes nothing: what a model wrote when told only to use the result.
    let evaded = "if !write_entry(host, id, amount) {\n    return false;\n}\nlet audited = write_audit(host, id);\naudited || true";
    assert!(found(&run("settle", evaded)).contains(&ignored));
    // Listened to in what is returned, or in whether the next write is made.
    assert_eq!(
        run("settle", "let entry: bool = write_entry(host, id, amount);\nlet audit: bool = write_audit(host, id);\nentry && audit").errors,
        vec![]
    );
    assert_eq!(run("settle", "if !write_entry(host, id, amount) {\n    return false;\n}\nwrite_audit(host, id)").errors, vec![]);
    // A read may be ignored: nothing happened that the caller has to know about.
    assert_eq!(run("post", &format!("{CHECK}{WRITE}Ok(saved && before <= amount)")).errors, vec![]);
}

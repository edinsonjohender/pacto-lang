//! A project on disk, end to end: init, check, build, the lock, edits by hand, secrets and the MCP flow.

use pacto::commands::{self, Options, Outcome};
use pacto::{init, project};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A fresh project created by `pacto init`, in its own directory.
fn shop() -> PathBuf {
    let unique = format!("pacto-project-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed));
    let dir = std::env::temp_dir().join(unique);
    let _ = std::fs::remove_dir_all(&dir);
    let created = init::init(&dir, Some("shop"));
    assert!(created.ok, "{}", created.text);
    dir
}

fn codes(outcome: &Outcome) -> Vec<String> {
    let errors = outcome.json["errors"].as_array().cloned().unwrap_or_default();
    errors.iter().map(|error| error["code"].as_str().unwrap_or_default().to_string()).collect()
}

fn locked() -> Options {
    Options { locked: true, ..Options::default() }
}

fn edit(file: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains(from), "{from} not in {}", file.display());
    std::fs::write(file, text.replace(from, to)).unwrap();
}

fn status(dir: &Path) -> Value {
    commands::check(dir, &Options::default()).json["operations"].clone()
}

#[test]
fn a_new_project_is_checked_built_and_runs() {
    let dir = shop();
    let checked = commands::check(&dir, &locked());
    assert!(checked.ok, "{}", checked.text);
    assert_eq!(checked.text, "ok: shop: 3 modules, 2 operations (2 implemented)\n");
    // The shell is ordinary Rust that calls the generated crate.
    let run = |args: &[&str]| {
        std::process::Command::new("cargo").args(["run", "-q", "-p", "shop-shell", "--"]).args(args).current_dir(&dir).output().unwrap()
    };
    let paid = run(&["1000", "300", "250"]);
    assert!(paid.status.success(), "{}", String::from_utf8_lossy(&paid.stderr));
    assert_eq!(String::from_utf8_lossy(&paid.stdout).trim(), "693");
    let refused = run(&["100", "300", "250"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("error code=InsufficientBalance"));
    // An amount of zero is outside the contract. The shell checks nothing: the generated crate refuses the call.
    let outside = run(&["100", "0", "250"]);
    assert!(!outside.status.success());
    assert!(String::from_utf8_lossy(&outside.stderr).contains("error code=Rejected"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn init_never_overwrites() {
    let dir = shop();
    let again = init::init(&dir, Some("shop"));
    assert_eq!(codes(&again), ["E0003"]);
    assert!(again.text.contains("already exists"), "{}", again.text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_by_hand_is_detected_and_a_build_discards_it() {
    let dir = shop();
    let file = dir.join("impl/src/proved/money.rs");
    let original = std::fs::read_to_string(&file).unwrap();
    edit(&file, "amount * rate / 10_000", "amount * rate / 10_000 + 1");
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(codes(&checked), ["E0731"]);
    assert_eq!(checked.json["errors"][0]["file"], "impl/src/proved/money.rs");
    // The build puts the proved body back from the recorded attempt.
    let rebuilt = commands::build(&dir, &Options::default());
    assert!(rebuilt.ok, "{}", rebuilt.text);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    // Without that record the edited body is still not adopted: the build stops instead.
    edit(&file, "amount * rate / 10_000", "amount * rate / 10_000 + 0");
    std::fs::remove_dir_all(dir.join(".pacto")).unwrap();
    assert_eq!(codes(&commands::build(&dir, &Options::default())), ["E0730"]);
    std::fs::write(&file, &original).unwrap();
    assert!(commands::check(&dir, &locked()).ok);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whoever edits the code can edit the lock too. `--locked` does not take the lock's word: it proves again.
#[test]
fn editing_the_lock_together_with_the_code_does_not_pass_a_locked_check() {
    let dir = shop();
    let file = dir.join("impl/src/proved/money.rs");
    edit(&file, "amount * rate / 10_000", "amount * rate / 10_000 + 1");
    let hash = |text: &str| pacto::lock::hash(text);
    let mut lock = pacto::lock::Lock::read(&dir);
    lock.files.insert("impl/src/proved/money.rs".to_string(), hash(&std::fs::read_to_string(&file).unwrap()));
    lock.write(&dir).unwrap();
    // The file hash now matches, so the plain check sees nothing.
    assert!(commands::check(&dir, &Options::default()).ok);
    let checked = commands::check(&dir, &locked());
    assert_eq!(codes(&checked), ["E0731"]);
    assert!(checked.text.contains("the body of `money.fee` is not the one recorded"), "{}", checked.text);
    // With the body hash forged as well, what is left is the proof, and the proof fails.
    lock.operations.get_mut("money.fee").unwrap().body = hash("amount * rate / 10_000 + 1");
    lock.write(&dir).unwrap();
    let checked = commands::check(&dir, &locked());
    assert_eq!(codes(&checked), ["E0520"]);
    assert_eq!(checked.json["errors"][0]["node"], "money.fee.ensures.0");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_pacto_did_not_generate_is_not_welcome_in_impl() {
    let dir = shop();
    std::fs::write(dir.join("impl/src/helpers.rs"), "pub fn helper() {}\n").unwrap();
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(codes(&checked), ["E0731"]);
    assert_eq!(checked.json["errors"][0]["file"], "impl/src/helpers.rs");
    // Next to the proved code as well.
    std::fs::remove_file(dir.join("impl/src/helpers.rs")).unwrap();
    std::fs::write(dir.join("impl/src/proved/helpers.rs"), "pub fn helper() {}\n").unwrap();
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(checked.json["errors"][0]["file"], "impl/src/proved/helpers.rs");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changing_a_shared_contract_makes_its_dependents_stale() {
    let dir = shop();
    edit(&dir.join("contracts/shared/money.pacto"), "type Rate = u64 where value <= 10_000", "type Rate = u64 where value <= 5_000");
    assert_eq!(status(&dir), json!({ "money.fee": "stale", "payments.debit": "stale" }));
    let checked = commands::check(&dir, &locked());
    assert_eq!(codes(&checked), ["E0732", "E0732"]);
    // A change that only one module sees leaves the other alone.
    let dir2 = shop();
    edit(&dir2.join("contracts/payments.pacto"), "amount: money.Amount where value > 0", "amount: money.Amount where value > 1");
    assert_eq!(status(&dir2), json!({ "money.fee": "implemented", "payments.debit": "stale" }));
    for dir in [dir, dir2] {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_build_regenerates_only_what_is_stale() {
    let dir = shop();
    edit(&dir.join("contracts/payments.pacto"), "amount: money.Amount where value > 0", "amount: money.Amount where value > 1");
    let fixtures = dir.join("fixtures");
    std::fs::create_dir_all(fixtures.join("payments/debit")).unwrap();
    let body = "let charged = money::fee(amount, rate);\nif balance < amount + charged {\n    return Err(DebitError::InsufficientBalance);\n}\nOk(balance - amount - charged)\n";
    std::fs::write(fixtures.join("payments/debit/1.rs"), body).unwrap();
    // No fixture exists for `money.fee`: the build succeeds only because it keeps the body in place.
    let built = commands::build(&dir, &Options { fixtures: Some(fixtures), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    let lock: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("pacto.lock")).unwrap()).unwrap();
    assert_eq!(lock["operations"]["money.fee"]["generator"], "template");
    assert_eq!(lock["operations"]["payments.debit"]["generator"], "fixtures");
    assert!(commands::check(&dir, &locked()).ok);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_credential_in_the_project_fails_the_check_without_being_printed() {
    let dir = shop();
    // Assembled here so that this file holds nothing that looks like a credential.
    let key = format!("sk-ant-{}", "a1B2".repeat(12));
    std::fs::write(dir.join("shell/src/config.rs"), format!("const KEY: &str = \"{key}\";\n")).unwrap();
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(codes(&checked), ["E0810"]);
    assert_eq!(checked.json["errors"][0]["file"], "shell/src/config.rs");
    assert_eq!(checked.json["errors"][0]["span"], json!({ "line": 1, "col": 20 }));
    assert!(!checked.text.contains(&key) && !checked.json.to_string().contains(&key));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn secrets_files_must_be_set_up_safely() {
    let dir = shop();
    edit(&dir.join(".env.example"), "EXAMPLE_API_KEY=", "EXAMPLE_API_KEY=hunter2");
    assert_eq!(codes(&commands::check(&dir, &Options::default())), ["E0811"]);
    edit(&dir.join(".env.example"), "EXAMPLE_API_KEY=hunter2", "EXAMPLE_API_KEY=");
    // A real `.env` is fine as long as git ignores it, and its contents are not scanned.
    std::fs::write(dir.join(".env"), format!("EXAMPLE_API_KEY=ghp_{}\n", "x".repeat(36))).unwrap();
    assert!(commands::check(&dir, &Options::default()).ok);
    edit(&dir.join(".gitignore"), "\n.env\n", "\n");
    assert_eq!(codes(&commands::check(&dir, &Options::default())), ["E0811"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_contract_error_names_its_file_from_the_project_root() {
    let dir = shop();
    edit(&dir.join("contracts/payments.pacto"), "InsufficientBalance when", "OutOfMoney when");
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(codes(&checked), ["E0209"]);
    assert!(checked.text.contains("at contracts/payments.pacto:7:10"), "{}", checked.text);
    // Contradictory contracts are found by the solver and still point at a file.
    let dir2 = shop();
    edit(&dir2.join("contracts/payments.pacto"), "where value > 0", "where value > 2_000_000_000");
    let checked = commands::check(&dir2, &Options::default());
    assert_eq!(codes(&checked), ["E0501"]);
    for dir in [dir, dir2] {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn limits_come_from_the_manifest() {
    let dir = shop();
    edit(&dir.join("pacto.toml"), "contract_lines = 200", "contract_lines = 5");
    let checked = commands::check(&dir, &Options::default());
    assert!(codes(&checked).iter().all(|code| code == "E0611") && !codes(&checked).is_empty(), "{}", checked.text);
    edit(&dir.join("pacto.toml"), "contract_lines = 5", "contract_linez = 5");
    let checked = commands::check(&dir, &Options::default());
    assert_eq!(codes(&checked), ["E0003"]);
    assert!(checked.text.contains("contract_linez"), "{}", checked.text);
    let _ = std::fs::remove_dir_all(&dir);
}

fn call(id: u32, tool: &str, arguments: Value) -> Value {
    let message = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
    let answer = pacto::mcp::handle(&message).unwrap();
    serde_json::from_str(answer["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

/// An agent adds an operation to a project using nothing but the MCP tools.
#[test]
fn an_agent_extends_a_project_over_mcp() {
    let dir = shop();
    let spec = dir.to_string_lossy().to_string();
    let contract = "\nop refund(balance: money.Amount, amount: money.Amount) -> (updated: u64)\n  ensures: updated == balance + amount\n";
    let file = dir.join("contracts/payments.pacto");
    std::fs::write(&file, format!("{}{contract}", std::fs::read_to_string(&file).unwrap())).unwrap();
    let map = call(1, "map", json!({ "spec": spec }));
    let refund = &map["modules"][1]["operations"][1];
    assert_eq!((refund["id"].as_str(), refund["status"].as_str()), (Some("payments.refund"), Some("missing")));
    assert!(!map.to_string().contains("charged = money::fee"), "the map shows an implementation");
    let prompt = call(2, "prompt", json!({ "spec": spec, "operation": "payments.refund" }));
    assert!(prompt["prompt"].as_str().unwrap().contains("ensures: updated == balance + amount"));
    let accepted = call(3, "submit", json!({ "spec": spec, "operation": "payments.refund", "body": "balance + amount" }));
    assert_eq!(accepted["ok"], true, "{accepted}");
    let built = call(4, "build", json!({ "spec": spec }));
    assert_eq!(built["ok"], true, "{built}");
    assert!(project::map(&dir).text.contains("pub fn refund(balance: u64, amount: u64) -> u64   [implemented]"));
    assert!(commands::check(&dir, &locked()).ok);
    let _ = std::fs::remove_dir_all(&dir);
}

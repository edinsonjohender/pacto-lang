//! Steps 6 to 10: generator, cycle, CLI commands, MCP server and metrics.

use pacto::commands::{self, Options};
use pacto::diag::Diagnostic;
use pacto::generate::{self, Generator, Proposal, Request};
use pacto::ir::Operation;
use pacto::metrics;
use pacto::session::{self, Config, Record};
use pacto::z3::Solver;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

const GOOD: &str = "if balance < amount {\n    return Err(DebitError::InsufficientBalance);\n}\nOk(balance - amount)";
const BAD: &str = "Ok(balance - amount)";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A private copy of a spec in an empty directory, so recorded state never leaks between tests.
fn sandbox(spec: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("pacto-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join(spec);
    std::fs::copy(root().join("specs/valid").join(spec), &copy).unwrap();
    copy
}

fn debit() -> Operation {
    let text = std::fs::read_to_string(root().join("specs/valid/05_debit.pacto")).unwrap();
    pacto::compile(&text).unwrap().ops.remove(0)
}

/// Answers with canned bodies and remembers what it was asked.
struct Scripted {
    bodies: Vec<String>,
    feedback_seen: Vec<Vec<Diagnostic>>,
}

impl Scripted {
    fn new(bodies: &[&str]) -> Scripted {
        Scripted { bodies: bodies.iter().map(|b| b.to_string()).collect(), feedback_seen: Vec::new() }
    }
}

impl Generator for Scripted {
    fn name(&self) -> String {
        "scripted".to_string()
    }

    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic> {
        self.feedback_seen.push(request.feedback.to_vec());
        let index = (request.attempt as usize - 1).min(self.bodies.len() - 1);
        Ok(Proposal { body: self.bodies[index].clone(), spec_change: None })
    }
}

fn cycle(bodies: &[&str]) -> (Record, Scripted) {
    let op = debit();
    let mut record = Record::new(&op);
    let mut generator = Scripted::new(bodies);
    session::run(&op, &mut record, &mut generator, &Solver::locate().unwrap(), &Config::default());
    (record, generator)
}

#[test]
fn generator_corrects_itself_from_the_structured_error() {
    let (record, generator) = cycle(&[BAD, GOOD]);
    assert_eq!(record.attempts.len(), 2);
    assert_eq!(record.accepted.as_deref(), Some(GOOD));
    assert!(generator.feedback_seen[0].is_empty());
    let feedback = &generator.feedback_seen[1];
    assert!(feedback.iter().any(|error| error.code == "E0523" && error.counterexample.is_some()));
}

#[test]
fn exhausted_attempts_escalate_with_evidence() {
    let (record, generator) = cycle(&[BAD]);
    assert_eq!(generator.feedback_seen.len(), 5);
    assert!(record.accepted.is_none());
    let escalation = record.escalation(&debit()).unwrap();
    assert_eq!(escalation.code, "E0720");
    assert!(escalation.detail.contains("E0522"), "{}", escalation.detail);
}

#[test]
fn a_fix_that_grows_too_much_is_blocked_as_a_patch() {
    let padding: String = (0..16).map(|i| format!("let _p{i}: u64 = {i};\n")).collect();
    let patched = format!("{padding}{GOOD}");
    let (record, _) = cycle(&[BAD, &patched, GOOD]);
    let codes: Vec<Vec<&str>> = record.attempts.iter().map(|a| a.report.errors.iter().map(|e| e.code).collect()).collect();
    assert_eq!(codes[1], vec!["E0711"]);
    assert_eq!(record.attempts.len(), 3);
    let summary = metrics::summarize(&[record]);
    assert_eq!((summary.patches_blocked, summary.regenerations, summary.accepted), (1, 1, 1));
}

#[test]
fn an_accepted_implementation_is_not_replaced_without_a_diagnosis() {
    let (op, solver, config) = (debit(), Solver::locate().unwrap(), Config::default());
    let mut record = Record::new(&op);
    assert!(record.submit(&op, "test", GOOD, &solver, &config).accepted());
    let other = "if amount > balance {\n    return Err(DebitError::InsufficientBalance);\n}\nOk(balance - amount)";
    let report = record.submit(&op, "test", other, &solver, &config);
    assert_eq!(report.errors[0].code, "E0710");
    assert_eq!(record.attempts.len(), 1);
    assert!(record.submit(&op, "test", GOOD, &solver, &config).accepted());
}

#[test]
fn a_changed_contract_invalidates_the_record() {
    let spec = sandbox("05_debit.pacto");
    let state = spec.parent().unwrap().join("state");
    let op = debit();
    let mut record = Record::new(&op);
    record.submit(&op, "test", GOOD, &Solver::locate().unwrap(), &Config::default());
    record.save(&state, &op).unwrap();
    assert!(Record::load(&state, &op).accepted.is_some());
    let changed = std::fs::read_to_string(&spec).unwrap().replace("balance < amount", "balance <= amount");
    let changed_op = pacto::compile(&changed).unwrap().ops.remove(0);
    assert!(Record::load(&state, &changed_op).attempts.is_empty());
    let moved = std::fs::read_to_string(&spec).unwrap().replace("op debit", "\n\n\nop debit");
    let moved_op = pacto::compile(&moved).unwrap().ops.remove(0);
    assert!(Record::load(&state, &moved_op).accepted.is_some(), "moving a contract is not changing it");
}

#[test]
fn prompt_carries_the_contract_and_nothing_else() {
    let text = std::fs::read_to_string(root().join("specs/valid/05_debit.pacto")).unwrap();
    let both = format!("{text}\nop secret_other(a: u64) -> (r: u64)\n  ensures: r == a\n");
    let module = pacto::compile(&both).unwrap();
    let limits = Default::default();
    let prompt = generate::prompt(&Request { op: &module.ops[0], attempt: 1, feedback: &[], limits: &limits });
    assert!(prompt.contains("error: InsufficientBalance when balance < amount"), "{prompt}");
    assert!(prompt.contains("pub fn debit(balance: u64, amount: u64) -> Result<u64, DebitError>"));
    assert!(!prompt.contains("secret_other"));
}

#[test]
fn generator_output_must_be_structured() {
    let proposal = generate::parse_output("Sure!\n```json\n{\"body\": \"a + 1\"}\n```").unwrap();
    assert_eq!(proposal.body, "a + 1");
    assert_eq!(generate::parse_output("a + 1").unwrap_err().code, "E0701");
    assert_eq!(generate::parse_output("{\"code\": \"a\"}").unwrap_err().code, "E0701");
}

#[test]
fn no_library_exists_without_verification() {
    let spec = sandbox("05_debit.pacto");
    let out = spec.parent().unwrap().join("out");
    let outcome = commands::build(&spec, &Options::default());
    assert!(!outcome.ok);
    assert_eq!(outcome.json["errors"][0]["code"], "E0730");
    assert!(!out.exists());
    assert!(!commands::submit(&spec, "debit", BAD, "test", &Options::default()).ok);
    assert!(!commands::build(&spec, &Options::default()).ok);
    assert!(!out.exists());
}

#[test]
fn a_tampered_record_does_not_build() {
    let spec = sandbox("05_debit.pacto");
    assert!(commands::submit(&spec, "debit", GOOD, "test", &Options::default()).ok);
    let file = spec.parent().unwrap().join(".pacto/05_debit/payments.debit.json");
    let mut record: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    record["accepted"] = json!(BAD);
    std::fs::write(&file, record.to_string()).unwrap();
    let outcome = commands::build(&spec, &Options::default());
    assert!(!outcome.ok);
    assert!(!spec.parent().unwrap().join("out").exists());
}

#[test]
fn build_with_fixtures_produces_source_library_and_trace() {
    let spec = sandbox("07_transfer.pacto");
    let options = Options { fixtures: Some(root().join("fixtures")), ..Options::default() };
    let outcome = commands::build(&spec, &options);
    assert!(outcome.ok, "{}", outcome.text);
    let out = spec.parent().unwrap().join("out");
    assert!(out.join("libpayments.rlib").exists());
    let source = std::fs::read_to_string(out.join("payments.rs")).unwrap();
    assert!(source.contains("/// ensures: s + t == source + target"));
    let trace: Value = serde_json::from_str(&std::fs::read_to_string(out.join("payments.trace.json")).unwrap()).unwrap();
    let op = &trace["operations"][0];
    assert_eq!(op["spec_hash"].as_str().unwrap().len(), 64);
    assert_eq!(op["attempts"].as_array().unwrap().len(), 2);
    assert_eq!(op["attempts"][1]["generator"], "fixtures");
    let metrics = std::fs::read_to_string(spec.parent().unwrap().join(".pacto/07_transfer/metrics.jsonl")).unwrap();
    assert_eq!(metrics.lines().count(), 2);
}

#[test]
fn benchmark_reports_the_metrics() {
    let state = std::env::temp_dir().join(format!("pacto-bench-test-{}", std::process::id()));
    let options = Options { fixtures: Some(root().join("fixtures")), state: Some(state), ..Options::default() };
    let outcome = commands::bench(&root().join("specs/valid"), &options);
    assert!(outcome.ok, "{}", outcome.text);
    let summary = &outcome.json["summary"];
    assert_eq!(summary["operations"], 75);
    assert_eq!(summary["escalated"], 0);
    assert_eq!(summary["first_attempt_rate"], 0.49);
    assert_eq!(summary["mean_attempts"], 1.51);
}

fn rpc(id: u32, method: &str, params: Value) -> Value {
    pacto::mcp::handle(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap()
}

fn tool(name: &str, arguments: Value) -> (bool, Value) {
    let answer = rpc(9, "tools/call", json!({ "name": name, "arguments": arguments }));
    let result = &answer["result"];
    let payload = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap_or(Value::Null);
    (result["isError"] == false, payload)
}

/// An external agent runs the whole cycle through the MCP server and nothing else.
#[test]
fn an_agent_operates_the_full_cycle_over_mcp() {
    let spec = sandbox("05_debit.pacto");
    let path = spec.display().to_string();
    assert_eq!(rpc(1, "initialize", json!({ "protocolVersion": "2025-06-18" }))["result"]["serverInfo"]["name"], "pacto");
    assert!(pacto::mcp::handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    let tools = rpc(2, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["check", "map", "prompt", "submit", "verify", "build", "explain"]);

    assert!(tool("check", json!({ "spec": path })).0);
    let (ok, first) = tool("prompt", json!({ "spec": path, "operation": "debit" }));
    assert!(ok && first["attempt"] == 1 && first["prompt"].as_str().unwrap().contains("## Contract of `debit`"));
    let (ok, rejected) = tool("submit", json!({ "spec": path, "operation": "debit", "body": BAD }));
    assert!(!ok);
    assert_eq!(rejected["attempts_left"], 4);
    assert!(rejected["report"]["errors"][0]["counterexample"].is_object());
    let (_, second) = tool("prompt", json!({ "spec": path, "operation": "debit" }));
    assert!(second["attempt"] == 2 && second["prompt"].as_str().unwrap().contains("the previous attempt was rejected"));
    assert!(!tool("build", json!({ "spec": path })).0);
    assert!(tool("submit", json!({ "spec": path, "operation": "debit", "body": GOOD })).0);
    let (ok, built) = tool("build", json!({ "spec": path }));
    assert!(ok, "{built}");
    assert!(std::path::Path::new(built["files"]["library"].as_str().unwrap()).exists());
    assert_eq!(tool("explain", json!({ "code": "E0523" })).1["title"], "error returned outside its condition");
    assert!(!tool("submit", json!({ "spec": path })).0);
    assert_eq!(rpc(3, "nope", json!({}))["error"]["code"], -32601);
}

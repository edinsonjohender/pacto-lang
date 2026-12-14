//! What Pacto can do, shared by the CLI and the MCP server. Every command answers in text and JSON.

use crate::diag::Diagnostic;
use crate::generate::{self, CommandGenerator, FixtureGenerator, Generator, Request};
use crate::ir::{Module, Operation};
use crate::judge::{judge, Report};
use crate::session::{self, Config, Record};
use crate::z3::Solver;
use crate::{diag, metrics, project, rustgen, verify};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// External command that generates bodies. Falls back to `PACTO_GENERATOR`.
    pub generator: Option<String>,
    /// Root of recorded attempts: `<root>/<spec name>/<operation>/<attempt>.rs`.
    pub fixtures: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub state: Option<PathBuf>,
    pub attempts: Option<u32>,
    /// Forget stored attempts and start over.
    pub fresh: bool,
    /// For a project: fail `check` unless every implementation is present and up to date.
    pub locked: bool,
}

pub struct Outcome {
    pub ok: bool,
    pub json: Value,
    pub text: String,
}

struct Project {
    module: Module,
    solver: Solver,
    state: PathBuf,
    config: Config,
}

fn stem(spec: &Path) -> String {
    spec.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default()
}

fn parent(spec: &Path) -> PathBuf {
    spec.parent().map(Path::to_path_buf).unwrap_or_default()
}

pub(crate) fn failure(spec: &Path, errors: Vec<Diagnostic>) -> Outcome {
    let file = spec.display().to_string();
    let text = errors.iter().map(|error| error.render(&file)).collect::<Vec<_>>().join("\n");
    Outcome { ok: false, json: json!({ "ok": false, "errors": errors }), text }
}

/// Points each contract error at the clause it is about.
fn with_spans(module: &Module, errors: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let span_of = |node: &str| module.ops.iter().flat_map(Operation::clauses).find(|c| c.id == node).map(|c| c.span);
    errors
        .into_iter()
        .map(|error| match error.node.as_deref().and_then(span_of) {
            Some(span) if error.span.is_none() => error.at(span),
            _ => error,
        })
        .collect()
}

fn read(spec: &Path) -> Result<Module, Vec<Diagnostic>> {
    let text = std::fs::read_to_string(spec).map_err(|error| vec![Diagnostic::new("E0001", format!("{}: {error}", spec.display()))])?;
    crate::compile(&text)
}

/// Reads and fully checks a specification. No command works on an invalid one.
fn open(spec: &Path, options: &Options) -> Result<Project, Outcome> {
    let module = read(spec).map_err(|errors| failure(spec, errors))?;
    let solver = Solver::locate().map_err(|error| failure(spec, vec![error]))?;
    let mut errors: Vec<Diagnostic> = module.ops.iter().flat_map(|op| verify::check_spec(op, &solver)).collect();
    errors.extend(module.atomics.iter().flat_map(|atomic| pacto_core::transaction::check(atomic, &solver)));
    if !errors.is_empty() {
        return Err(failure(spec, with_spans(&module, errors)));
    }
    let state = options.state.clone().unwrap_or_else(|| parent(spec).join(".pacto").join(stem(spec)));
    let mut config = Config::default();
    config.max_attempts = options.attempts.unwrap_or(config.max_attempts);
    Ok(Project { module, solver, state, config })
}

fn find<'a>(spec: &Path, module: &'a Module, name: &str) -> Result<&'a Operation, Outcome> {
    module.ops.iter().find(|op| op.name == name).ok_or_else(|| {
        let detail = format!("`{name}` is not an operation of module `{}`", module.id);
        failure(spec, vec![Diagnostic::new("E0002", detail)])
    })
}

pub fn check(spec: &Path, options: &Options) -> Outcome {
    if spec.is_dir() {
        return project::check(spec, options);
    }
    let project = match open(spec, &Options::default()) {
        Ok(project) => project,
        Err(outcome) => return outcome,
    };
    let ops: Vec<&str> = project.module.ops.iter().map(|op| op.name.as_str()).collect();
    let (taken, _) = crate::exceptions::listed(project.module.ops.iter(), &[]);
    let text = format!("ok: {} ({})\n{taken}", project.module.id, ops.join(", "));
    Outcome { ok: true, json: json!({ "ok": true, "module": project.module.id, "operations": ops }), text }
}

pub fn explain(code: &str) -> Outcome {
    match diag::lookup(code) {
        Some((code, title, explanation)) => Outcome {
            ok: true,
            json: json!({ "ok": true, "code": code, "title": title, "explanation": explanation }),
            text: format!("{code}: {title}\n\n{explanation}\n"),
        },
        None => Outcome { ok: false, json: json!({ "ok": false, "code": code }), text: format!("unknown error code `{code}`\n") },
    }
}

/// What a generator needs to write the next attempt for one operation.
pub fn prompt(spec: &Path, name: &str, options: &Options) -> Outcome {
    if spec.is_dir() {
        return project::prompt(spec, name);
    }
    let project = match open(spec, options) {
        Ok(project) => project,
        Err(outcome) => return outcome,
    };
    match find(spec, &project.module, name) {
        Ok(op) => prompt_for(op, &project.state, &project.config),
        Err(outcome) => outcome,
    }
}

/// The prompt for the next attempt of one operation, given the attempts recorded in `state`.
pub(crate) fn prompt_for(op: &Operation, state: &Path, config: &Config) -> Outcome {
    let record = Record::load(state, op);
    let attempt = record.attempts.len() as u32 + 1;
    let request = Request { op, attempt, feedback: record.last_errors(), limits: &config.limits };
    let text = generate::prompt(&request);
    let json = json!({
        "ok": true, "operation": op.id, "attempt": attempt, "max_attempts": config.max_attempts,
        "accepted": record.accepted.is_some(), "prompt": text,
    });
    Outcome { ok: true, json, text }
}

pub(crate) fn reported(spec: &Path, op: &Operation, report: &Report, extra: Value) -> Outcome {
    let mut json = json!({ "ok": report.accepted(), "operation": op.id, "report": report });
    json.as_object_mut().expect("object").extend(extra.as_object().cloned().unwrap_or_default());
    let text = if report.accepted() {
        let notes: String = report.notes.iter().map(|note| format!("note[{}]: {}\n", note.code, note.detail)).collect();
        format!("accepted: {} ({} obligations proved in {} ms)\n{notes}", op.id, report.obligations, report.verify_ms)
    } else {
        failure(spec, report.errors.clone()).text
    };
    Outcome { ok: report.accepted(), json, text }
}

/// Verifies an existing implementation without recording anything.
pub fn verify_body(spec: &Path, name: &str, body: &str) -> Outcome {
    if spec.is_dir() {
        return project::verify_body(spec, name, body);
    }
    let project = match open(spec, &Options::default()) {
        Ok(project) => project,
        Err(outcome) => return outcome,
    };
    match find(spec, &project.module, name) {
        Ok(op) => reported(spec, op, &judge(op, body, &project.solver, &project.config.limits), json!({})),
        Err(outcome) => outcome,
    }
}

/// One step of the generation cycle, driven from outside: judge a body and record the attempt.
pub fn submit(spec: &Path, name: &str, body: &str, generator: &str, options: &Options) -> Outcome {
    if spec.is_dir() {
        return project::submit(spec, name, body, generator);
    }
    let project = match open(spec, options) {
        Ok(project) => project,
        Err(outcome) => return outcome,
    };
    match find(spec, &project.module, name) {
        Ok(op) => submit_for(spec, op, (body, generator), &project.state, &project.config, &project.solver),
        Err(outcome) => outcome,
    }
}

/// Judges `(body, generator name)` for one operation and records the attempt in `state`.
pub(crate) fn submit_for(spec: &Path, op: &Operation, sent: (&str, &str), state: &Path, config: &Config, solver: &Solver) -> Outcome {
    let mut record = Record::load(state, op);
    let before = record.attempts.len();
    let report = record.submit(op, sent.1, sent.0, solver, config);
    if let Err(error) = record.save(state, op).and_then(|_| metrics::log(state, &record, before)) {
        return failure(spec, vec![Diagnostic::new("E0001", format!("{}: {error}", state.display()))]);
    }
    let used = record.attempts.len() as u32;
    let extra = json!({ "attempts_used": used, "attempts_left": config.max_attempts.saturating_sub(used) });
    reported(spec, op, &report, extra)
}

fn generator(spec: &Path, options: &Options) -> Option<Box<dyn Generator>> {
    if let Some(root) = &options.fixtures {
        return Some(Box::new(FixtureGenerator { dir: root.join(stem(spec)) }));
    }
    let command = options.generator.clone().or_else(|| std::env::var("PACTO_GENERATOR").ok())?;
    Some(Box::new(CommandGenerator { command }))
}

/// Runs the cycle for every operation that has no accepted implementation yet.
fn generate_all(spec: &Path, project: &Project, options: &Options) -> Vec<Record> {
    let mut generator = generator(spec, options);
    let mut records = Vec::new();
    for op in &project.module.ops {
        let mut record = if options.fresh { Record::new(op) } else { Record::load(&project.state, op) };
        let before = record.attempts.len();
        if let Some(generator) = generator.as_mut() {
            session::run(op, &mut record, generator.as_mut(), &project.solver, &project.config);
        }
        let _ = record.save(&project.state, op).and_then(|_| metrics::log(&project.state, &record, before));
        records.push(record);
    }
    records
}

/// Operations without an accepted implementation, each with the evidence of its last attempt.
fn pending(module: &Module, records: &[Record]) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    for (op, record) in module.ops.iter().zip(records) {
        errors.extend(unsettled(op, record));
    }
    errors
}

/// Why one operation has no accepted implementation, with the evidence of its last attempt.
pub(crate) fn unsettled(op: &Operation, record: &Record) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    if record.attempts.is_empty() {
        let detail = format!("`{}` has no implementation; give a generator or submit one", op.name);
        errors.push(Diagnostic::new("E0730", detail).on(&op.id));
    }
    errors.extend(record.escalation(op).filter(|_| !record.attempts.is_empty()));
    if record.accepted.is_none() {
        errors.extend(record.last_errors().iter().cloned());
    }
    errors
}

fn compile_library(source: &Path, out: &Path, name: &str) -> Option<Diagnostic> {
    let output = Command::new("rustc")
        .args([
            "--edition",
            "2021",
            "--crate-type",
            "rlib",
            "-D",
            "warnings",
            "-A",
            "unused_parens",
            "-A",
            "unused_doc_comments",
            "--error-format",
            "short",
        ])
        .args(["--crate-name", name, "--out-dir"])
        .arg(out)
        .arg(source)
        .output();
    match output {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(Diagnostic::new("E0540", String::from_utf8_lossy(&output.stderr).trim().to_string())),
        Err(error) => Some(Diagnostic::new("E0540", format!("could not run rustc: {error}"))),
    }
}

/// Writes the Rust module, its compiled library and its trace. Re-verifies every body first.
fn emit(spec: &Path, project: &Project, records: &[Record], out: &Path) -> Result<Value, Vec<Diagnostic>> {
    let mut bodies = Vec::new();
    for (op, record) in project.module.ops.iter().zip(records) {
        let body = record.accepted.clone().expect("pending operations were ruled out");
        let report = judge(op, &body, &project.solver, &project.config.limits);
        if !report.accepted() {
            return Err(report.errors);
        }
        bodies.push(body);
    }
    let io = |error: std::io::Error| vec![Diagnostic::new("E0001", format!("{}: {error}", out.display()))];
    std::fs::create_dir_all(out).map_err(io)?;
    let name = &project.module.id;
    let source = out.join(format!("{name}.rs"));
    let trace = out.join(format!("{name}.trace.json"));
    std::fs::write(&source, rustgen::module(&project.module, &bodies)).map_err(io)?;
    let traced = json!({ "spec": spec.display().to_string(), "operations": records });
    std::fs::write(&trace, serde_json::to_string_pretty(&traced).expect("traces serialize")).map_err(io)?;
    if let Some(error) = compile_library(&source, out, name) {
        return Err(vec![error]);
    }
    let library = out.join(format!("lib{name}.rlib"));
    Ok(json!({ "source": source, "library": library, "trace": trace }))
}

/// Generate what is missing, verify everything, and only then produce the library.
pub fn build(spec: &Path, options: &Options) -> Outcome {
    if spec.is_dir() {
        return crate::assemble::build(spec, options);
    }
    let project = match open(spec, options) {
        Ok(project) => project,
        Err(outcome) => return outcome,
    };
    let records = generate_all(spec, &project, options);
    let errors = pending(&project.module, &records);
    if !errors.is_empty() {
        return failure(spec, errors);
    }
    let out = options.out.clone().unwrap_or_else(|| parent(spec).join("out"));
    match emit(spec, &project, &records, &out) {
        Ok(files) => {
            let summary = metrics::summarize(&records);
            let text = format!(
                "built {}\n  source:  {}\n  library: {}\n  trace:   {}\n",
                project.module.id,
                files["source"].as_str().unwrap_or(""),
                files["library"].as_str().unwrap_or(""),
                files["trace"].as_str().unwrap_or("")
            );
            Outcome { ok: true, json: json!({ "ok": true, "files": files, "summary": summary }), text }
        }
        Err(errors) => failure(spec, errors),
    }
}

fn spec_files(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut specs: Vec<PathBuf> = entries.filter(|path| path.extension().is_some_and(|ext| ext == "pacto")).collect();
    specs.sort();
    specs
}

/// Runs the cycle from scratch over every specification in a directory and reports the metrics.
pub fn bench(dir: &Path, options: &Options) -> Outcome {
    let options = Options { fresh: true, ..options.clone() };
    let mut records = Vec::new();
    for spec in spec_files(dir) {
        let state = options.state.clone().unwrap_or_else(|| dir.join(".pacto").join("bench")).join(stem(&spec));
        let _ = std::fs::remove_dir_all(&state);
        let scoped = Options { state: Some(state), ..options.clone() };
        match open(&spec, &scoped) {
            Ok(project) => records.extend(generate_all(&spec, &project, &scoped)),
            Err(outcome) => return outcome,
        }
    }
    let summary = metrics::summarize(&records);
    let results: Vec<Value> =
        records.iter().map(|r| json!({ "op": r.op, "accepted": r.accepted.is_some(), "attempts": r.attempts.len() })).collect();
    let mut text: String = results
        .iter()
        .map(|r| {
            format!(
                "{:<40} {:<9} attempts: {}\n",
                r["op"].as_str().unwrap_or(""),
                if r["accepted"] == true { "accepted" } else { "escalated" },
                r["attempts"]
            )
        })
        .collect();
    text.push_str(&format!("\n{}\n", serde_json::to_string_pretty(&summary).expect("summaries serialize")));
    Outcome { ok: summary.escalated == 0, json: json!({ "ok": summary.escalated == 0, "summary": summary, "results": results }), text }
}

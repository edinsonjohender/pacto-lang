//! A project on disk: `pacto.toml`, the contracts, the generated code and the lock that ties them.

use crate::commands::{self, failure, Options, Outcome};
use crate::config::{self, Manifest};
use crate::judge::judge;
use crate::lock::{self, Lock};
use crate::secrets;
use crate::session::{spec_hash, Config};
use crate::z3::Solver;
use pacto_core::diag::Diagnostic;
use pacto_core::ir::Operation;
use pacto_core::map::{self, Status};
use pacto_core::project::{self as core, Project, Source, Unit};
use pacto_core::verify;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct Workspace {
    pub root: PathBuf,
    pub manifest: Manifest,
    pub project: Project,
    pub solver: Solver,
    pub config: Config,
}

fn collect(dir: &Path, prefix: &str, found: &mut Vec<Source>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        if path.is_dir() {
            collect(&path, &format!("{prefix}{name}/"), found)?;
        } else if name.ends_with(".pacto") {
            found.push(Source { path: format!("{prefix}{name}"), text: std::fs::read_to_string(&path)? });
        }
    }
    Ok(())
}

/// Every contract file, in a stable order.
fn sources(root: &Path) -> Result<Vec<Source>, Diagnostic> {
    let dir = root.join("contracts");
    let mut found = Vec::new();
    collect(&dir, "", &mut found).map_err(|error| Diagnostic::new("E0003", format!("{}: {error}", dir.display())))?;
    found.sort_by(|a, b| a.path.cmp(&b.path));
    if found.is_empty() {
        return Err(Diagnostic::new("E0003", format!("{} holds no `.pacto` file", dir.display())));
    }
    Ok(found)
}

/// Errors name files as the core knows them; a person looks for them from the project root.
fn from_root(mut error: Diagnostic) -> Diagnostic {
    error.file = error.file.map(|file| format!("contracts/{file}"));
    error
}

/// Contracts that are ill defined or contradictory, each pointed at its clause.
fn ill_formed(unit: &Unit, solver: &Solver) -> Vec<Diagnostic> {
    let span_of = |op: &Operation, node: &str| op.clauses().find(|clause| clause.id == node).map(|clause| clause.span);
    let mut errors = Vec::new();
    for op in &unit.module.ops {
        for error in verify::check_spec(op, solver) {
            let span = error.node.as_deref().and_then(|node| span_of(op, node));
            let placed = span.map_or(error.clone(), |span| error.clone().at(span));
            errors.push(placed.in_file(format!("contracts/{}", unit.path)));
        }
    }
    let atomics = unit.module.atomics.iter().flat_map(|atomic| pacto_core::transaction::check(atomic, solver));
    errors.extend(atomics.map(|error| error.in_file(format!("contracts/{}", unit.path))));
    errors
}

/// Reads and fully checks a project. No command works on an invalid one.
pub fn open(root: &Path) -> Result<Workspace, Vec<Diagnostic>> {
    let manifest = config::read(root).map_err(|error| vec![error])?;
    let sources = sources(root).map_err(|error| vec![error])?;
    let project = core::compile(&sources, &manifest.rules()).map_err(|errors| errors.into_iter().map(from_root).collect::<Vec<_>>())?;
    let solver = Solver::locate().map_err(|error| vec![error])?;
    let errors: Vec<Diagnostic> = project.units.iter().flat_map(|unit| ill_formed(unit, &solver)).collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let config = manifest.config();
    Ok(Workspace { root: root.to_path_buf(), manifest, project, solver, config })
}

impl Workspace {
    pub fn state_dir(&self) -> PathBuf {
        self.root.join(".pacto")
    }

    pub fn find(&self, id: &str) -> Result<&Operation, Diagnostic> {
        self.project
            .op(id)
            .ok_or_else(|| Diagnostic::new("E0002", format!("`{id}` is not an operation of this project; name it as `module.operation`")))
    }
}

/// The file that holds the proved code of a module.
pub fn module_file(module: &str) -> String {
    format!("impl/src/proved/{module}.rs")
}

/// What the lock and the files on disk say about the implementations.
pub struct State {
    pub lock: Lock,
    pub status: Status,
    /// Generated files that are missing or differ from what was generated.
    pub edited: Vec<Diagnostic>,
}

fn intact(root: &Path, file: &str, expected: &str) -> bool {
    std::fs::read_to_string(root.join(file)).is_ok_and(|text| lock::hash(&text) == expected)
}

/// Files under `impl/src` that the lock does not know: nobody but Pacto writes there.
fn strangers(root: &Path, lock: &Lock) -> Vec<Diagnostic> {
    let listed = |dir: &str| {
        let entries = std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten();
        let files = entries.filter(|entry| entry.path().is_file());
        files.map(|entry| format!("{dir}/{}", entry.file_name().to_string_lossy())).collect::<Vec<_>>()
    };
    let names = listed("impl/src").into_iter().chain(listed("impl/src/proved"));
    let unknown = names.filter(|name| !lock.files.contains_key(name));
    unknown.map(|name| Diagnostic::new("E0731", "this file was not generated by Pacto").in_file(name)).collect()
}

pub fn state(workspace: &Workspace) -> State {
    let lock = Lock::read(&workspace.root);
    let broken: Vec<&String> =
        lock.files.iter().filter(|(file, hash)| !intact(&workspace.root, file, hash)).map(|(file, _)| file).collect();
    let mut edited: Vec<Diagnostic> =
        broken.iter().map(|file| Diagnostic::new("E0731", "differs from what Pacto generated").in_file(file.as_str())).collect();
    edited.extend(strangers(&workspace.root, &lock));
    let mut status = Status::new();
    for op in workspace.project.ops() {
        let label = match lock.operations.get(&op.id) {
            None => "missing",
            Some(entry) if entry.contract != spec_hash(op) => "stale",
            Some(_) if broken.contains(&&module_file(op.module())) => "edited",
            Some(_) => "implemented",
        };
        status.insert(op.id.clone(), label.to_string());
    }
    State { lock, status, edited }
}

fn failed(root: &Path, errors: Vec<Diagnostic>) -> Outcome {
    failure(root, errors)
}

fn opened(root: &Path) -> Result<Workspace, Outcome> {
    open(root).map_err(|errors| failed(root, errors))
}

/// Operations whose implementation is absent or older than their contract.
fn outdated(state: &State) -> Vec<Diagnostic> {
    let behind = state.status.iter().filter(|(_, label)| matches!(label.as_str(), "missing" | "stale"));
    behind.map(|(id, label)| Diagnostic::new("E0732", format!("`{id}` is {label}; run `pacto build`")).on(id.as_str())).collect()
}

fn counts(state: &State) -> String {
    let count = |label: &str| state.status.values().filter(|found| *found == label).count();
    let parts = ["implemented", "stale", "edited", "missing"].map(|label| (count(label), label));
    parts.iter().filter(|(count, _)| *count > 0).map(|(count, label)| format!("{count} {label}")).collect::<Vec<_>>().join(", ")
}

/// Proves again every implementation the lock calls accepted. The lock is a file like any other:
/// someone can edit it together with the code, and only the proof tells.
/// Generated files that are not what the contracts and the accepted bodies produce today:
/// a changed entity or error catalog leaves every operation valid and its file behind.
fn behind(workspace: &Workspace, bodies: &BTreeMap<String, String>) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    for (path, wanted) in crate::assemble::files(workspace, bodies) {
        let found = std::fs::read_to_string(workspace.root.join(&path)).unwrap_or_default();
        if lock::hash(&found) != lock::hash(&wanted) {
            let detail = "the generated file is behind the contracts; run `pacto build`";
            errors.push(Diagnostic::new("E0732", detail).in_file(path));
        }
    }
    errors
}

fn reproved(workspace: &Workspace, state: &State, notes: &mut Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let mut bodies = BTreeMap::new();
    for op in workspace.project.ops().filter(|op| state.status.get(&op.id).is_some_and(|label| label == "implemented")) {
        match crate::assemble::kept(workspace, state, op) {
            None => {
                let detail = format!("the body of `{}` is not the one recorded in {}", op.id, lock::FILE);
                errors.push(Diagnostic::new("E0731", detail).in_file(module_file(op.module())));
            }
            Some((body, _)) => {
                let report = judge(op, &body, &workspace.solver, &workspace.config.limits);
                errors.extend(report.errors);
                notes.extend(report.notes);
                bodies.insert(op.id.clone(), body);
            }
        }
    }
    if errors.is_empty() && bodies.len() == workspace.project.ops().count() {
        errors.extend(behind(workspace, &bodies));
    }
    errors
}

/// Contracts, generated code and secrets. With `locked`, also that nothing needs to be built
/// and that every implementation in place still passes its proof.
pub fn check(root: &Path, options: &Options) -> Outcome {
    let workspace = match opened(root) {
        Ok(workspace) => workspace,
        Err(outcome) => return outcome,
    };
    let state = state(&workspace);
    let mut errors = state.edited.clone();
    let mut notes = Vec::new();
    errors.extend(secrets::lint(root));
    if options.locked {
        errors.extend(outdated(&state));
        errors.extend(reproved(&workspace, &state, &mut notes));
    }
    if !errors.is_empty() {
        return failed(root, errors);
    }
    let name = &workspace.manifest.project.name;
    let (taken, exceptions) = crate::exceptions::listed(workspace.project.ops(), &notes);
    let text =
        format!("ok: {name}: {} modules, {} operations ({})\n{taken}", workspace.project.units.len(), state.status.len(), counts(&state));
    let mut json = json!({ "ok": true, "project": name, "operations": state.status });
    json.as_object_mut().expect("object").extend(exceptions.as_object().cloned().unwrap_or_default());
    Outcome { ok: true, json, text }
}

/// What exists in the project and what depends on what, without any implementation.
pub fn map(root: &Path) -> Outcome {
    let workspace = match opened(root) {
        Ok(workspace) => workspace,
        Err(outcome) => return outcome,
    };
    let state = state(&workspace);
    let name = &workspace.manifest.project.name;
    let mut json = map::to_json(name, &workspace.project, &state.status);
    json["ok"] = json!(true);
    Outcome { ok: true, json, text: map::to_text(name, &workspace.project, &state.status) }
}

pub fn prompt(root: &Path, id: &str) -> Outcome {
    let workspace = match opened(root) {
        Ok(workspace) => workspace,
        Err(outcome) => return outcome,
    };
    match workspace.find(id) {
        Ok(op) => commands::prompt_for(op, &workspace.state_dir(), &workspace.config),
        Err(error) => failed(root, vec![error]),
    }
}

pub fn submit(root: &Path, id: &str, body: &str, generator: &str) -> Outcome {
    let workspace = match opened(root) {
        Ok(workspace) => workspace,
        Err(outcome) => return outcome,
    };
    match workspace.find(id) {
        Ok(op) => commands::submit_for(root, op, (body, generator), &workspace.state_dir(), &workspace.config, &workspace.solver),
        Err(error) => failed(root, vec![error]),
    }
}

pub fn verify_body(root: &Path, id: &str, body: &str) -> Outcome {
    let workspace = match opened(root) {
        Ok(workspace) => workspace,
        Err(outcome) => return outcome,
    };
    match workspace.find(id) {
        Ok(op) => commands::reported(root, op, &judge(op, body, &workspace.solver, &workspace.config.limits), json!({})),
        Err(error) => failed(root, vec![error]),
    }
}

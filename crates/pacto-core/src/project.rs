//! A project: several modules checked together, and the rules that only make sense across files.

use crate::architecture::{self, Layer};
use crate::ast::{self, Base};
use crate::diag::Diagnostic;
use crate::ir::{self, Clause, Module, Operation};
use crate::world::World;
use crate::{check, parser};
use serde::Serialize;
use std::collections::BTreeMap;

/// A contract file: its path under `contracts`, with forward slashes, and its text.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: String,
    pub text: String,
}

/// Limits on the contracts themselves, read from `pacto.toml`.
#[derive(Debug, Clone)]
pub struct Rules {
    pub max_file_lines: usize,
    pub max_operations: usize,
    /// The layers of the project. Empty: no architecture is declared.
    pub layers: Vec<Layer>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { max_file_lines: 200, max_operations: 20, layers: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeInfo {
    pub name: String,
    pub base: Base,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refinement: Option<String>,
}

/// One contract file after checking.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unit {
    pub path: String,
    /// Under `shared`: meant to be used by other modules.
    pub shared: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    pub types: Vec<TypeInfo>,
    pub module: Module,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    pub units: Vec<Unit>,
    /// The error catalog, in declaration order.
    pub errors: Vec<String>,
}

impl Project {
    pub fn ops(&self) -> impl Iterator<Item = &Operation> {
        self.units.iter().flat_map(|unit| &unit.module.ops)
    }

    pub fn op(&self, id: &str) -> Option<&Operation> {
        self.ops().find(|op| op.id == id)
    }
}

pub fn is_shared(path: &str) -> bool {
    path.starts_with("shared/")
}

pub fn is_catalog(path: &str) -> bool {
    path.starts_with("errors/")
}

type Parsed<'a> = Vec<(&'a Source, ast::File)>;

fn parse_all(sources: &[Source]) -> Result<Parsed<'_>, Vec<Diagnostic>> {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    for source in sources {
        match parser::parse(&source.text) {
            Ok(file) => files.push((source, file)),
            Err(error) => errors.push(error.in_file(&source.path)),
        }
    }
    if errors.is_empty() {
        scaled(files)
    } else {
        Err(errors)
    }
}

/// Checks the scales of every file against the types of all of them, and leaves integers only.
fn scaled(mut files: Parsed<'_>) -> Result<Parsed<'_>, Vec<Diagnostic>> {
    let all: Vec<&ast::File> = files.iter().map(|(_, file)| file).collect();
    let scales = crate::scale::Scales::declared(&all);
    let hosts = crate::scale::answers(&all, &scales);
    let mut errors = Vec::new();
    for (source, file) in &mut files {
        errors.extend(crate::scale::resolve(file, &scales, &hosts).into_iter().map(|error| error.in_file(&source.path)));
    }
    if errors.is_empty() {
        Ok(files)
    } else {
        Err(errors)
    }
}

/// Rules about one file that need to know where it is.
fn placement(source: &Source, file: &ast::File, rules: &Rules) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let lines = source.text.lines().count();
    if lines > rules.max_file_lines {
        errors.push(Diagnostic::new("E0611", format!("{lines} lines; the limit is {}", rules.max_file_lines)));
    }
    if file.ops.len() > rules.max_operations {
        let detail = format!("module `{}` has {} operations; the limit is {}", file.module.text, file.ops.len(), rules.max_operations);
        errors.push(Diagnostic::new("E0611", detail).at(file.module.span));
    }
    if !is_catalog(&source.path) {
        let outside =
            |name: &ast::Name| Diagnostic::new("E0211", format!("`{}` must be declared under `errors/`", name.text)).at(name.span);
        errors.extend(file.errors.iter().map(outside));
    }
    if file.module.text == "errors" && !file.ops.is_empty() {
        let detail = "module `errors` is reserved for the catalog and cannot declare operations";
        errors.push(Diagnostic::new("E0202", detail).at(file.module.span));
    }
    errors
}

/// Names that must be unique across the whole project: modules and catalog entries.
/// Modules every generated crate has; `errors` is also one, and may only hold the catalog.
const RESERVED: &[&str] = &["guard", "secret", "proved", "lib"];

fn unique_across(files: &Parsed) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let mut modules: BTreeMap<&str, &str> = BTreeMap::new();
    let mut catalog: BTreeMap<&str, &str> = BTreeMap::new();
    for (source, file) in files {
        if let Some(first) = modules.insert(&file.module.text, &source.path) {
            let detail = format!("module `{}` is already declared in `{first}`", file.module.text);
            errors.push(Diagnostic::new("E0210", detail).at(file.module.span).in_file(&source.path));
        }
        let has_code = !(file.ops.is_empty() && file.entities.is_empty());
        if RESERVED.contains(&file.module.text.as_str()) || (file.module.text == "errors" && has_code) {
            let detail = format!("module name `{}` is taken by the generated crate", file.module.text);
            errors.push(Diagnostic::new("E0210", detail).at(file.module.span).in_file(&source.path));
        }
        for name in &file.errors {
            if let Some(first) = catalog.insert(&name.text, &source.path).filter(|first| *first != source.path) {
                let detail = format!("error `{}` is already declared in `{first}`", name.text);
                errors.push(Diagnostic::new("E0202", detail).at(name.span).in_file(&source.path));
            }
        }
    }
    errors
}

/// What a contract says once the names of its parameters are forgotten.
fn shape(op: &Operation) -> String {
    let vars: Vec<&ir::Var> = op.inputs.iter().chain(&op.outputs).collect();
    let neutral = |name: &str| vars.iter().position(|var| var.name == name).map_or(name.to_string(), |index| format!("#{index}"));
    let text = |clause: &Clause| clause.term.rename(&neutral).text();
    let mut parts: Vec<String> =
        vars.iter().map(|var| format!("{}:{}", var.ty.name(), var.refinements.iter().map(text).collect::<Vec<_>>().join("&"))).collect();
    parts.push(format!("in={}", op.inputs.len()));
    for (label, clauses) in [("requires", &op.requires), ("ensures", &op.ensures), ("never", &op.never)] {
        parts.extend(clauses.iter().map(|clause| format!("{label} {}", text(clause))));
    }
    parts.extend(op.errors.iter().map(|case| format!("error {} {}", case.name, text(&case.when))));
    parts.join("|")
}

fn has_contract(op: &Operation) -> bool {
    op.clauses().next().is_some()
}

/// Definitions outside `shared` that repeat a shared one: reuse is the point of `shared`.
fn duplicates(units: &[Unit], files: &Parsed) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let shared: Vec<&Unit> = units.iter().filter(|unit| unit.shared).collect();
    for (unit, (_, file)) in units.iter().zip(files).filter(|(unit, _)| !unit.shared) {
        for (info, def) in unit.types.iter().zip(&file.types).filter(|(info, _)| info.refinement.is_some()) {
            let same = |other: &&TypeInfo| other.base == info.base && other.refinement == info.refinement;
            let found =
                shared.iter().find_map(|home| home.types.iter().find(same).map(|other| format!("{}.{}", home.module.id, other.name)));
            if let Some(original) = found {
                let detail = format!("type `{}` repeats `{original}`", info.name);
                errors.push(Diagnostic::new("E0213", detail).at(def.name.span).in_file(&unit.path));
            }
        }
        for (op, declared) in unit.module.ops.iter().zip(&file.ops).filter(|(op, _)| has_contract(op)) {
            let original = shared.iter().flat_map(|home| &home.module.ops).find(|other| shape(other) == shape(op));
            if let Some(original) = original {
                let detail = format!("operation `{}` has the same contract as `{}`", op.name, original.id);
                errors.push(Diagnostic::new("E0213", detail).at(declared.name.span).in_file(&unit.path));
            }
        }
    }
    errors
}

fn unit(source: &Source, file: &ast::File, world: &World, rules: &Rules) -> Unit {
    let info = |def: &ast::TypeDef| TypeInfo {
        name: def.name.text.clone(),
        base: def.base,
        refinement: def.refinement.as_ref().map(ir::refinement_text),
    };
    Unit {
        path: source.path.clone(),
        shared: is_shared(&source.path),
        layer: architecture::layer_of(&rules.layers, &file.module.text).map(str::to_string),
        types: file.types.iter().map(info).collect(),
        module: ir::lower_in(file, world),
    }
}

/// Checks every file of a project together. Returns every error found, each with its file.
pub fn compile(sources: &[Source], rules: &Rules) -> Result<Project, Vec<Diagnostic>> {
    let files = parse_all(sources)?;
    let world = World::project(files.iter().map(|(_, file)| file).collect());
    let mut errors = unique_across(&files);
    for (source, file) in &files {
        let found = check::check_in(file, &world).into_iter().chain(placement(source, file, rules));
        errors.extend(found.map(|error| error.in_file(&source.path)));
    }
    if errors.is_empty() {
        errors.extend(architecture::check(&rules.layers, &files));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let units: Vec<Unit> = files.iter().map(|(source, file)| unit(source, file, &world, rules)).collect();
    let errors = duplicates(&units, &files);
    if !errors.is_empty() {
        return Err(errors);
    }
    let catalog = files.iter().flat_map(|(_, file)| &file.errors).map(|name| name.text.clone()).collect();
    Ok(Project { units, errors: catalog })
}

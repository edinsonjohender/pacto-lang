//! The shape of a project: which modules form each layer, what a layer may depend on, what it may touch.
//!
//! Checked on the contracts alone. Generated code can only call what a contract lists under `uses`,
//! so a dependency that is not in a contract does not exist.

use crate::ast::{self, File, Name, TypeName};
use crate::diag::Diagnostic;
use crate::project::{is_shared, Source};
use std::collections::BTreeMap;

/// One layer, as `pacto.toml` declares it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layer {
    pub name: String,
    pub modules: Vec<String>,
    /// The other layers this one may depend on.
    pub uses: Vec<String>,
    /// The effects its operations may have. `None`: any.
    pub effects: Option<Vec<String>>,
}

type Parsed<'a> = [(&'a Source, File)];

/// Every name in a file that points into another module, with the module it points to.
fn dependencies(file: &File) -> Vec<(&str, &Name)> {
    let typed = |param: &'_ ast::Param| match &param.ty.name {
        TypeName::Alias(alias) => alias.split_once('.').map(|(module, _)| (module.to_string(), param.ty.span)),
        TypeName::Base(_) => None,
    };
    let mut found: Vec<(&str, &Name)> = Vec::new();
    for op in &file.ops {
        for name in op.uses.iter().chain(&op.needs).chain(&op.grants) {
            if let Some((module, _)) = name.text.split_once('.') {
                found.push((module, name));
            }
        }
    }
    let stores = file.stores.iter().flat_map(|store| store.needs.iter().chain([&store.entity]));
    let atomics = file.atomics.iter().flat_map(|def| def.needs.iter().chain(def.runs.iter().map(|run| &run.op)));
    for name in stores.chain(atomics) {
        if let Some((module, _)) = name.text.split_once('.') {
            found.push((module, name));
        }
    }
    let params = file.ops.iter().flat_map(|op| op.inputs.iter().chain(&op.outputs));
    for param in params.chain(file.entities.iter().flat_map(|entity| &entity.fields)) {
        if let (Some(_), TypeName::Alias(alias)) = (typed(param), &param.ty.name) {
            found.push((alias.split_once('.').map_or("", |(module, _)| module), &param.name));
        }
    }
    found
}

fn config(detail: String) -> Diagnostic {
    Diagnostic::new("E0003", format!("pacto.toml: {detail}")).in_file("pacto.toml")
}

/// Whether `from` reaches `target` by following `uses`.
fn reaches(layers: &[Layer], from: &str, target: &str, seen: &mut Vec<String>) -> bool {
    let Some(layer) = layers.iter().find(|layer| layer.name == from) else { return false };
    layer.uses.iter().any(|next| {
        next == target
            || (!seen.contains(next) && {
                seen.push(next.clone());
                reaches(layers, next, target, seen)
            })
    })
}

/// What is wrong with the declaration itself, before looking at any contract.
fn declared(layers: &[Layer], files: &Parsed) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let known = |module: &str| files.iter().any(|(_, file)| file.module.text == module);
    for (index, layer) in layers.iter().enumerate() {
        if layers[..index].iter().any(|earlier| earlier.name == layer.name) {
            errors.push(config(format!("layer `{}` is declared twice", layer.name)));
        }
        for module in layer.modules.iter().filter(|module| !known(module)) {
            errors.push(config(format!("layer `{}` lists `{module}`, which is not a module", layer.name)));
        }
        for other in layer.uses.iter().filter(|other| !layers.iter().any(|known| known.name == **other)) {
            errors.push(config(format!("layer `{}` uses `{other}`, which is not a layer", layer.name)));
        }
        for effect in layer.effects.iter().flatten().filter(|effect| !crate::check::EFFECTS.contains(&effect.as_str())) {
            errors.push(config(format!("layer `{}` allows `{effect}`, which is not an effect", layer.name)));
        }
        if reaches(layers, &layer.name, &layer.name, &mut Vec::new()) {
            errors.push(config(format!("layer `{}` depends on itself through other layers", layer.name)));
        }
    }
    errors
}

/// The layer of each module. A module in two layers, or in none while layers exist, is an error.
fn assignment<'a>(layers: &'a [Layer], files: &Parsed, errors: &mut Vec<Diagnostic>) -> BTreeMap<String, &'a Layer> {
    let mut assigned = BTreeMap::new();
    for (source, file) in files {
        let module = &file.module;
        let homes: Vec<&Layer> = layers.iter().filter(|layer| layer.modules.contains(&module.text)).collect();
        let has_code = !(file.ops.is_empty() && file.entities.is_empty() && file.types.is_empty());
        let detail = match homes[..] {
            [one] => {
                assigned.insert(module.text.clone(), one);
                continue;
            }
            [] if !has_code => continue,
            [] => format!("module `{}` belongs to no layer; add it to one in pacto.toml", module.text),
            _ => format!("module `{}` belongs to more than one layer", module.text),
        };
        errors.push(Diagnostic::new("E0440", detail).at(module.span).in_file(&source.path));
    }
    assigned
}

/// A shared module is used by anyone, so it may depend only on other shared modules.
fn shared(files: &Parsed) -> Vec<Diagnostic> {
    let path_of = |module: &str| files.iter().find(|(_, file)| file.module.text == module).map(|(source, _)| source.path.as_str());
    let mut errors = Vec::new();
    for (source, file) in files.iter().filter(|(source, _)| is_shared(&source.path)) {
        for (module, name) in dependencies(file) {
            if path_of(module).is_some_and(|path| !is_shared(path)) {
                let detail = format!("shared module `{}` depends on `{module}`, which is not shared", file.module.text);
                errors.push(Diagnostic::new("E0440", detail).at(name.span).in_file(&source.path));
            }
        }
    }
    errors
}

fn layered(layers: &[Layer], files: &Parsed) -> Vec<Diagnostic> {
    let mut errors = declared(layers, files);
    let assigned = assignment(layers, files, &mut errors);
    for (source, file) in files {
        let Some(layer) = assigned.get(&file.module.text) else { continue };
        for (module, name) in dependencies(file) {
            let Some(other) = assigned.get(module) else { continue };
            if other.name != layer.name && !layer.uses.contains(&other.name) {
                let detail = format!(
                    "`{}` is in layer `{}`, which may not depend on layer `{}` (`{module}`)",
                    file.module.text, layer.name, other.name
                );
                errors.push(Diagnostic::new("E0440", detail).at(name.span).in_file(&source.path));
            }
        }
        let Some(allowed) = &layer.effects else { continue };
        // An atomic operation is a use of storage, whether or not the word is written.
        for def in file.atomics.iter().filter(|_| !allowed.iter().any(|effect| effect == "storage")) {
            let detail = format!("layer `{}` may not have effect `storage`, and `{}` is an atomic operation", layer.name, def.name.text);
            errors.push(Diagnostic::new("E0440", detail).at(def.name.span).in_file(&source.path));
        }
        for effect in file.ops.iter().flat_map(|op| &op.effects).filter(|effect| !allowed.contains(&effect.text)) {
            let detail = format!("layer `{}` may not have effect `{}`", layer.name, effect.text);
            errors.push(Diagnostic::new("E0440", detail).at(effect.span).in_file(&source.path));
        }
    }
    errors
}

/// Every way the contracts break the declared architecture.
pub fn check(layers: &[Layer], files: &Parsed) -> Vec<Diagnostic> {
    let mut errors = shared(files);
    if !layers.is_empty() {
        errors.extend(layered(layers, files));
    }
    errors
}

/// The layer a module was put in, if the project declares layers.
pub fn layer_of<'a>(layers: &'a [Layer], module: &str) -> Option<&'a str> {
    layers.iter().find(|layer| layer.modules.iter().any(|known| known == module)).map(|layer| layer.name.as_str())
}

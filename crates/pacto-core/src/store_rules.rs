//! Stores and atomic operations, checked on the contract: every name resolves, every type agrees,
//! everything loaded has an error for when it is not there, and everything changed is saved.

use crate::ast::{AtomicDef, Base, File, Name, Op, StoreDef, TypeName, TypeRef};
use crate::diag::Diagnostic;
use crate::world::World;
use std::collections::BTreeMap;

/// What a name stands for inside an atomic operation.
#[derive(Clone, PartialEq)]
enum Kind {
    Scalar(Base),
    /// An entity, as `module.Name`.
    Entity(String),
}

type Scope = BTreeMap<String, Kind>;

fn kind(file: &File, world: &World, ty: &TypeRef) -> Option<Kind> {
    match &ty.name {
        TypeName::Base(base) => Some(Kind::Scalar(*base)),
        TypeName::Alias(alias) => {
            let entity = world.entity(file, alias).map(|(home, def)| Kind::Entity(format!("{}.{}", home.module.text, def.name.text)));
            entity.or_else(|| world.type_def(file, alias).map(|(_, def)| Kind::Scalar(def.base)))
        }
    }
}

struct Rules<'a> {
    file: &'a File,
    world: &'a World<'a>,
    errors: Vec<Diagnostic>,
}

impl<'a> Rules<'a> {
    fn wrong(&mut self, at: &Name, detail: String) {
        self.errors.push(Diagnostic::new("E0460", detail).at(at.span));
    }

    fn unknown(&mut self, at: &Name, what: &str) {
        self.errors.push(Diagnostic::new("E0201", format!("`{}` is not {what}", at.text)).at(at.span));
    }

    /// Adds a name to the scope; a name used twice is an error.
    fn declare(&mut self, scope: &mut Scope, name: &Name, kind: Option<Kind>) {
        let Some(kind) = kind else { return };
        if scope.insert(name.text.clone(), kind).is_some() {
            self.errors.push(Diagnostic::new("E0202", format!("`{}` is already a name here", name.text)).at(name.span));
        }
    }

    fn capabilities(&mut self, names: &[Name]) -> Vec<String> {
        let mut found = Vec::new();
        for name in names {
            match self.world.capability(self.file, &name.text) {
                Some(id) => found.push(id),
                None => self.unknown(name, "a declared capability"),
            }
        }
        found
    }

    fn entity_of(&self, def: &StoreDef) -> Option<Kind> {
        self.world
            .entity(self.file, &def.entity.text)
            .map(|(home, entity)| Kind::Entity(format!("{}.{}", home.module.text, entity.name.text)))
    }

    fn store(&mut self, def: &StoreDef) {
        if self.entity_of(def).is_none() {
            self.unknown(&def.entity, "a declared entity");
        }
        for param in &def.key {
            if param.secret || !matches!(kind(self.file, self.world, &param.ty), Some(Kind::Scalar(_))) {
                self.wrong(&param.name, format!("the key of a store is made of plain values: `{}` is not one", param.name.text));
            }
        }
        if def.needs.is_empty() {
            let detail = format!("store `{}` says who may open a transaction on it: declare `needs`", def.name.text);
            self.errors.push(Diagnostic::new("E0430", detail).at(def.name.span));
        }
        self.capabilities(&def.needs);
    }

    /// The store a load or a save names, once its key is known to be made of inputs of the right types.
    fn keyed(&mut self, store: &Name, keys: &[Name], inputs: &Scope) -> Option<&'a StoreDef> {
        let Some(def) = self.world.store(self.file, &store.text) else {
            self.unknown(store, "a store of this module");
            return None;
        };
        if keys.len() != def.key.len() {
            self.wrong(store, format!("the key of `{}` has {} part(s); {} given", store.text, def.key.len(), keys.len()));
            return Some(def);
        }
        for (key, param) in keys.iter().zip(&def.key) {
            if inputs.get(&key.text) != kind(self.file, self.world, &param.ty).as_ref() {
                let detail =
                    format!("`{}` is not an input of the type of `{}`, part of the key of `{}`", key.text, param.name.text, store.text);
                self.wrong(key, detail);
            }
        }
        Some(def)
    }

    /// The operation `runs` names, if it is one that can run inside a transaction.
    fn runnable(&mut self, def: &AtomicDef) -> Option<(&'a File, &'a Op)> {
        let [run] = &def.runs[..] else {
            self.wrong(&def.name, format!("atomic operation `{}` runs exactly one operation: write one `runs`", def.name.text));
            return None;
        };
        let Some((home, op)) = self.world.op(self.file, &run.op.text) else {
            self.unknown(&run.op, "an operation");
            return None;
        };
        if op.external || !op.effects.is_empty() || !op.grants.is_empty() {
            let detail = format!("`runs` takes an operation with a body, no effects and no `grants`: `{}` is not one", run.op.text);
            self.wrong(&run.op, detail);
            return None;
        }
        if run.args.len() != op.inputs.len() || run.results.len() != op.outputs.len() {
            let detail = format!("`{}` takes {} argument(s) and returns {} result(s)", run.op.text, op.inputs.len(), op.outputs.len());
            self.wrong(&run.op, detail);
            return None;
        }
        Some((home, op))
    }

    /// Checks the arguments of `runs` and returns what each of its results is.
    fn run(&mut self, def: &AtomicDef, scope: &Scope) -> Scope {
        let mut results = Scope::new();
        let Some((home, op)) = self.runnable(def) else { return results };
        let run = &def.runs[0];
        for (arg, param) in run.args.iter().zip(&op.inputs) {
            if scope.get(&arg.text) != kind(home, self.world, &param.ty).as_ref() {
                self.wrong(arg, format!("`{}` is not of the type of `{}`, an input of `{}`", arg.text, param.name.text, run.op.text));
            }
        }
        for (result, param) in run.results.iter().zip(&op.outputs) {
            if scope.contains_key(&result.text) {
                self.errors.push(Diagnostic::new("E0202", format!("`{}` is already a name here", result.text)).at(result.span));
            }
            // A secret result stays inside: it can be saved as part of an entity, never returned.
            let known = kind(home, self.world, &param.ty).filter(|kind| !(param.secret && matches!(kind, Kind::Scalar(_))));
            self.declare(&mut results, result, known);
        }
        results
    }

    /// Every entity `runs` returns replaces one thing that was loaded, and nothing loaded is replaced twice.
    fn saves(&mut self, def: &AtomicDef, scope: &Scope, results: &Scope) {
        for (index, save) in def.saves.iter().enumerate() {
            if !def.loads.iter().any(|load| load.name.text == save.target.text) {
                self.wrong(&save.target, format!("`{}` is not something this operation loads", save.target.text));
                continue;
            }
            if def.saves[..index].iter().any(|earlier| earlier.target.text == save.target.text) {
                self.wrong(&save.target, format!("`{}` is saved twice", save.target.text));
            }
            if results.get(&save.value.text).is_none_or(|kind| Some(kind) != scope.get(&save.target.text)) {
                let detail = format!("`{}` is not a result of `runs` of the entity `{}` holds", save.value.text, save.target.text);
                self.wrong(&save.value, detail);
            }
        }
        for (name, _) in results.iter().filter(|(_, kind)| matches!(kind, Kind::Entity(_))) {
            let times = def.saves.iter().filter(|save| save.value.text == *name).count();
            if times != 1 && !def.runs.is_empty() {
                let detail =
                    format!("`{name}` is returned by `runs` and saved {times} time(s): what changes is saved once, or not returned");
                self.wrong(&def.runs[0].op, detail);
            }
        }
    }

    /// Something loaded may not be there, and the contract says which error that is.
    fn missing(&mut self, def: &AtomicDef) {
        for load in &def.loads {
            let named = def.missing.iter().filter(|(_, what)| what.text == load.name.text).count();
            if named != 1 {
                let detail = format!("`{0}` may not be there: declare one `error: Name when missing {0}`", load.name.text);
                self.wrong(&load.name, detail);
            }
        }
        let catalog = self.world.catalog();
        for (error, what) in &def.missing {
            if !def.loads.iter().any(|load| load.name.text == what.text) {
                self.wrong(what, format!("`{}` is not something this operation loads", what.text));
            }
            if catalog.as_ref().is_some_and(|catalog| !catalog.contains(error.text.as_str())) {
                let detail = format!("`{}` is not declared in the error catalog", error.text);
                self.errors.push(Diagnostic::new("E0209", detail).at(error.span));
            }
        }
    }

    /// What the operation returns is taken from the scalar results of `runs`.
    fn outputs(&mut self, def: &AtomicDef, results: &Scope) {
        for output in &def.outputs {
            let scalar = kind(self.file, self.world, &output.ty).filter(|kind| matches!(kind, Kind::Scalar(_)));
            if scalar.is_none() || results.get(&output.name.text) != scalar.as_ref() || output.ty.refinement.is_some() {
                let detail = format!("`{}` is not a plain result of `runs` with this type and no `where`", output.name.text);
                self.wrong(&output.name, detail);
            }
        }
    }

    fn atomic(&mut self, def: &AtomicDef) {
        let mut inputs = Scope::new();
        for param in &def.inputs {
            let plain = kind(self.file, self.world, &param.ty).filter(|kind| matches!(kind, Kind::Scalar(_)) && !param.secret);
            if plain.is_none() {
                self.wrong(&param.name, format!("an atomic operation takes plain values: `{}` is not one", param.name.text));
            }
            self.declare(&mut inputs, &param.name, plain);
        }
        let mut scope = inputs.clone();
        let mut stores = Vec::new();
        for load in &def.loads {
            let store = self.keyed(&load.store, &load.keys, &inputs);
            let held = store.and_then(|store| self.entity_of(store));
            stores.extend(store);
            self.declare(&mut scope, &load.name, held);
        }
        let results = self.run(def, &scope);
        self.saves(def, &scope, &results);
        self.missing(def);
        self.outputs(def, &results);
        let held = self.capabilities(&def.needs);
        let run = def.runs.first().and_then(|run| Some((run, self.world.op(self.file, &run.op.text)?)));
        if let Some((run, (home, op))) = run {
            for needed in op.needs.iter().filter_map(|name| self.world.capability(home, &name.text)).filter(|id| !held.contains(id)) {
                let detail = format!("`{}` runs `{}`, which needs `{needed}`; declare `needs: {needed}`", def.name.text, run.op.text);
                self.errors.push(Diagnostic::new("E0430", detail).at(def.name.span));
            }
        }
        for store in stores {
            for needed in store.needs.iter().filter_map(|name| self.world.capability(self.file, &name.text)).filter(|id| !held.contains(id))
            {
                let detail = format!(
                    "`{}` opens a transaction on `{}`, which needs `{needed}`; declare `needs: {needed}`",
                    def.name.text, store.name.text
                );
                self.errors.push(Diagnostic::new("E0430", detail).at(def.name.span));
            }
        }
    }
}

/// Every error in the stores and atomic operations of a file. Names are checked against the whole module.
pub fn check(file: &File, world: &World) -> Vec<Diagnostic> {
    let mut rules = Rules { file, world, errors: Vec::new() };
    let mut seen: Vec<&str> = file.ops.iter().map(|op| op.name.text.as_str()).collect();
    for name in file.stores.iter().map(|store| &store.name).chain(file.atomics.iter().map(|def| &def.name)) {
        if seen.contains(&name.text.as_str()) {
            rules.errors.push(Diagnostic::new("E0202", format!("`{}` is declared twice", name.text)).at(name.span));
        }
        seen.push(&name.text);
    }
    file.stores.iter().for_each(|def| rules.store(def));
    file.atomics.iter().for_each(|def| rules.atomic(def));
    // The same finding can be reached twice: a store named by a load and by a save.
    rules.errors.dedup_by(|a, b| a.detail == b.detail && a.span == b.span);
    rules.errors
}

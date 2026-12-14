//! Stores and atomic operations in the IR: self-contained, like every operation.

use super::*;

/// A collection of entities found by key. The shell keeps it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Store {
    pub id: String,
    pub name: String,
    pub key: Vec<Var>,
    /// The entity it holds, as `module.Name`.
    pub entity: String,
    /// Capabilities a caller must hold to open a transaction on it.
    pub needs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Load {
    pub name: String,
    pub store: String,
    /// One input of the atomic operation per part of the key.
    pub keys: Vec<String>,
    /// The fields of what was loaded, as the variables contracts name.
    pub vars: Vec<Var>,
    /// The error returned when nothing is stored under the key.
    pub missing: String,
}

/// What was loaded under the name `load` is replaced by `value`, under the same key.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Save {
    pub load: String,
    pub value: String,
}

/// The proved operation that does the work, and the names its arguments and results have here.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Run {
    pub op: Operation,
    pub args: Vec<String>,
    pub results: Vec<String>,
}

/// An operation with no body: load, run a proved operation, save, in one transaction.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Atomic {
    pub id: String,
    pub name: String,
    pub inputs: Vec<Var>,
    /// The results of `run` that are returned to the caller.
    pub outputs: Vec<String>,
    pub needs: Vec<String>,
    pub requires: Vec<Clause>,
    pub loads: Vec<Load>,
    pub run: Run,
    pub saves: Vec<Save>,
}

/// The uses of `effect` in one call of the operation: at most `max` and at least `min`, however it ends.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Quota {
    pub effect: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(skip_serializing_if = "is_zero")]
    pub min: u64,
}

fn is_zero(number: &u64) -> bool {
    *number == 0
}

/// One rule on writes left aside on purpose: `several_writes` or `write_before_error`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Excuse {
    pub risk: String,
    pub reason: String,
}

/// The results of one call to an external operation, under the names the contract gives them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Observed {
    /// The external operation, as `module.name`.
    pub op: String,
    /// What it is called with, over the inputs of the operation that observes.
    pub args: Vec<Clause>,
    pub vars: Vec<Var>,
}

pub(super) fn observed(world: &World, file: &ast::File, op_id: &str, op: &ast::Op) -> Vec<Observed> {
    let one = |seen: &ast::Observe| {
        let (home, host) = world.op(file, &seen.op.text)?;
        let vars = seen.names.iter().zip(&host.outputs).map(|(name, param)| scalar(world, home, op_id, param, &name.text)).collect();
        let args = clauses(&format!("{op_id}.observes.{}", host.name.text), &seen.args);
        Some(Observed { op: format!("{}.{}", home.module.text, host.name.text), args, vars })
    };
    op.observes.iter().filter_map(one).collect()
}

pub(super) fn excuses(op: &ast::Op) -> Vec<Excuse> {
    op.non_atomic.iter().map(|excuse| Excuse { risk: excuse.risk.text.clone(), reason: excuse.reason.text.clone() }).collect()
}

/// One entry per effect: the two bounds a contract may give for it, together.
pub(super) fn quotas(op: &ast::Op) -> Vec<Quota> {
    let mut found: Vec<Quota> = Vec::new();
    for def in &op.quotas {
        let at = found.iter().position(|quota| quota.effect == def.effect.text).unwrap_or(found.len());
        if at == found.len() {
            found.push(Quota { effect: def.effect.text.clone(), max: None, min: 0 });
        }
        match def.at_least {
            true => found[at].min = def.bound,
            false => found[at].max = Some(def.bound),
        }
    }
    found
}

fn names(names: &[ast::Name]) -> Vec<String> {
    names.iter().map(|name| name.text.clone()).collect()
}

pub(super) fn stores(world: &World, file: &ast::File) -> Vec<Store> {
    let store = |def: &ast::StoreDef| {
        let id = format!("{}.{}", file.module.text, def.name.text);
        let (home, entity) = world.entity(file, &def.entity.text)?;
        Some(Store {
            key: def.key.iter().map(|param| scalar(world, file, &id, param, &param.name.text)).collect(),
            entity: format!("{}.{}", home.module.text, entity.name.text),
            needs: def.needs.iter().filter_map(|name| world.capability(file, &name.text)).collect(),
            name: def.name.text.clone(),
            id,
        })
    };
    file.stores.iter().filter_map(store).collect()
}

pub(super) fn atomics(world: &World, file: &ast::File) -> Vec<Atomic> {
    let atomic = |def: &ast::AtomicDef| {
        let id = format!("{}.{}", file.module.text, def.name.text);
        let run = def.runs.first()?;
        let (home, op) = world.op(file, &run.op.text)?;
        let missing =
            |load: &ast::LoadDef| def.missing.iter().find(|(_, what)| what.text == load.name.text).map(|(error, _)| error.text.clone());
        let held = |load: &ast::LoadDef| {
            let (home, entity) = world.entity(file, &world.store(file, &load.store.text)?.entity.text)?;
            Some(entity_vars(world, home, entity, &id, &load.name.text))
        };
        let load = |load: &ast::LoadDef| Load {
            vars: held(load).unwrap_or_default(),
            name: load.name.text.clone(),
            store: load.store.text.clone(),
            keys: names(&load.keys),
            missing: missing(load).unwrap_or_default(),
        };
        let save = |save: &ast::SaveDef| Save { load: save.target.text.clone(), value: save.value.text.clone() };
        Some(Atomic {
            inputs: def.inputs.iter().flat_map(|param| vars(world, file, &id, param)).collect(),
            outputs: def.outputs.iter().map(|param| param.name.text.clone()).collect(),
            needs: def.needs.iter().filter_map(|name| world.capability(file, &name.text)).collect(),
            requires: clauses(&format!("{id}.requires"), &def.requires),
            loads: def.loads.iter().map(load).collect(),
            run: Run { op: operation(world, home, op), args: names(&run.args), results: names(&run.results) },
            saves: def.saves.iter().map(save).collect(),
            name: def.name.text.clone(),
            id,
        })
    };
    file.atomics.iter().filter_map(atomic).collect()
}

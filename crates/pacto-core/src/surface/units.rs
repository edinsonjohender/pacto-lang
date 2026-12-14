//! Stores and atomic operations as Rust: a trait the shell implements, and functions Pacto writes whole.

use super::*;
use crate::ir::{Atomic, Load, Store};
use std::collections::BTreeMap;

/// The errors the surface adds: a transaction that could not be committed, and a store that failed.
pub const ABORTED: &str = "Aborted";
pub const UNAVAILABLE: &str = "Unavailable";

const FAILED: &str = ".map_err(|_| Error::Unavailable)?";

fn entity_path(id: &str) -> String {
    format!("crate::proved::{}", id.replace('.', "::"))
}

fn key_params(store: &Store) -> String {
    store.key.iter().map(|var| format!(", {}: {}", var.name, var.ty.name())).collect()
}

/// What the shell provides to a module with stores: transactions, and inside one, each store by key.
pub(super) fn stores_trait(module: &Module) -> String {
    let methods = |store: &Store| {
        let (name, entity, key) = (&store.name, entity_path(&store.entity), key_params(store));
        format!(
            "    /// The entry of `{name}` under this key: `Ok(None)` when there is none, `Err` when the store could not answer.\n    \
             fn load_{name}(&mut self{key}) -> Result<Option<{entity}>, crate::errors::StoreFailure>;\n\
             \x20   /// Puts `value` under this key. Kept only if the transaction commits.\n    \
             fn save_{name}(&mut self{key}, value: {entity}) -> Result<(), crate::errors::StoreFailure>;\n"
        )
    };
    format!(
        "/// What the shell provides to `{0}`: its stores, reached only inside a transaction.\npub trait Stores {{\n    \
         type Transaction<'a>: Transaction\n    where\n        Self: 'a;\n\n    \
         /// Opens a transaction. Dropped without `commit`, it leaves every store as it was.\n    \
         fn begin(&mut self) -> Self::Transaction<'_>;\n}}\n\n\
         /// One transaction on the stores of `{0}`: what is loaded and saved through it happens together or not at all.\n\
         /// Entries of one store are always asked for in the order of their keys, whatever the order of the arguments.\n\
         pub trait Transaction {{\n{1}    /// Keeps everything saved. `Err`: nothing was kept.\n    fn commit(self) -> Result<(), crate::errors::StoreFailure>;\n}}\n",
        module.id,
        module.stores.iter().map(methods).collect::<String>()
    )
}

/// The contract of an atomic operation, as the comment above its function.
fn doc(atomic: &Atomic) -> String {
    let mut lines: Vec<String> = atomic.requires.iter().map(|clause| format!("requires: {}", clause.text)).collect();
    lines.extend(atomic.loads.iter().map(|load| format!("loads: {} = {}({})", load.name, load.store, load.keys.join(", "))));
    lines.push(format!("runs: {}({}) -> ({})", atomic.run.op.id, atomic.run.args.join(", "), atomic.run.results.join(", ")));
    lines.extend(atomic.saves.iter().map(|save| format!("saves: {} = {}", save.load, save.value)));
    lines.extend(atomic.loads.iter().map(|load| format!("error: {} when missing {}", load.missing, load.name)));
    lines.iter().map(|line| format!("/// {line}\n")).collect()
}

/// The checks on the caller: refined inputs and `requires`.
fn refusal(atomic: &Atomic) -> String {
    let read = |name: &str| (name.to_string(), atomic.inputs.iter().any(|var| var.name == name && var.ty == Base::Bool));
    let clauses = atomic.inputs.iter().flat_map(|var| &var.refinements).chain(&atomic.requires);
    let checks: String = clauses.map(|clause| format!("        {},\n", guard::expr(&clause.term, &read))).collect();
    match checks.is_empty() {
        true => String::new(),
        false => format!("    if !guard::holds(&[\n{checks}    ]) {{\n        return Err(Error::{REJECTED});\n    }}\n"),
    }
}

/// The type of each output: the one the operation it runs gives to the result of that name.
fn output_types(atomic: &Atomic) -> Vec<String> {
    let slots = ir::slots(&atomic.run.op.outputs);
    let ty = |name: &String| atomic.run.results.iter().position(|result| result == name).map(|index| slots[index].vars[0].ty.name());
    atomic.outputs.iter().filter_map(ty).collect()
}

/// The loads of an atomic operation, store by store. Stores go by name, so every operation meets them in one order.
fn by_store(atomic: &Atomic) -> BTreeMap<&str, Vec<&Load>> {
    let mut groups: BTreeMap<&str, Vec<&Load>> = BTreeMap::new();
    for load in &atomic.loads {
        groups.entry(&load.store).or_default().push(load);
    }
    groups
}

/// One call per entry of a store, made in the order of the keys: `match index { 0 => .., _ => .. }` inside a loop.
fn in_key_order(store: &str, calls: &[String], keep: &str) -> String {
    let arms: String = calls
        .iter()
        .enumerate()
        .map(|(index, call)| {
            let pattern = if index + 1 == calls.len() { "_".to_string() } else { index.to_string() };
            format!("            {pattern} => {call},\n")
        })
        .collect();
    format!("    for index in order_{store} {{\n        {keep}match index {{\n{arms}        }}\n        {FAILED};\n    }}\n")
}

/// Asks for everything, store by store and key by key, before saying what is missing.
fn loading(atomic: &Atomic) -> String {
    let mut text = String::new();
    for (store, loads) in by_store(atomic) {
        let call = |load: &&Load| format!("transaction.load_{store}({})", load.keys.join(", "));
        if let [only] = &loads[..] {
            text.push_str(&format!("    let {} = {}{FAILED};\n", only.name, call(only)));
            continue;
        }
        let keys: Vec<String> = loads.iter().map(|load| format!("({},)", load.keys.join(", "))).collect();
        let indexes: Vec<String> = (0..loads.len()).map(|index| index.to_string()).collect();
        let count = loads.len();
        let names: Vec<&str> = loads.iter().map(|load| load.name.as_str()).collect();
        text.push_str(&format!(
            "    let mut order_{store}: [usize; {count}] = [{}];\n    order_{store}.sort_by_key(|&index| [{}][index]);\n    let mut found_{store} = [None; {count}];\n",
            indexes.join(", "),
            keys.join(", ")
        ));
        text.push_str(&in_key_order(store, &loads.iter().map(call).collect::<Vec<_>>(), &format!("found_{store}[index] = ")));
        text.push_str(&format!("    let [{}] = found_{store};\n", names.join(", ")));
    }
    for load in &atomic.loads {
        text.push_str(&format!("    let {0} = {0}.ok_or(Error::{1})?;\n", load.name, load.missing));
    }
    text
}

/// Saves in the order the entries were asked for.
fn saving(atomic: &Atomic) -> String {
    let mut text = String::new();
    for (store, loads) in by_store(atomic) {
        let saved = |load: &&Load| atomic.saves.iter().find(|save| save.load == load.name);
        let call = |load: &&Load| match saved(load) {
            Some(save) => format!("transaction.save_{store}({}, {})", load.keys.join(", "), save.value),
            None => "Ok(())".to_string(),
        };
        match loads.iter().filter(|load| saved(load).is_some()).count() {
            0 => {}
            _ if loads.len() == 1 => text.push_str(&format!("    {}{FAILED};\n", call(&loads[0]))),
            _ => text.push_str(&in_key_order(store, &loads.iter().map(call).collect::<Vec<_>>(), "")),
        }
    }
    text
}

/// Load, run, save: every error is returned before the first save.
fn steps(atomic: &Atomic) -> String {
    let run = &atomic.run;
    let used = |name: &String| atomic.outputs.contains(name) || atomic.saves.iter().any(|save| &save.value == name);
    let results: Vec<String> = run.results.iter().map(|name| if used(name) { name.clone() } else { format!("_{name}") }).collect();
    let question = if run.op.errors.is_empty() { "" } else { "?" };
    let ran =
        format!("    let {} = crate::proved::{}({}){question};\n", tuple(&results), run.op.id.replace('.', "::"), run.args.join(", "));
    format!("{}{ran}{}", loading(atomic), saving(atomic))
}

/// An atomic operation: Pacto writes all of it, so nothing in it is left to prove but its contract.
pub(super) fn atomic(atomic: &Atomic) -> String {
    let mut params = vec!["stores: &mut S".to_string()];
    params.extend(atomic.needs.iter().enumerate().map(|(index, id)| format!("_held{index}: &{}", capability_path(id))));
    params.extend(atomic.inputs.iter().map(|var| format!("{}: {}", var.name, var.ty.name())));
    format!(
        "{}pub fn {}<S: proved::Stores>({}) -> Result<{}, Error> {{\n    use proved::Transaction as _;\n{}    let mut transaction = stores.begin();\n{}    \
         transaction.commit().map_err(|_| Error::{ABORTED})?;\n    Ok({})\n}}\n",
        doc(atomic),
        atomic.name,
        params.join(", "),
        tuple(&output_types(atomic)),
        refusal(atomic),
        steps(atomic),
        tuple(&atomic.outputs)
    )
}

/// What the errors module gains when the project has stores.
pub(super) const STORE_FAILURE: &str =
    "\n/// A store could not answer: the connection, the disk, a lock. The contract knows nothing more about it.\n\
#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub struct StoreFailure;\n";

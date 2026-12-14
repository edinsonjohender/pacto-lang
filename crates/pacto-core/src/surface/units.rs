//! Stores and atomic operations as Rust: a trait the shell implements, and functions Pacto writes whole.

use super::*;
use crate::ir::{Atomic, Store};

/// The error the surface adds when a transaction could not be committed.
pub const ABORTED: &str = "Aborted";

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
            "    /// The entry of `{name}` under this key, if there is one.\n    fn load_{name}(&mut self{key}) -> Option<{entity}>;\n\
             \x20   /// Puts `value` under this key. Kept only if the transaction commits.\n    fn save_{name}(&mut self{key}, value: {entity});\n"
        )
    };
    format!(
        "/// What the shell provides to `{0}`: its stores, reached only inside a transaction.\npub trait Stores {{\n    \
         type Transaction<'a>: Transaction\n    where\n        Self: 'a;\n\n    \
         /// Opens a transaction. Dropped without `commit`, it leaves every store as it was.\n    \
         fn begin(&mut self) -> Self::Transaction<'_>;\n}}\n\n\
         /// One transaction on the stores of `{0}`: what is loaded and saved through it happens together or not at all.\n\
         pub trait Transaction {{\n{1}    /// Keeps everything saved. `false`: nothing was kept.\n    fn commit(self) -> bool;\n}}\n",
        module.id,
        module.stores.iter().map(methods).collect::<String>()
    )
}

/// The contract of an atomic operation, as the comment above its function.
fn doc(atomic: &Atomic) -> String {
    let keyed = |store: &str, keys: &[String]| format!("{store}({})", keys.join(", "));
    let mut lines: Vec<String> = atomic.requires.iter().map(|clause| format!("requires: {}", clause.text)).collect();
    lines.extend(atomic.loads.iter().map(|load| format!("loads: {} = {}", load.name, keyed(&load.store, &load.keys))));
    lines.push(format!("runs: {}({}) -> ({})", atomic.run.op.id, atomic.run.args.join(", "), atomic.run.results.join(", ")));
    lines.extend(atomic.saves.iter().map(|save| format!("saves: {} = {}", keyed(&save.store, &save.keys), save.value)));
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

/// Load, run, save, commit: every error is returned before the first save.
fn steps(atomic: &Atomic) -> String {
    let run = &atomic.run;
    let mut text = String::new();
    for load in &atomic.loads {
        text.push_str(&format!(
            "    let {} = transaction.load_{}({}).ok_or(Error::{})?;\n",
            load.name,
            load.store,
            load.keys.join(", "),
            load.missing
        ));
    }
    let used = |name: &String| atomic.outputs.contains(name) || atomic.saves.iter().any(|save| &save.value == name);
    let results: Vec<String> = run.results.iter().map(|name| if used(name) { name.clone() } else { format!("_{name}") }).collect();
    let question = if run.op.errors.is_empty() { "" } else { "?" };
    text.push_str(&format!(
        "    let {} = crate::proved::{}({}){question};\n",
        tuple(&results),
        run.op.id.replace('.', "::"),
        run.args.join(", ")
    ));
    for save in &atomic.saves {
        text.push_str(&format!("    transaction.save_{}({}, {});\n", save.store, save.keys.join(", "), save.value));
    }
    text
}

/// An atomic operation: Pacto writes all of it, so nothing in it is left to prove but its contract.
pub(super) fn atomic(atomic: &Atomic) -> String {
    let mut params = vec!["stores: &mut S".to_string()];
    params.extend(atomic.needs.iter().enumerate().map(|(index, id)| format!("_held{index}: &{}", capability_path(id))));
    params.extend(atomic.inputs.iter().map(|var| format!("{}: {}", var.name, var.ty.name())));
    format!(
        "{}pub fn {}<S: proved::Stores>({}) -> Result<{}, Error> {{\n    use proved::Transaction as _;\n{}    let mut transaction = stores.begin();\n{}    \
         if !transaction.commit() {{\n        return Err(Error::{ABORTED});\n    }}\n    Ok({})\n}}\n",
        doc(atomic),
        atomic.name,
        params.join(", "),
        tuple(&output_types(atomic)),
        refusal(atomic),
        steps(atomic),
        tuple(&atomic.outputs)
    )
}

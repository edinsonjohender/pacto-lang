//! The map of a project: what exists, what it promises and what depends on what. Never an implementation.
//!
//! It is what an agent reads instead of the source tree.

use crate::ir::Operation;
use crate::project::{Project, Unit};
use crate::rustgen;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The state of each operation's implementation, by operation id.
pub type Status = BTreeMap<String, String>;

fn dependents<'a>(project: &'a Project, op: &Operation) -> Vec<&'a str> {
    project.ops().filter(|other| other.uses.iter().any(|used| used.id == op.id)).map(|other| other.id.as_str()).collect()
}

fn status<'a>(status: &'a Status, op: &Operation) -> &'a str {
    status.get(&op.id).map_or("unknown", String::as_str)
}

fn op_json(project: &Project, state: &Status, op: &Operation) -> Value {
    json!({
        "id": op.id,
        "signature": rustgen::signature(op),
        "contract": rustgen::contract(op),
        "uses": op.uses.iter().map(|used| used.id.as_str()).collect::<Vec<_>>(),
        "used_by": dependents(project, op),
        "status": status(state, op),
    })
}

pub fn to_json(name: &str, project: &Project, state: &Status) -> Value {
    let unit = |unit: &Unit| {
        json!({
            "module": unit.module.id,
            "file": unit.path,
            "shared": unit.shared,
            "types": unit.types,
            "entities": unit.module.entities,
            "external": unit.module.externals.iter().map(|op| json!({ "id": op.id, "signature": rustgen::signature(op), "contract": rustgen::contract(op) })).collect::<Vec<_>>(),
            "operations": unit.module.ops.iter().map(|op| op_json(project, state, op)).collect::<Vec<_>>(),
            "stores": unit.module.stores,
            "atomics": unit.module.atomics.iter().map(|atomic| json!({ "id": atomic.id, "runs": atomic.run.op.id, "loads": atomic.loads.iter().map(|load| &load.store).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        })
    };
    json!({ "project": name, "errors": project.errors, "modules": project.units.iter().map(unit).collect::<Vec<_>>() })
}

fn op_text(project: &Project, state: &Status, op: &Operation) -> String {
    let mut text = format!("  {}   [{}]\n", rustgen::signature(op), status(state, op));
    for line in rustgen::contract(op) {
        text.push_str(&format!("      {line}\n"));
    }
    let uses: Vec<&str> = op.uses.iter().map(|used| used.id.as_str()).collect();
    for (label, ids) in [("uses", uses), ("used by", dependents(project, op))] {
        if !ids.is_empty() {
            text.push_str(&format!("      {label}: {}\n", ids.join(", ")));
        }
    }
    text
}

/// The stores of a module and the operations Pacto writes around them.
fn units_text(unit: &crate::project::Unit) -> String {
    let mut text = String::new();
    for store in &unit.module.stores {
        let key: Vec<String> = store.key.iter().map(|var| format!("{}: {}", var.name, var.ty.name())).collect();
        text.push_str(&format!("  store {}({}) -> {}   [needs {}]\n", store.name, key.join(", "), store.entity, store.needs.join(", ")));
    }
    for atomic in &unit.module.atomics {
        let inputs: Vec<String> = atomic.inputs.iter().map(|var| format!("{}: {}", var.name, var.ty.name())).collect();
        text.push_str(&format!(
            "  atomic op {}({})   [written by Pacto]\n      runs: {}\n",
            atomic.name,
            inputs.join(", "),
            atomic.run.op.id
        ));
    }
    text
}

pub fn to_text(name: &str, project: &Project, state: &Status) -> String {
    let mut text = format!("project {name}\n");
    if !project.errors.is_empty() {
        text.push_str(&format!("errors: {}\n", project.errors.join(", ")));
    }
    for unit in &project.units {
        let layer = unit.layer.as_ref().map(|layer| format!("  [layer {layer}]")).unwrap_or_default();
        let shared = if unit.shared { format!("  [shared]{layer}") } else { layer };
        text.push_str(&format!("\nmodule {} ({}){shared}\n", unit.module.id, unit.path));
        for info in &unit.types {
            let refinement = info.refinement.as_ref().map(|text| format!(" where {text}")).unwrap_or_default();
            text.push_str(&format!("  type {} = {}{refinement}\n", info.name, info.base.name()));
        }
        for entity in &unit.module.entities {
            let fields: Vec<String> = entity.fields.iter().map(|field| format!("{}: {}", field.name, field.ty.name())).collect();
            text.push_str(&format!("  entity {} {{ {} }}\n", entity.name, fields.join(", ")));
            for clause in entity.fields.iter().flat_map(|field| &field.refinements).chain(&entity.invariants) {
                text.push_str(&format!("      invariant: {}\n", clause.text));
            }
        }
        for op in &unit.module.externals {
            text.push_str(&format!("  {}   [external: the shell provides it]\n", rustgen::signature(op)));
            for line in rustgen::contract(op) {
                text.push_str(&format!("      {line}\n"));
            }
        }
        for op in &unit.module.ops {
            text.push_str(&op_text(project, state, op));
        }
        text.push_str(&units_text(unit));
    }
    text
}

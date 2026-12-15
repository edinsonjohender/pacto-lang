//! Entities in the IR. An entity is not one value: it is one variable per plain field, at any depth.

use super::*;
use crate::world::Leaf;

/// An invariant, with its field names replaced by what `rename` says.
pub(super) fn invariants(prefix: &str, entity: &ast::EntityDef, rename: &dyn Fn(&str) -> String) -> Vec<Clause> {
    // `task.kind` is a field of this entity through its field `task`.
    let is_field = |name: &str| entity.fields.iter().any(|field| Some(field.name.text.as_str()) == name.split('.').next());
    let place = |name: &str| if is_field(name) { rename(name) } else { name.to_string() };
    let lowered = entity.invariants.iter().enumerate().map(|(i, expr)| {
        let written = clause(format!("{prefix}.invariant.{i}"), expr, "");
        let term = written.term.rename(&place);
        Clause { text: term.text(), term, ..written }
    });
    lowered.collect()
}

/// The variable of one leaf. `named` turns a path of field names into what contracts call it.
pub(super) fn leaf_var(world: &World, leaf: &Leaf, parent: &str, named: &dyn Fn(&str) -> String) -> Var {
    let parent = match leaf.within.last() {
        Some(inner) => format!("{parent}.{}", inner.at),
        None => parent.to_string(),
    };
    scalar(world, leaf.home, &parent, leaf.field, &named(&leaf.path))
}

/// The invariants of the entities held inside, each on the first variable of the entity it speaks of.
pub(super) fn inner_invariants(leaves: &[Leaf], vars: &mut [Var], parent: &str, named: &dyn Fn(&str) -> String) {
    let mut done: Vec<&str> = Vec::new();
    for (index, leaf) in leaves.iter().enumerate() {
        for inner in &leaf.within {
            if done.contains(&inner.at.as_str()) {
                continue;
            }
            done.push(&inner.at);
            let rename = |field: &str| named(&format!("{}.{field}", inner.at));
            vars[index].refinements.extend(invariants(&format!("{parent}.{}", inner.at), inner.entity, &rename));
        }
    }
}

pub(super) fn within(leaf: &Leaf) -> Vec<Nested> {
    leaf.within.iter().map(|inner| Nested { at: inner.at.clone(), entity: inner.id() }).collect()
}

/// A parameter that is an entity: one variable per plain field, named `slot.field`, and the invariants over them.
pub(super) fn entity_vars(world: &World, home: &ast::File, entity: &ast::EntityDef, op_id: &str, slot: &str) -> Vec<Var> {
    let dotted = |field: &str| format!("{slot}.{field}");
    let parent = format!("{op_id}.{slot}");
    let entity_id = format!("{}.{}", home.module.text, entity.name.text);
    let leaves = world.leaves(home, entity);
    let mut vars: Vec<Var> = Vec::new();
    for leaf in &leaves {
        let part = Part { slot: slot.to_string(), entity: entity_id.clone(), field: leaf.path.clone(), within: within(leaf), positions: 0 };
        vars.push(Var { part: Some(part), ..leaf_var(world, leaf, &parent, &dotted) });
    }
    vars[0].refinements.extend(invariants(&parent, entity, &dotted));
    inner_invariants(&leaves, &mut vars, &parent, &dotted);
    vars
}

pub(super) fn entity(world: &World, file: &ast::File, def: &ast::EntityDef) -> Entity {
    let id = format!("{}.{}", file.module.text, def.name.text);
    let plain = |name: &str| name.to_string();
    let leaves = world.leaves(file, def);
    let mut fields: Vec<Var> = Vec::new();
    for leaf in &leaves {
        // A field of the entity itself is a plain variable; one further in says through what it is reached.
        let part = Part { slot: String::new(), entity: id.clone(), field: leaf.path.clone(), within: within(leaf), positions: 0 };
        fields.push(Var { part: (!leaf.within.is_empty()).then_some(part), ..leaf_var(world, leaf, &id, &plain) });
    }
    inner_invariants(&leaves, &mut fields, &id, &plain);
    let invariants = invariants(&id, def, &plain);
    Entity { name: def.name.text.clone(), fields, invariants, id }
}

/// One field of a record as Rust declares it: a plain value, or another record with its own fields.
pub struct Member<'a> {
    pub name: &'a str,
    /// `module.Name` if the field is an entity.
    pub entity: Option<&'a str>,
    pub vars: Vec<&'a Var>,
}

/// The fields of the record that `vars` are the variables of. `depth` is how many records it is inside.
pub fn members<'a>(vars: &[&'a Var], depth: usize) -> Vec<Member<'a>> {
    let mut found: Vec<Member<'a>> = Vec::new();
    for &var in vars {
        let (path, within) = match &var.part {
            Some(part) => (part.field.as_str(), &part.within[..]),
            None => (var.name.as_str(), &[][..]),
        };
        let last = |path: &'a str| path.rsplit('.').next().unwrap_or(path);
        match (within.get(depth), found.last_mut()) {
            (Some(inner), Some(open)) if open.entity.is_some() && open.name == last(&inner.at) => open.vars.push(var),
            (Some(inner), _) => found.push(Member { name: last(&inner.at), entity: Some(&inner.entity), vars: vec![var] }),
            (None, _) => found.push(Member { name: last(path), entity: None, vars: vec![var] }),
        }
    }
    found
}

//! Entities at the surface: fields nothing outside the crate can write, and a constructor that checks.

use super::*;

/// The conditions every value of an entity meets, as run-time checks over `self`.
fn entity_conditions(entity: &Entity) -> Vec<String> {
    let read = |name: &str| (format!("self.{name}"), entity.fields.iter().any(|field| field.name == name && field.ty == Base::Bool));
    let clauses = entity.fields.iter().flat_map(|field| &field.refinements).chain(&entity.invariants);
    clauses.map(|clause| format!("            {},\n", guard::expr(&clause.term, &read))).collect()
}

/// `Debug` for an entity: derived, unless a field is secret; then that field is never printed.
fn entity_debug(entity: &Entity) -> (&'static str, String) {
    if !entity.fields.iter().any(|field| field.secret) {
        return ("Debug, ", String::new());
    }
    // A field that is an entity prints itself, and hides its own secrets.
    let shown = |member: &ir::Member| match member.entity.is_none() && member.vars[0].secret {
        true => format!(".field(\"{}\", &\"[secret]\")", member.name),
        false => format!(".field(\"{0}\", &self.{0})", member.name),
    };
    let fields: String = ir::members(&entity.fields.iter().collect::<Vec<_>>(), 0).iter().map(shown).collect();
    let name = &entity.name;
    let body = format!("f.debug_struct(\"{name}\"){fields}.finish()");
    ("", format!("\nimpl std::fmt::Debug for {name} {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n        {body}\n    }}\n}}\n"))
}

/// An entity: fields nothing outside the crate can write, and a constructor that checks.
pub(super) fn entity_struct(entity: &Entity) -> String {
    let name = &entity.name;
    let doc: String = entity.invariants.iter().map(|clause| format!("/// invariant: {}\n", clause.text)).collect();
    let home = entity.id.split('.').next().unwrap_or_default();
    let vars: Vec<&Var> = entity.fields.iter().collect();
    let members = ir::members(&vars, 0);
    // A field that is an entity is a value of that entity: it was checked when it was built.
    let secret = |member: &ir::Member| member.entity.is_none() && member.vars[0].secret;
    let inside = |member: &ir::Member| member.entity.map_or_else(|| member.vars[0].ty.name(), |inner| rustgen::entity_path(home, inner));
    let outside =
        |member: &ir::Member| member.entity.map_or_else(|| public_type(member.vars[0]), |inner| rustgen::entity_path(home, inner));
    let fields: String = members.iter().map(|member| format!("    pub(crate) {}: {},\n", member.name, inside(member))).collect();
    let params: Vec<String> = members.iter().map(|member| format!("{}: {}", member.name, outside(member))).collect();
    let unwrap = |member: &ir::Member| if secret(member) { format!("{0}: {0}.0", member.name) } else { member.name.to_string() };
    let names: Vec<String> = members.iter().map(unwrap).collect();
    let getter = |member: &ir::Member| {
        let value = if secret(member) { format!("Secret(self.{})", member.name) } else { format!("self.{}", member.name) };
        format!("\n    pub fn {}(&self) -> {} {{\n        {value}\n    }}\n", member.name, outside(member))
    };
    let getters: String = members.iter().map(getter).collect();
    let (derive_debug, debug) = entity_debug(entity);
    format!(
        "{doc}#[derive({derive_debug}Clone, Copy, PartialEq, Eq)]\npub struct {name} {{\n{fields}}}\n\nimpl {name} {{\n    \
         /// The only way to a `{name}` from outside this crate: `None` unless its conditions hold.\n    \
         pub fn new({}) -> Option<Self> {{\n        let value = {name} {{ {} }};\n        value.holds().then_some(value)\n    }}\n\n    \
         fn holds(&self) -> bool {{\n        guard::holds(&[\n{}        ])\n    }}\n{getters}}}\n{debug}",
        params.join(", "),
        names.join(", "),
        entity_conditions(entity).concat()
    )
}

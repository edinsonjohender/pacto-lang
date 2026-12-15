//! The generated crate: proved code behind a public surface that checks every call.
//!
//! `proved::<module>` holds what the verifier accepted, exactly as it was proved, for inputs that meet
//! the contract. `<module>` is what the shell can call: it evaluates the contract's conditions on the
//! inputs and refuses the call if they do not hold, so proved code never runs outside its proof.

use crate::ast::Base;
use crate::guard;
use crate::ir::{self, Entity, Module, Operation, Var};
use crate::rustgen::{self, GENERATED};
use std::collections::BTreeSet;

mod entities;
mod units;

use entities::entity_struct;
pub use units::{ABORTED, UNAVAILABLE};

/// The error the public surface returns for a call outside the contract.
pub const REJECTED: &str = "Rejected";

/// Lets a caller turn the error of one operation into the project-wide one.
fn conversion(op: &Operation) -> String {
    if op.errors.is_empty() {
        return String::new();
    }
    let name = rustgen::error_enum_name(op);
    let arms: String = op.errors.iter().map(|case| format!("            {name}::{0} => Self::{0},\n", case.name)).collect();
    format!("\nimpl From<{name}> for crate::errors::Error {{\n    fn from(error: {name}) -> Self {{\n        match error {{\n{arms}        }}\n    }}\n}}\n")
}

/// The Rust type of a value at the public surface: a secret is wrapped.
fn public_type(var: &Var) -> String {
    if var.secret {
        format!("Secret<{}>", var.ty.name())
    } else {
        var.ty.name()
    }
}

/// How a contract variable of `op` reads in the Rust of a function that has it as a parameter.
fn read<'a>(op: &'a Operation) -> impl Fn(&str) -> (String, bool) + 'a {
    move |name: &str| {
        let var = op.inputs.iter().chain(&op.outputs).find(|var| var.name == name);
        let boolean = var.is_some_and(|var| var.ty == Base::Bool);
        // A variable of a list is its length or what it holds at one position.
        match var.and_then(|var| var.part.as_ref()).filter(|part| part.positions > 0) {
            Some(part) if part.field == "len" => (format!("{}.len()", part.slot), boolean),
            Some(part) => {
                let (position, field) =
                    part.field.split_once('.').map_or((part.field.as_str(), String::new()), |(at, field)| (at, format!(".{field}")));
                (format!("{}[{position}]{field}", part.slot), boolean)
            }
            None => (name.to_string(), boolean),
        }
    }
}

/// Whether nothing but a check at run time says a variable meets its type: a plain parameter, or a
/// plain value held in a list. An entity was checked when it was built, wherever it is.
fn unchecked(var: &Var) -> bool {
    var.part.as_ref().is_none_or(|part| part.positions > 0 && part.within.is_empty() && part.field != "len")
}

/// A run-time check of contract conditions, as the lines of a `guard::holds(&[..])`.
fn conditions<'a>(op: &Operation, clauses: impl Iterator<Item = &'a ir::Clause>) -> String {
    clauses.map(|clause| format!("        {},\n", guard::expr(&clause.term, &read(op)))).collect()
}

/// The signature of an operation as code outside the crate sees it: secrets wrapped, hosts passed in.
fn public_params(op: &Operation, with_names: bool) -> Vec<String> {
    let slot = |slot: &ir::Slot| {
        let ty = match slot.entity {
            Some(_) => rustgen::slot_type(op, slot),
            None => public_type(slot.vars[0]),
        };
        if with_names {
            format!("{}: {ty}", slot.name)
        } else {
            ty
        }
    };
    ir::slots(if with_names { &op.inputs } else { &op.outputs }).iter().map(slot).collect()
}

fn tuple(parts: &[String]) -> String {
    match parts {
        [one] => one.clone(),
        many => format!("({})", many.join(", ")),
    }
}

/// `let pin = pin.0;` for every secret scalar input: inside the crate a secret is a plain value.
fn unwrapped(op: &Operation) -> String {
    let scalar = |slot: &ir::Slot| slot.entity.is_none() && slot.vars[0].secret;
    ir::slots(&op.inputs).iter().filter(|slot| scalar(slot)).map(|slot| format!("    let {0} = {0}.0;\n", slot.name)).collect()
}

/// Names for the outputs of a call, and the same outputs as the public surface returns them.
fn returned(op: &Operation) -> (String, String) {
    let slots = ir::slots(&op.outputs);
    let names: Vec<String> = slots.iter().map(|slot| slot.name.to_string()).collect();
    let wrap = |slot: &ir::Slot| match slot.entity.is_none() && slot.vars[0].secret {
        true => format!("Secret({})", slot.name),
        false => slot.name.to_string(),
    };
    (tuple(&names), tuple(&slots.iter().map(wrap).collect::<Vec<_>>()))
}

fn arguments(op: &Operation) -> String {
    let host = if op.hosts().is_empty() { None } else { Some("host".to_string()) };
    host.into_iter().chain(ir::slots(&op.inputs).iter().map(|slot| slot.name.to_string())).collect::<Vec<_>>().join(", ")
}

/// A capability as Rust names it from anywhere in the crate: `module.Name` → `crate::module::Name`.
fn capability_path(id: &str) -> String {
    format!("crate::{}", id.replace('.', "::"))
}

/// A capability: a value only this crate can make, handed out by the operations that grant it.
fn capability(name: &String) -> String {
    format!(
        "/// Held by a caller that an operation granting `{name}` returned outputs to. Nothing outside this crate can build one.
         #[derive(Debug)]
pub struct {name} {{
    _granted: (),
}}

impl {name} {{
    pub(crate) fn granted() -> Self {{
        {name} {{ _granted: () }}
    }}
}}
"
    )
}

/// The public entry of an operation: refuse a call outside the contract, then run the proved code.
fn entry(op: &Operation) -> String {
    let (generics, mut params) = rustgen::host_params(op);
    // Holding the capability is the check: the parameter is never read.
    params.extend(op.needs.iter().enumerate().map(|(index, id)| format!("_held{index}: &{}", capability_path(id))));
    params.extend(public_params(op, true));
    let granted: Vec<String> = op.grants.iter().map(|id| format!("{}::granted()", capability_path(id))).collect();
    let granted_types: Vec<String> = op.grants.iter().map(|id| capability_path(id)).collect();
    let scalars = op.inputs.iter().filter(|var| unchecked(var)).flat_map(|var| &var.refinements);
    let checks = conditions(op, scalars.chain(&op.requires));
    let refuse = match checks.is_empty() {
        true => String::new(),
        false => format!("    if !guard::holds(&[\n{checks}    ]) {{\n        return Err(Error::{REJECTED});\n    }}\n"),
    };
    let (names, wrapped) = returned(op);
    let with = |outputs: String, extra: &[String]| tuple(&std::iter::once(outputs).chain(extra.iter().cloned()).collect::<Vec<_>>());
    let wrapped = with(wrapped, &granted);
    let question = if op.errors.is_empty() { "" } else { "?" };
    format!(
        "{}pub fn {}{generics}({}) -> Result<{}, Error> {{\n{}{refuse}    let {names} = proved::{}({}){question};\n    Ok({wrapped})\n}}\n",
        rustgen::contract_doc(op),
        op.name,
        params.join(", "),
        with(tuple(&public_params(op, false)), &granted_types),
        unwrapped(op),
        op.name,
        arguments(op)
    )
}

/// What the shell implements for a module with external operations.
fn host_trait(module: &Module) -> String {
    let method = |op: &Operation| {
        let params: Vec<String> = std::iter::once("&mut self".to_string()).chain(public_params(op, true)).collect();
        format!(
            "{}    fn {}({}) -> {};\n",
            indent(&rustgen::contract_doc(op)),
            op.name,
            params.join(", "),
            tuple(&public_params(op, false))
        )
    };
    let methods: Vec<String> = module.externals.iter().map(method).collect();
    format!(
        "/// What the shell provides to `{}`. Every result is checked against the contract written above the method.\npub trait Host {{\n{}}}\n",
        module.id,
        methods.join("\n")
    )
}

fn indent(text: &str) -> String {
    text.lines().map(|line| format!("    {line}\n")).collect()
}

/// How proved code calls an external operation: ask the host, and stop if it breaks its contract.
fn external(op: &Operation) -> String {
    let wrap = |slot: &ir::Slot| match slot.entity.is_none() && slot.vars[0].secret {
        true => format!("Secret({})", slot.name),
        false => slot.name.to_string(),
    };
    let passed: Vec<String> = ir::slots(&op.inputs).iter().map(wrap).collect();
    let slots = ir::slots(&op.outputs);
    let unwrap = |slot: &ir::Slot| slot.entity.is_none() && slot.vars[0].secret;
    let opened: String = slots.iter().filter(|slot| unwrap(slot)).map(|slot| format!("    let {0} = {0}.0;\n", slot.name)).collect();
    let names: Vec<String> = slots.iter().map(|slot| slot.name.to_string()).collect();
    let scalars = op.outputs.iter().filter(|var| unchecked(var)).flat_map(|var| &var.refinements);
    let checks = conditions(op, scalars.chain(&op.ensures));
    let never = conditions(op, op.never.iter());
    let broken = format!("the host broke the contract of `{}`", op.id);
    let mut check = String::new();
    if !checks.is_empty() {
        check.push_str(&format!("    assert!(guard::holds(&[\n{checks}    ]), \"{broken}\");\n"));
    }
    if !never.is_empty() {
        check.push_str(&format!("    assert!(guard::none(&[\n{never}    ]), \"{broken}\");\n"));
    }
    format!(
        "{}{} {{\n    let {} = host.{}({});\n{opened}{check}    {}\n}}\n",
        rustgen::contract_doc(op),
        rustgen::signature(op),
        tuple(&names),
        op.name,
        passed.join(", "),
        tuple(&names)
    )
}

/// The modules the code of `module` names: the ones it calls into, and the homes of the entities it handles.
fn named_modules(module: &Module) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    for op in module.ops.iter().chain(&module.externals) {
        named.extend(op.uses.iter().map(|used| used.module().to_string()));
        named.extend(op.hosts());
        named.extend(rustgen::mentioned(op).into_keys());
    }
    named.remove(&module.id);
    named
}

fn imports(module: &Module, from: &str) -> String {
    let mut lines = vec!["use crate::guard;".to_string(), "use crate::secret::Secret;".to_string()];
    lines.extend(named_modules(module).iter().map(|name| format!("use crate::{from}{name};")));
    lines.iter().map(|line| format!("#[allow(unused_imports)]\n{line}\n")).collect()
}

/// `proved::<module>`: the entities, the host, and each operation with the body that was accepted.
pub fn proved_module(module: &Module, bodies: &[String]) -> String {
    let function = |(op, body): (&Operation, &String)| format!("{}{}", rustgen::function(op, body), conversion(op));
    let mut items: Vec<String> = module.entities.iter().map(entity_struct).collect();
    let listed = |list: &ir::List| rustgen::list_struct(&list.name, &rustgen::entity_path(&module.id, &list.element), list.max);
    items.extend(module.lists.iter().map(listed));
    items.extend(module.capabilities.iter().map(capability));
    if !module.externals.is_empty() {
        items.push(host_trait(module));
        items.extend(module.externals.iter().map(external));
    }
    if !module.stores.is_empty() {
        items.push(units::stores_trait(module));
    }
    items.extend(module.ops.iter().zip(bodies).map(function));
    format!("{GENERATED}\n{}\n{}", imports(module, "proved::"), items.join("\n"))
}

/// `<module>`: what the shell can name. Types are the proved ones; operations are checked entries.
pub fn public_module(module: &Module) -> String {
    let mut exported: Vec<String> = module.entities.iter().map(|entity| entity.name.clone()).collect();
    exported.extend(module.lists.iter().map(|list| list.name.clone()));
    exported.extend(module.capabilities.iter().cloned());
    exported.extend(module.ops.iter().filter(|op| !op.errors.is_empty()).map(rustgen::error_enum_name));
    if !module.externals.is_empty() {
        exported.push("Host".to_string());
    }
    if !module.stores.is_empty() {
        exported.extend(["Stores".to_string(), "Transaction".to_string()]);
    }
    let reexport = match exported.is_empty() {
        true => String::new(),
        false => format!("pub use crate::proved::{}::{{{}}};\n", module.id, exported.join(", ")),
    };
    let entries: Vec<String> = module.ops.iter().map(entry).chain(module.atomics.iter().map(units::atomic)).collect();
    format!(
        "{GENERATED}//! The public surface of `{0}`: every call is checked against the contract before proved code runs.\n\n\
         #[allow(unused_imports)]\nuse crate::errors::Error;\n{1}#[allow(unused_imports)]\nuse crate::proved::{0} as proved;\n{reexport}\n{2}",
        module.id,
        imports(module, ""),
        entries.join("\n")
    )
}

/// The single list of errors of a project, with a stable code for each, and the one the surface adds.
pub fn errors_module(catalog: &[String], transactions: bool) -> String {
    format!("{}{}", errors_enum(catalog, transactions), if transactions { units::STORE_FAILURE } else { "" })
}

fn errors_enum(catalog: &[String], transactions: bool) -> String {
    let mut names: Vec<&str> = catalog.iter().map(String::as_str).collect();
    let added = [REJECTED].into_iter().chain([ABORTED, UNAVAILABLE].into_iter().filter(|_| transactions));
    names.extend(added.filter(|name| !catalog.iter().any(|known| known == name)));
    let doc = |name: &str| match name {
        REJECTED => "    /// The call does not meet what the contract requires of the caller. No proved code ran.\n",
        ABORTED => "    /// The transaction could not be committed. Nothing was saved.\n",
        UNAVAILABLE => "    /// A store failed while the transaction was open. It was not committed.\n",
        _ => "",
    };
    let arms: String = names.iter().map(|name| format!("            Error::{name} => \"{name}\",\n")).collect();
    format!(
        "{GENERATED}\n/// Every error an operation of this project can return.\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\npub enum Error {{\n{}}}\n\n\
         impl Error {{\n    /// A stable identifier: safe to log, to store and to send to a caller.\n    pub const fn code(self) -> &'static str {{\n        match self {{\n{arms}        }}\n    }}\n}}\n\n\
         impl std::fmt::Display for Error {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n        f.write_str(self.code())\n    }}\n}}\n\n\
         impl std::error::Error for Error {{}}\n",
        names.iter().map(|name| format!("{}    {name},\n", doc(name))).collect::<String>()
    )
}

/// A value that must not be printed, logged or sent. Inside the generated crate it is a plain value,
/// and the verifier proves it does not influence anything public.
pub const SECRET: &str = "\
// Generated by Pacto. Do not edit: it is regenerated from the contracts.
//! A value the contracts mark `secret`.

/// Wraps a secret on its way in and out of the generated crate. It has no `Display`, and `Debug`
/// prints a placeholder. Hand-written code reads it only through [`Secret::expose`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Secret<T>(pub(crate) T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Secret(value)
    }

    /// The only way to the value outside the generated crate. Search for this name to audit every use.
    pub fn expose(self) -> T {
        self.0
    }
}

impl<T> std::fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(\"[secret]\")
    }
}
";

/// `proved.rs`: the modules the surface stands in front of.
pub fn proved_root(modules: &[String]) -> String {
    let declared: String = modules.iter().map(|name| format!("pub(crate) mod {name};\n")).collect();
    format!("{GENERATED}//! What the verifier accepted. Nothing outside this crate can call into it.\n\n{declared}")
}

/// The root of a generated crate.
pub fn crate_root(modules: &[String]) -> String {
    let declared: String = modules.iter().map(|name| format!("pub mod {name};\n")).collect();
    format!(
        "{GENERATED}#![forbid(unsafe_code)]\n// Loop annotations are doc comments the compiler has no use for.\n\
         #![allow(unused_parens, unused_doc_comments)]\n\npub mod errors;\npub mod secret;\n{declared}\nmod guard;\nmod proved;\n"
    )
}

//! Intermediate representation: what the verifier and the AI read.
//!
//! Every operation is self-contained (type aliases are already resolved) and every
//! node has a stable identifier that does not depend on its position in the file.

use crate::ast::{self, Base, BinOp, ExprKind, UnOp};
use crate::diag::Span;
use crate::world::World;
use serde::Serialize;

mod units;
pub use units::{Atomic, Excuse, Load, Observed, Quota, Run, Save, Store};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Module {
    pub id: String,
    /// The entities the module declares. Absent from the serialized form when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<Entity>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// Operations with a contract and no implementation here: the shell supplies them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub externals: Vec<Operation>,
    pub ops: Vec<Operation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stores: Vec<Store>,
    /// Operations with no body: Pacto writes them whole, around one proved operation.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub atomics: Vec<Atomic>,
}

fn is_false(flag: &bool) -> bool {
    !flag
}

/// A record type: its fields, with the conditions of their types, and its invariants over the field names.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub fields: Vec<Var>,
    pub invariants: Vec<Clause>,
}

/// Says that a variable is one field of a parameter that is an entity.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    /// The parameter, as the signature names it.
    pub slot: String,
    /// The entity, as `module.Name`.
    pub entity: String,
    pub field: String,
}

/// One parameter of the Rust signature: a scalar, or an entity whose fields are separate variables.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot<'a> {
    pub name: &'a str,
    /// `module.Name` if the parameter is an entity.
    pub entity: Option<&'a str>,
    pub vars: Vec<&'a Var>,
}

/// Groups the variables of an operation into the parameters of its signature.
pub fn slots(vars: &[Var]) -> Vec<Slot<'_>> {
    let mut slots: Vec<Slot> = Vec::new();
    for var in vars {
        match (&var.part, slots.last_mut()) {
            (Some(part), Some(last)) if last.entity.is_some() && last.name == part.slot => last.vars.push(var),
            (Some(part), _) => slots.push(Slot { name: &part.slot, entity: Some(&part.entity), vars: vec![var] }),
            (None, _) => slots.push(Slot { name: &var.name, entity: None, vars: vec![var] }),
        }
    }
    slots
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Operation {
    pub id: String,
    pub name: String,
    pub inputs: Vec<Var>,
    pub outputs: Vec<Var>,
    /// The operations this one may call, with their whole contract: an operation is
    /// understood, and hashed, without reading the rest of the module.
    pub uses: Vec<Operation>,
    #[serde(skip_serializing_if = "is_false")]
    pub external: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
    /// May write to storage, itself or through what it uses.
    #[serde(skip_serializing_if = "is_false")]
    pub writes: bool,
    /// What the outside answered, named by the contract.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub observes: Vec<Observed>,
    /// The rules on writes the contract leaves aside, each with its reason.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub non_atomic: Vec<Excuse>,
    /// What may be learned about the secret inputs from the public outputs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reveals: Vec<Clause>,
    /// Capabilities as `module.Name`: what a caller must hold, and what a successful call hands out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quotas: Vec<Quota>,
    pub requires: Vec<Clause>,
    pub ensures: Vec<Clause>,
    pub never: Vec<Clause>,
    pub errors: Vec<ErrorCase>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Var {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Base,
    /// Conditions of the refined type, with `value` already replaced by the name.
    /// The first field of an entity also carries the entity's invariants.
    pub refinements: Vec<Clause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<Part>,
    /// Must not influence anything public.
    #[serde(skip_serializing_if = "is_false")]
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Clause {
    pub id: String,
    /// Canonical text form.
    pub text: String,
    pub term: Term,
    /// Not serialized: the IR must not change when a clause moves within the file.
    #[serde(skip)]
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorCase {
    pub id: String,
    pub name: String,
    pub when: Clause,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Term {
    Int(u64),
    Bool(bool),
    Var(String),
    Un { op: UnOp, arg: Box<Term> },
    Bin { op: BinOp, lhs: Box<Term>, rhs: Box<Term> },
}

impl Operation {
    /// The module that declares the operation.
    pub fn module(&self) -> &str {
        self.id.split_once('.').map_or("", |(module, _)| module)
    }

    /// Every clause of the operation, wherever it is declared.
    /// The modules whose external operations this one reaches: the hosts it needs to run.
    pub fn hosts(&self) -> std::collections::BTreeSet<String> {
        if self.external {
            return [self.module().to_string()].into();
        }
        self.uses.iter().flat_map(Operation::hosts).collect()
    }

    pub fn handles_secrets(&self) -> bool {
        // Its own secret inputs, or a secret that something it calls hands back.
        let returned = |used: &Operation| used.outputs.iter().any(|var| var.secret);
        self.inputs.iter().any(|var| var.secret) || self.uses.iter().any(returned)
    }

    pub fn clauses(&self) -> impl Iterator<Item = &Clause> {
        let refinements = self.inputs.iter().chain(&self.outputs).flat_map(|var| &var.refinements);
        let errors = self.errors.iter().map(|case| &case.when);
        refinements.chain(&self.requires).chain(&self.ensures).chain(&self.never).chain(errors)
    }
}

impl Term {
    /// The same term with every variable renamed.
    pub fn rename(&self, to: &dyn Fn(&str) -> String) -> Term {
        match self {
            Term::Var(name) => Term::Var(to(name)),
            Term::Un { op, arg } => Term::Un { op: *op, arg: Box::new(arg.rename(to)) },
            Term::Bin { op, lhs, rhs } => Term::bin(*op, lhs.rename(to), rhs.rename(to)),
            constant => constant.clone(),
        }
    }

    pub fn bin(op: BinOp, lhs: Term, rhs: Term) -> Term {
        Term::Bin { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }
    }

    /// Precedence level: the higher, the tighter.
    fn level(&self) -> u8 {
        match self {
            Term::Bin { op, .. } => match op {
                BinOp::Implies => 0,
                BinOp::Or => 1,
                BinOp::And => 2,
                BinOp::Add | BinOp::Sub => 4,
                BinOp::Mul | BinOp::Div | BinOp::Rem => 5,
                _ => 3,
            },
            Term::Un { .. } => 6,
            _ => 7,
        }
    }

    fn text_at(&self, min_level: u8) -> String {
        let text = self.text();
        if self.level() < min_level {
            format!("({text})")
        } else {
            text
        }
    }

    /// Canonical text form, with minimal parentheses.
    pub fn text(&self) -> String {
        match self {
            Term::Int(value) => value.to_string(),
            Term::Bool(true) => "true".to_string(),
            Term::Bool(false) => "false".to_string(),
            Term::Var(name) => name.clone(),
            Term::Un { op, arg } => {
                let symbol = if *op == UnOp::Not { "!" } else { "-" };
                format!("{symbol}{}", arg.text_at(6))
            }
            Term::Bin { op, lhs, rhs } => {
                let level = self.level();
                // `==>` is right-associative; comparisons do not associate; the rest associate left.
                let (left, right) = match level {
                    0 => (1, 0),
                    3 => (4, 4),
                    _ => (level, level + 1),
                };
                format!("{} {} {}", lhs.text_at(left), op.symbol(), rhs.text_at(right))
            }
        }
    }
}

/// Converts an expression; `subject` is the name that replaces `value`.
fn term(expr: &ast::Expr, subject: &str) -> Term {
    match &expr.kind {
        ExprKind::Int(v) => Term::Int(*v),
        ExprKind::Bool(v) => Term::Bool(*v),
        ExprKind::Value => Term::Var(subject.to_string()),
        ExprKind::Var(name) => Term::Var(name.clone()),
        ExprKind::Unary(op, arg) => Term::Un { op: *op, arg: Box::new(term(arg, subject)) },
        ExprKind::Binary(op, lhs, rhs) => Term::bin(*op, term(lhs, subject), term(rhs, subject)),
        ExprKind::Decimal { .. } | ExprKind::Truncate(..) => unreachable!("`scale::resolve` leaves integers only"),
    }
}

fn clause(id: String, expr: &ast::Expr, subject: &str) -> Clause {
    let term = term(expr, subject);
    Clause { id, text: term.text(), term, span: expr.span }
}

fn clauses(prefix: &str, exprs: &[ast::Expr]) -> Vec<Clause> {
    exprs.iter().enumerate().map(|(i, expr)| clause(format!("{prefix}.{i}"), expr, "")).collect()
}

/// The canonical text of a refinement, with `value` as its subject.
pub fn refinement_text(expr: &ast::Expr) -> String {
    term(expr, "value").text()
}

/// A scalar variable. `name` is what contracts call it; its id hangs from `parent`.
fn scalar(world: &World, file: &ast::File, parent: &str, param: &ast::Param, name: &str) -> Var {
    let id = format!("{parent}.{}", param.name.text);
    let alias = match &param.ty.name {
        ast::TypeName::Alias(alias) => world.type_def(file, alias).map(|(_, def)| def),
        ast::TypeName::Base(_) => None,
    };
    let ty = match (&param.ty.name, alias) {
        (ast::TypeName::Base(base), _) => *base,
        (_, Some(def)) => def.base,
        (_, None) => unreachable!("the checker rejects undeclared types"),
    };
    let conditions = alias.and_then(|def| def.refinement.as_ref()).into_iter().chain(&param.ty.refinement);
    let refinements = conditions.enumerate().map(|(i, expr)| clause(format!("{id}.where.{i}"), expr, name)).collect();
    Var { id, name: name.to_string(), ty, refinements, part: None, secret: param.secret }
}

/// An invariant, with its field names replaced by what `rename` says.
fn invariants(prefix: &str, entity: &ast::EntityDef, rename: &dyn Fn(&str) -> String) -> Vec<Clause> {
    let is_field = |name: &str| entity.fields.iter().any(|field| field.name.text == name);
    let place = |name: &str| if is_field(name) { rename(name) } else { name.to_string() };
    let lowered = entity.invariants.iter().enumerate().map(|(i, expr)| {
        let written = clause(format!("{prefix}.invariant.{i}"), expr, "");
        let term = written.term.rename(&place);
        Clause { text: term.text(), term, ..written }
    });
    lowered.collect()
}

/// A parameter that is an entity: one variable per field, named `slot.field`, and the invariants over them.
fn entity_vars(world: &World, home: &ast::File, entity: &ast::EntityDef, op_id: &str, slot: &str) -> Vec<Var> {
    let dotted = |field: &str| format!("{slot}.{field}");
    let parent = format!("{op_id}.{slot}");
    let entity_id = format!("{}.{}", home.module.text, entity.name.text);
    let mut vars: Vec<Var> = Vec::new();
    for field in &entity.fields {
        let part = Part { slot: slot.to_string(), entity: entity_id.clone(), field: field.name.text.clone() };
        vars.push(Var { part: Some(part), ..scalar(world, home, &parent, field, &dotted(&field.name.text)) });
    }
    vars[0].refinements.extend(invariants(&parent, entity, &dotted));
    vars
}

/// The variables a parameter stands for: itself, or the fields of its entity.
fn vars(world: &World, file: &ast::File, op_id: &str, param: &ast::Param) -> Vec<Var> {
    let entity = match &param.ty.name {
        ast::TypeName::Alias(alias) => world.entity(file, alias),
        ast::TypeName::Base(_) => None,
    };
    match entity {
        Some((home, entity)) => entity_vars(world, home, entity, op_id, &param.name.text),
        None => vec![scalar(world, file, op_id, param, &param.name.text)],
    }
}

fn entity(world: &World, file: &ast::File, def: &ast::EntityDef) -> Entity {
    let id = format!("{}.{}", file.module.text, def.name.text);
    let fields = def.fields.iter().map(|field| scalar(world, file, &id, field, &field.name.text)).collect();
    let invariants = invariants(&id, def, &|name| name.to_string());
    Entity { name: def.name.text.clone(), fields, invariants, id }
}

/// The checker guarantees every used operation exists and that there are no cycles.
fn used(world: &World, file: &ast::File, op: &ast::Op) -> Vec<Operation> {
    let found = op.uses.iter().filter_map(|name| world.op(file, &name.text));
    found.map(|(home, other)| operation(world, home, other)).collect()
}

fn operation(world: &World, file: &ast::File, op: &ast::Op) -> Operation {
    let id = format!("{}.{}", file.module.text, op.name.text);
    let errors = op
        .errors
        .iter()
        .map(|case| {
            let error_id = format!("{id}.error.{}", case.name.text);
            ErrorCase { when: clause(error_id.clone(), &case.when, ""), id: error_id, name: case.name.text.clone() }
        })
        .collect();
    Operation {
        name: op.name.text.clone(),
        inputs: op.inputs.iter().flat_map(|p| vars(world, file, &id, p)).collect(),
        outputs: op.outputs.iter().flat_map(|p| vars(world, file, &id, p)).collect(),
        uses: used(world, file, op),
        external: op.external,
        effects: op.effects.iter().map(|effect| effect.text.clone()).collect(),
        writes: world.writes(file, op),
        non_atomic: units::excuses(op),
        observes: units::observed(world, file, &id, op),
        reveals: clauses(&format!("{id}.reveals"), &op.reveals),
        needs: op.needs.iter().filter_map(|name| world.capability(file, &name.text)).collect(),
        grants: op.grants.iter().filter_map(|name| world.capability(file, &name.text)).collect(),
        quotas: units::quotas(op),
        requires: clauses(&format!("{id}.requires"), &op.requires),
        ensures: clauses(&format!("{id}.ensures"), &op.ensures),
        never: clauses(&format!("{id}.never"), &op.never),
        errors,
        id,
    }
}

/// A lone contract expression, such as a loop invariant written by the generator.
pub fn parse_term(src: &str) -> Result<Term, crate::diag::Diagnostic> {
    crate::parser::parse_expr(src).map(|expr| term(&expr, ""))
}

/// Lowers an already checked file to the IR.
pub fn lower(file: &ast::File) -> Module {
    lower_in(file, &World::single(file))
}

/// Lowers an already checked file of a project: aliases and dependencies may come from other modules.
pub fn lower_in(file: &ast::File, world: &World) -> Module {
    let lowered = |external: bool| file.ops.iter().filter(move |op| op.external == external).map(|op| operation(world, file, op)).collect();
    let entities = file.entities.iter().map(|def| entity(world, file, def)).collect();
    let capabilities = file.capabilities.iter().map(|name| name.text.clone()).collect();
    let (stores, atomics) = (units::stores(world, file), units::atomics(world, file));
    Module { id: file.module.text.clone(), entities, capabilities, externals: lowered(true), ops: lowered(false), stores, atomics }
}

//! Intermediate representation: what the verifier and the AI read.
//!
//! Every operation is self-contained (type aliases are already resolved) and every
//! node has a stable identifier that does not depend on its position in the file.

use crate::ast::{self, Base, BinOp, ExprKind, UnOp};
use crate::diag::Span;
use crate::world::World;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Module {
    pub id: String,
    pub ops: Vec<Operation>,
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
    pub refinements: Vec<Clause>,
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

fn var(world: &World, file: &ast::File, op_id: &str, param: &ast::Param) -> Var {
    let name = &param.name.text;
    let id = format!("{op_id}.{name}");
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
    Var { id, name: name.clone(), ty, refinements }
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
        inputs: op.inputs.iter().map(|p| var(world, file, &id, p)).collect(),
        outputs: op.outputs.iter().map(|p| var(world, file, &id, p)).collect(),
        uses: used(world, file, op),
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
    let ops = file.ops.iter().map(|op| operation(world, file, op)).collect();
    Module { id: file.module.text.clone(), ops }
}

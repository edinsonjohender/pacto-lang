//! Intermediate representation: what the verifier and the AI read.
//!
//! Every operation is self-contained (type aliases are already resolved) and every
//! node has a stable identifier that does not depend on its position in the file.

use crate::ast::{self, Base, BinOp, ExprKind, UnOp};
use crate::diag::Span;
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
    /// Every clause of the operation, wherever it is declared.
    pub fn clauses(&self) -> impl Iterator<Item = &Clause> {
        let refinements = self.inputs.iter().chain(&self.outputs).flat_map(|var| &var.refinements);
        let errors = self.errors.iter().map(|case| &case.when);
        refinements.chain(&self.requires).chain(&self.ensures).chain(&self.never).chain(errors)
    }
}

impl Term {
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

fn var(file: &ast::File, op_id: &str, param: &ast::Param) -> Var {
    let name = &param.name.text;
    let id = format!("{op_id}.{name}");
    let alias = match &param.ty.name {
        ast::TypeName::Alias(alias) => file.types.iter().find(|def| def.name.text == *alias),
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
fn used(file: &ast::File, module_id: &str, op: &ast::Op) -> Vec<Operation> {
    let find = |name: &ast::Name| file.ops.iter().find(|other| other.name.text == name.text);
    op.uses.iter().filter_map(find).map(|other| operation(file, module_id, other)).collect()
}

fn operation(file: &ast::File, module_id: &str, op: &ast::Op) -> Operation {
    let id = format!("{module_id}.{}", op.name.text);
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
        inputs: op.inputs.iter().map(|p| var(file, &id, p)).collect(),
        outputs: op.outputs.iter().map(|p| var(file, &id, p)).collect(),
        uses: used(file, module_id, op),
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
    let id = file.module.text.clone();
    let ops = file.ops.iter().map(|op| operation(file, &id, op)).collect();
    Module { id, ops }
}

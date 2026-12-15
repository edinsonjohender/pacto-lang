//! Generated Rust body → paths and checks, by symbolic execution of a loop-free subset.
//!
//! Anything outside the subset is rejected, so nothing reaches the solver unmodelled.

use crate::ast::{Base, BinOp, IntType, UnOp};
use crate::diag::Diagnostic;
use crate::ir::{self, Operation, Term};
use crate::rustgen::{self, error_enum_name};
use crate::smt;
use crate::verify::{self, Body, Check, Outcome, Path};
use quote::ToTokens;
use syn::visit::Visit;
use syn::{Expr, Stmt};

mod asserts;
mod calls;
mod expr;
mod lists;
mod loops;
mod records;
mod words;

use calls::bind_pattern;
use expr::{fit, is_compound, unify};
use records::{bind_record, scalar, single, Fields};

type Res<T> = Result<T, Diagnostic>;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ty {
    Int(IntType),
    /// A machine word, in a wrapping operation: a bit-vector of the width of its type.
    Word(IntType),
    Bool,
    /// Integer literal whose type is not fixed yet.
    Literal(i128),
    /// What a list of at most so many holds, at every position at once: an array, in the proof.
    Ints(IntType, u32),
    Bools(u32),
}

#[derive(Debug, Clone)]
struct Value {
    smt: String,
    ty: Ty,
}

#[derive(Clone)]
struct State {
    /// Variables in scope, innermost last.
    env: Vec<(String, Value)>,
    /// Conditions under which execution reaches this point.
    alive: Vec<String>,
}

struct Exec<'a> {
    op: &'a Operation,
    body: Body,
    /// Calls seen so far; numbers the symbols that stand for their results.
    calls: usize,
    /// How many loops enclose what is being executed.
    loops: usize,
}

fn show(tokens: &impl ToTokens) -> String {
    tokens.to_token_stream().to_string()
}

fn outside(what: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new("E0802", what.to_string())
}

fn forbidden(what: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new("E0801", what.to_string())
}

fn ty_of(base: Base) -> Ty {
    match base {
        Base::Bool => Ty::Bool,
        Base::Int(int) => Ty::Int(int),
    }
}

/// The type of what a list holds at one position, and how many positions the list has at most.
fn element(ty: Ty) -> Option<(Ty, u32)> {
    match ty {
        Ty::Ints(int, most) => Some((Ty::Int(int), most)),
        Ty::Bools(most) => Some((Ty::Bool, most)),
        _ => None,
    }
}

fn sort_of(ty: Ty) -> smt::Sort {
    match ty {
        Ty::Bool => smt::Sort::Bool,
        Ty::Word(int) => smt::Sort::Bits(int.bits),
        Ty::Ints(int, _) => smt::Sort::Ints(int),
        Ty::Bools(_) => smt::Sort::Bools,
        Ty::Int(_) | Ty::Literal(_) => smt::Sort::Int,
    }
}

/// What the type of a value says of it, whatever it is.
fn typed(value: &Value) -> Option<String> {
    match value.ty {
        Ty::Int(int) => Some(in_range(&value.smt, int)),
        Ty::Ints(int, _) => Some(verify::every_in_range(&value.smt, int)),
        _ => None,
    }
}

/// The type of a variable of a signature: a word if its operation is proved over words.
fn var_ty(var: &ir::Var) -> Ty {
    let most = var.part.as_ref().map_or(0, |part| part.positions);
    match var.ty {
        Base::Bool if var.many() => Ty::Bools(most),
        Base::Int(int) if var.many() => Ty::Ints(int, most),
        Base::Int(int) if var.word => Ty::Word(int),
        base => ty_of(base),
    }
}

fn ty_name(ty: Ty) -> String {
    match ty {
        Ty::Int(int) | Ty::Word(int) => Base::Int(int).name(),
        Ty::Bool => "bool".to_string(),
        Ty::Literal(_) => "integer literal".to_string(),
        Ty::Ints(..) | Ty::Bools(_) => "a list".to_string(),
    }
}

/// A type written in the body. In a wrapping operation (`words`) every integer is a word, and none is signed.
fn parse_ty(text: &str, words: bool) -> Res<Ty> {
    // A position or a length: 64 bits, as far as the proof goes; rustc keeps it apart from `u64`.
    let size = (text == "usize").then_some(Ty::Int(IntType { bits: 64, signed: false }));
    let wide = size.or_else(|| IntType::WIDE.into_iter().find(|int| Base::Int(*int).name() == text).map(Ty::Int));
    match wide.or_else(|| Base::parse(text).map(ty_of)).ok_or_else(|| outside(format!("type `{text}` is not supported")))? {
        Ty::Int(int) if words && int.signed => Err(outside(format!("`{text}`: a wrapping operation works on unsigned words"))),
        Ty::Int(int) if words => Ok(Ty::Word(int)),
        other => Ok(other),
    }
}

fn in_range(expr: &str, int: IntType) -> String {
    format!("(and (>= {expr} {}) (<= {expr} {}))", smt::int(int.min()), int.max())
}

fn ite(cond: &str, then: &str, otherwise: &str) -> String {
    if then == otherwise {
        then.to_string()
    } else {
        format!("(ite {cond} {then} {otherwise})")
    }
}

pub fn parse(source: &str) -> Res<syn::Block> {
    syn::parse_str(&format!("{{\n{source}\n}}")).map_err(|e| outside(format!("the body is not valid Rust: {e}")))
}

/// Translates a body into what the verifier needs to prove it against `op`.
pub fn translate(op: &Operation, block: &syn::Block) -> Res<Body> {
    let env = op.inputs.iter().map(|var| (var.name.clone(), Value { smt: smt::name(&var.name), ty: var_ty(var) }));
    let mut state = State { env: env.collect(), alive: Vec::new() };
    let mut exec = Exec { op, body: Body::default(), calls: 0, loops: 0 };
    exec.block(block, &mut state, true)?;
    Ok(exec.body)
}

/// The value of a two-way choice; a side that returned early contributes none.
fn join(cond: &str, then: Option<Fields>, otherwise: Option<Fields>) -> Res<Option<Fields>> {
    let (Some(then), Some(otherwise)) = (&then, &otherwise) else { return Ok(then.or(otherwise)) };
    let mut joined = Fields::new();
    for (name, then) in then {
        let other = otherwise.iter().find(|(known, _)| known == name);
        let (_, other) = other.ok_or_else(|| outside("branches with values of different kinds"))?;
        let (then, other) = unify(then, other, "branches")?;
        joined.push((name.clone(), Value { smt: ite(cond, &then.smt, &other.smt), ty: then.ty }));
    }
    if joined.len() != otherwise.len() {
        return Err(outside("branches with values of different kinds"));
    }
    Ok(Some(joined))
}

/// Joins the two sides of an `if`: variables that differ become `ite`, and so does liveness.
fn merge(state: &mut State, cond: &str, then: &State, otherwise: &State) {
    for (index, (_, value)) in state.env.iter_mut().enumerate() {
        value.smt = ite(cond, &then.env[index].1.smt, &otherwise.env[index].1.smt);
    }
    let base = state.alive.len();
    if then.alive.len() > base + 1 || otherwise.alive.len() > base + 1 {
        let (then_alive, else_alive) = (smt::and(&then.alive[base..]), smt::and(&otherwise.alive[base..]));
        state.alive.push(format!("(or {then_alive} {else_alive})"));
    }
}

impl<'a> Exec<'a> {
    fn check(&mut self, state: &State, goal: String, detail: String) {
        self.body.checks.push(Check { code: "E0522", show: Vec::new(), when: state.alive.clone(), goal, detail });
    }

    /// Runs a block. In tail position its final expression is a return value of the function.
    fn block(&mut self, block: &syn::Block, state: &mut State, tail: bool) -> Res<Option<Fields>> {
        let scope = state.env.len();
        let mut value = None;
        for (index, stmt) in block.stmts.iter().enumerate() {
            let last = index + 1 == block.stmts.len();
            match &self.asserted(stmt, state)? {
                Stmt::Local(local) => self.local(local, state)?,
                Stmt::Expr(Expr::While(_), _) if self.op.wrapping => return Err(outside("a loop in a wrapping operation")),
                Stmt::Expr(Expr::While(looped), _) => self.looping(looped, state)?,
                Stmt::Expr(expr, None) if last && tail => self.tail(expr, state)?,
                Stmt::Expr(Expr::If(branch), None) => value = self.branch(branch, state)?,
                Stmt::Expr(Expr::Match(matched), None) => value = self.matching(matched, state, false)?,
                Stmt::Expr(expr, None) if last => value = Some(self.any(expr, state)?),
                Stmt::Expr(expr, _) => self.statement(expr, state)?,
                Stmt::Macro(mac) => return Err(forbidden(format!("macro `{}!`", show(&mac.mac.path)))),
                Stmt::Item(item) => return Err(outside(format!("nested item `{}`", show(item)))),
            }
        }
        state.env.truncate(scope);
        Ok(value)
    }

    /// `let (a, b) = callee(..);`
    fn destructure(&mut self, local: &syn::Local, state: &mut State) -> Res<()> {
        let Some(Expr::Call(call)) = local.init.as_ref().map(|init| &*init.expr) else {
            return Err(outside(format!("`{}`; only a call can be destructured", show(local))));
        };
        let called = self.call(call, state)?;
        state.env.extend(bind_pattern(&local.pat, called.plain()?)?);
        Ok(())
    }

    /// The name a `let` binds and its type annotation, if it has one.
    fn binding(local: &syn::Local) -> Res<(String, Option<String>)> {
        let (pattern, annotation) = match &local.pat {
            syn::Pat::Type(typed) => (&*typed.pat, Some(show(&typed.ty))),
            other => (other, None),
        };
        match pattern {
            syn::Pat::Ident(ident) => Ok((ident.ident.to_string(), annotation)),
            other => Err(outside(format!("pattern `{}`; bind one name per `let`", show(other)))),
        }
    }

    fn local(&mut self, local: &syn::Local, state: &mut State) -> Res<()> {
        if matches!(local.pat, syn::Pat::Tuple(_)) {
            return self.destructure(local, state);
        }
        let (name, annotation) = Self::binding(local)?;
        let Some(init) = local.init.as_ref().filter(|init| init.diverge.is_none()) else {
            return Err(outside(format!("`let {name}` needs a plain initializer")));
        };
        let value = match single(self.any(&init.expr, state)?) {
            Ok(value) => value,
            Err(fields) => {
                // rustc checks the annotation of a record; the proof only needs its fields.
                bind_record(&name, fields, state);
                return Ok(());
            }
        };
        let value = match (annotation, value.ty) {
            (Some(wanted), _) => fit(&value, parse_ty(&wanted, self.op.wrapping)?, &name)?,
            (None, Ty::Literal(_)) => return Err(outside(format!("`let {name}` needs a type annotation"))),
            (None, _) => value,
        };
        state.env.push((name, value));
        Ok(())
    }

    /// Assigns to a variable or to one field of a record (`x` or `x.field`).
    fn assign(&mut self, target: &Expr, value: Value, state: &mut State) -> Res<()> {
        if let Some((index, inner)) = lists::place(target) {
            return self.write(index, &inner, vec![(String::new(), value)], state);
        }
        self.assign_named(&show(target).replace(' ', ""), value, state)
    }

    fn assign_named(&mut self, name: &str, value: Value, state: &mut State) -> Res<()> {
        let Some(slot) = state.env.iter().rposition(|(known, _)| *known == name) else {
            return Err(outside(format!("cannot assign to `{name}`")));
        };
        state.env[slot].1 = fit(&value, state.env[slot].1.ty, name)?;
        Ok(())
    }

    fn statement(&mut self, expr: &Expr, state: &mut State) -> Res<()> {
        match expr {
            Expr::Return(ret) => {
                let Some(inner) = &ret.expr else { return Err(outside("`return` without a value")) };
                self.tail(inner, state)?;
                state.alive.push("false".to_string());
            }
            Expr::Assign(assign) => match single(self.any(&assign.right, state)?) {
                Ok(value) => self.assign(&assign.left, value, state)?,
                Err(fields) => self.assign_record(&assign.left, fields, state)?,
            },
            Expr::Binary(binary) if is_compound(&binary.op) => {
                let value = self.binary(binary, state)?;
                self.assign(&binary.left, value, state)?;
            }
            Expr::If(branch) => {
                self.branch(branch, state)?;
            }
            Expr::Match(matched) => {
                self.matching(matched, state, false)?;
            }
            Expr::MethodCall(call) if call.method == "push" => self.push(call, state)?,
            other => return Err(outside(format!("`{}` used as a statement", show(other)))),
        }
        Ok(())
    }

    /// An expression in return position: each way out of it becomes a path.
    fn tail(&mut self, expr: &Expr, state: &mut State) -> Res<()> {
        match expr {
            Expr::Paren(inner) => self.tail(&inner.expr, state),
            Expr::Block(inner) => self.block(&inner.block, &mut state.clone(), true).map(|_| ()),
            Expr::Return(ret) if ret.expr.is_some() => self.tail(ret.expr.as_ref().unwrap(), state),
            Expr::Match(matched) => self.matching(matched, &mut state.clone(), true).map(|_| ()),
            Expr::If(branch) => {
                let cond = self.condition(&branch.cond, state)?;
                let Some((_, otherwise)) = &branch.else_branch else {
                    return Err(outside("`if` without `else` in return position"));
                };
                let mut then_state = state.clone();
                then_state.alive.push(cond.clone());
                self.block(&branch.then_branch, &mut then_state, true)?;
                let mut else_state = state.clone();
                else_state.alive.push(smt::not(&cond));
                self.tail(otherwise, &mut else_state)
            }
            other => {
                let outcome = self.outcome(other, state)?;
                self.body.paths.push(Path { when: state.alive.clone(), outcome });
                Ok(())
            }
        }
    }

    fn outcome(&mut self, expr: &Expr, state: &mut State) -> Res<Outcome> {
        if self.op.errors.is_empty() {
            return self.outputs(expr, state).map(Outcome::Values);
        }
        let wrapped = match expr {
            Expr::Call(call) if call.args.len() == 1 => Some((show(&call.func), &call.args[0])),
            _ => None,
        };
        match wrapped {
            Some((func, inner)) if func == "Ok" => self.outputs(inner, state).map(Outcome::Values),
            Some((func, inner)) if func == "Err" => {
                let path = show(inner).replace(' ', "");
                let prefix = format!("{}::", error_enum_name(self.op));
                let name = path.strip_prefix(&prefix).ok_or_else(|| outside(format!("`{path}` is not `{prefix}<Name>`")))?;
                Ok(Outcome::Error(name.to_string()))
            }
            _ => Err(outside(format!("`{}` must be `Ok(..)` or `Err(..)`", show(expr)))),
        }
    }

    /// The returned outputs as SMT, one per declared output.
    fn outputs(&mut self, expr: &Expr, state: &mut State) -> Res<Vec<String>> {
        let exprs: Vec<&Expr> = match expr {
            Expr::Paren(inner) => return self.outputs(&inner.expr, state),
            Expr::Tuple(tuple) => tuple.elems.iter().collect(),
            single => vec![single],
        };
        let declared = ir::slots(&self.op.outputs).len();
        if exprs.len() != declared {
            let detail = format!("`{}` has {} values; the operation declares {declared}", show(expr), exprs.len());
            return Err(outside(detail));
        }
        let outputs = &self.op.outputs;
        self.flatten(&exprs, outputs, state)
    }

    fn condition(&mut self, expr: &Expr, state: &mut State) -> Res<String> {
        let value = self.eval(expr, state)?;
        Ok(fit(&value, Ty::Bool, &show(expr))?.smt)
    }

    /// An `if` that execution continues after: both sides are merged back into `state`.
    fn branch(&mut self, branch: &syn::ExprIf, state: &mut State) -> Res<Option<Fields>> {
        let cond = self.condition(&branch.cond, state)?;
        let mut then_state = state.clone();
        then_state.alive.push(cond.clone());
        let then_value = self.block(&branch.then_branch, &mut then_state, false)?;
        let mut else_state = state.clone();
        else_state.alive.push(smt::not(&cond));
        let else_value = match branch.else_branch.as_ref().map(|(_, expr)| &**expr) {
            Some(Expr::Block(block)) => self.block(&block.block, &mut else_state, false)?,
            Some(Expr::If(nested)) => self.branch(nested, &mut else_state)?,
            Some(other) => return Err(outside(format!("`else {}`", show(other)))),
            None => None,
        };
        merge(state, &cond, &then_state, &else_state);
        join(&cond, then_value, else_value)
    }
}

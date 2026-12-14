//! Generated Rust body → paths and checks, by symbolic execution of a loop-free subset.
//!
//! Anything outside the subset is rejected, so nothing reaches the solver unmodelled.

use crate::ast::{Base, BinOp, IntType, UnOp};
use crate::diag::Diagnostic;
use crate::ir::{self, Operation, Term};
use crate::rustgen::error_enum_name;
use crate::smt;
use crate::verify::{self, Body, Check, Outcome, Path};
use quote::ToTokens;
use syn::visit::Visit;
use syn::{Expr, Stmt};

type Res<T> = Result<T, Diagnostic>;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ty {
    Int(IntType),
    Bool,
    /// Integer literal whose type is not fixed yet.
    Literal(i128),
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
}

/// A call to another operation, as far as its contract tells.
struct Called<'a> {
    op: &'a Operation,
    /// Condition under which the callee returns outputs.
    ok: String,
    /// Condition under which the callee returns each of its errors.
    errors: Vec<(String, String)>,
    outputs: Vec<(String, Value)>,
}

/// One arm of a `match` on a call.
struct Arm<'e> {
    cond: String,
    bindings: Vec<(String, Value)>,
    body: &'e Expr,
}

/// Names assigned anywhere inside a loop body: what a turn of the loop may change.
#[derive(Default)]
struct Assigned(Vec<String>);

impl<'ast> Visit<'ast> for Assigned {
    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        self.0.push(show(&node.left));
        syn::visit::visit_expr_assign(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        if is_compound(&node.op) {
            self.0.push(show(&node.left));
        }
        syn::visit::visit_expr_binary(self, node);
    }
}

/// The `/// invariant:` and `/// decreases:` lines above a loop.
fn annotations(attrs: &[syn::Attribute], keyword: &str) -> Res<Vec<Term>> {
    let mut terms = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("doc")) {
        let syn::Meta::NameValue(meta) = &attr.meta else { continue };
        let Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(text), .. }) = &meta.value else { continue };
        let text = text.value();
        let Some(source) = text.trim().strip_prefix(keyword).and_then(|rest| rest.strip_prefix(':')) else { continue };
        let term =
            ir::parse_term(source).map_err(|e| outside(format!("`{keyword}:{source}` is not a contract expression: {}", e.detail)))?;
        terms.push(term);
    }
    Ok(terms)
}

/// A contract expression over the variables in scope, as SMT; the flag tells whether it is boolean.
fn contract(term: &Term, state: &State) -> Res<(String, bool)> {
    let mismatch = || outside(format!("mismatched types in loop annotation `{}`", term.text()));
    Ok(match term {
        Term::Int(value) => (value.to_string(), false),
        Term::Bool(value) => (value.to_string(), true),
        Term::Var(name) => {
            let found = state.env.iter().rev().find(|(known, _)| known == name);
            let (_, value) = found.ok_or_else(|| outside(format!("`{name}` in a loop annotation is not a variable in scope")))?;
            (value.smt.clone(), value.ty == Ty::Bool)
        }
        Term::Un { op, arg } => {
            let (arg, boolean) = contract(arg, state)?;
            if boolean != (*op == UnOp::Not) {
                return Err(mismatch());
            }
            (if boolean { smt::not(&arg) } else { format!("(- {arg})") }, boolean)
        }
        Term::Bin { op, lhs, rhs } => {
            let ((lhs, left), (rhs, right)) = (contract(lhs, state)?, contract(rhs, state)?);
            let wanted = op.is_logical() || (matches!(op, BinOp::Eq | BinOp::Ne) && left);
            if left != wanted || right != wanted {
                return Err(mismatch());
            }
            (format!("({} {lhs} {rhs})", smt::operator(*op)), !op.is_arithmetic())
        }
    })
}

/// Names the outputs of a call the way a pattern such as `x`, `(a, b)` or `_` asks.
fn bind_pattern(pattern: &syn::Pat, outputs: &[(String, Value)]) -> Res<Vec<(String, Value)>> {
    let unsupported = || outside(format!("pattern `{}` for {} outputs", show(pattern), outputs.len()));
    let elems: Vec<&syn::Pat> = match pattern {
        syn::Pat::Wild(_) => return Ok(Vec::new()),
        syn::Pat::Tuple(tuple) => tuple.elems.iter().collect(),
        single => vec![single],
    };
    if elems.len() != outputs.len() {
        return Err(unsupported());
    }
    let mut bindings = Vec::new();
    for (elem, (_, value)) in elems.into_iter().zip(outputs) {
        match elem {
            syn::Pat::Ident(ident) => bindings.push((ident.ident.to_string(), value.clone())),
            syn::Pat::Wild(_) => {}
            _ => return Err(unsupported()),
        }
    }
    Ok(bindings)
}

impl Called<'_> {
    /// The value of a call used as an expression: only for operations that cannot fail.
    fn plain(&self) -> Res<&[(String, Value)]> {
        if self.op.errors.is_empty() {
            return Ok(&self.outputs);
        }
        Err(outside(format!("`{}` can fail; handle its result with `match`", self.op.name)))
    }

    fn arm<'e>(&self, arm: &'e syn::Arm) -> Res<Arm<'e>> {
        let unsupported = || outside(format!("`match` arm `{}`", show(&arm.pat)));
        let syn::Pat::TupleStruct(pattern) = &arm.pat else { return Err(unsupported()) };
        let inner = pattern.elems.first().filter(|_| pattern.elems.len() == 1 && arm.guard.is_none()).ok_or_else(unsupported)?;
        let (cond, bindings) = match show(&pattern.path).as_str() {
            "Ok" => (self.ok.clone(), bind_pattern(inner, &self.outputs)?),
            "Err" if matches!(inner, syn::Pat::Wild(_)) => (smt::not(&self.ok), Vec::new()),
            "Err" => {
                let path = show(inner).replace(' ', "");
                let name = path.strip_prefix(&format!("{}::", error_enum_name(self.op)));
                let found = name.and_then(|name| self.errors.iter().find(|(known, _)| known == name));
                (found.ok_or_else(unsupported)?.1.clone(), Vec::new())
            }
            _ => return Err(unsupported()),
        };
        Ok(Arm { cond, bindings, body: &arm.body })
    }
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

fn ty_name(ty: Ty) -> String {
    match ty {
        Ty::Int(int) => Base::Int(int).name(),
        Ty::Bool => "bool".to_string(),
        Ty::Literal(_) => "integer literal".to_string(),
    }
}

fn parse_ty(text: &str) -> Res<Ty> {
    let wide = IntType::WIDE.into_iter().find(|int| Base::Int(*int).name() == text).map(Ty::Int);
    wide.or_else(|| Base::parse(text).map(ty_of)).ok_or_else(|| outside(format!("type `{text}` is not supported")))
}

fn in_range(expr: &str, int: IntType) -> String {
    format!("(and (>= {expr} {}) (<= {expr} {}))", smt::int(int.min()), smt::int(int.max()))
}

fn ite(cond: &str, then: &str, otherwise: &str) -> String {
    if then == otherwise {
        then.to_string()
    } else {
        format!("(ite {cond} {then} {otherwise})")
    }
}

fn binop(op: &syn::BinOp) -> Option<BinOp> {
    use syn::BinOp as B;
    Some(match op {
        B::Add(_) | B::AddAssign(_) => BinOp::Add,
        B::Sub(_) | B::SubAssign(_) => BinOp::Sub,
        B::Mul(_) | B::MulAssign(_) => BinOp::Mul,
        B::Div(_) | B::DivAssign(_) => BinOp::Div,
        B::Rem(_) | B::RemAssign(_) => BinOp::Rem,
        B::And(_) => BinOp::And,
        B::Or(_) => BinOp::Or,
        B::Eq(_) => BinOp::Eq,
        B::Ne(_) => BinOp::Ne,
        B::Lt(_) => BinOp::Lt,
        B::Le(_) => BinOp::Le,
        B::Gt(_) => BinOp::Gt,
        B::Ge(_) => BinOp::Ge,
        _ => return None,
    })
}

fn is_compound(op: &syn::BinOp) -> bool {
    show(op).ends_with('=') && binop(op).is_some_and(|op| op.is_arithmetic())
}

/// Gives a literal the type the context demands, or checks that the types agree.
fn fit(value: &Value, wanted: Ty, text: &str) -> Res<Value> {
    match (value.ty, wanted) {
        (Ty::Literal(number), Ty::Int(int)) if number >= int.min() && number <= int.max() => {
            Ok(Value { smt: value.smt.clone(), ty: wanted })
        }
        (Ty::Literal(number), Ty::Int(_)) => Err(outside(format!("literal `{number}` does not fit in {}", ty_name(wanted)))),
        (found, wanted) if found == wanted => Ok(value.clone()),
        (found, wanted) => Err(outside(format!("`{text}` is {} where {} is expected", ty_name(found), ty_name(wanted)))),
    }
}

/// Common type of two operands; a literal adopts the type of the other side.
fn unify(lhs: &Value, rhs: &Value, text: &str) -> Res<(Value, Value)> {
    match (lhs.ty, rhs.ty) {
        (Ty::Literal(_), Ty::Literal(_)) => {
            Err(outside(format!("`{text}` combines two untyped literals; write the result or add a type suffix")))
        }
        (Ty::Literal(_), other) => Ok((fit(lhs, other, text)?, rhs.clone())),
        (other, _) => Ok((lhs.clone(), fit(rhs, other, text)?)),
    }
}

pub fn parse(source: &str) -> Res<syn::Block> {
    syn::parse_str(&format!("{{\n{source}\n}}")).map_err(|e| outside(format!("the body is not valid Rust: {e}")))
}

/// Translates a body into what the verifier needs to prove it against `op`.
pub fn translate(op: &Operation, block: &syn::Block) -> Res<Body> {
    let env = op.inputs.iter().map(|var| (var.name.clone(), Value { smt: smt::name(&var.name), ty: ty_of(var.ty) }));
    let mut state = State { env: env.collect(), alive: Vec::new() };
    let mut exec = Exec { op, body: Body::default(), calls: 0 };
    exec.block(block, &mut state, true)?;
    Ok(exec.body)
}

impl<'a> Exec<'a> {
    fn check(&mut self, state: &State, goal: String, detail: String) {
        self.body.checks.push(Check { code: "E0522", show: Vec::new(), when: state.alive.clone(), goal, detail });
    }

    /// Replaces every variable the loop body assigns by a fresh symbol: "any turn of the loop".
    fn havoc(&mut self, body: &syn::Block, state: &mut State) -> Vec<(String, String)> {
        let mut assigned = Assigned::default();
        assigned.visit_block(body);
        self.calls += 1;
        let mut shown = Vec::new();
        for (name, value) in state.env.iter_mut().filter(|(name, _)| assigned.0.contains(name)) {
            let symbol = format!("{name}@{}", self.calls);
            value.smt = smt::name(&symbol);
            if let Ty::Int(int) = value.ty {
                self.body.facts.push(in_range(&value.smt, int));
            }
            let sort = if value.ty == Ty::Bool { smt::Sort::Bool } else { smt::Sort::Int };
            self.body.fresh.push((symbol, sort));
            shown.push((name.clone(), value.smt.clone()));
        }
        shown
    }

    fn invariant(&self, terms: &[Term], state: &State) -> Res<String> {
        let mut parts = Vec::new();
        for term in terms {
            let (smt, boolean) = contract(term, state)?;
            if !boolean {
                return Err(outside(format!("invariant `{}` is not a condition", term.text())));
            }
            parts.push(smt);
        }
        Ok(smt::and(&parts))
    }

    fn loop_check(&mut self, code: &'static str, at: &State, goal: String, detail: String, show: &[(String, String)]) {
        self.body.checks.push(Check { code, show: show.to_vec(), when: at.alive.clone(), goal, detail });
    }

    /// `while` by its invariant: true on entry, kept by every turn, and all that is known afterwards.
    fn looping(&mut self, looped: &syn::ExprWhile, state: &mut State) -> Res<()> {
        let invariants = annotations(&looped.attrs, "invariant")?;
        let [measure] = &annotations(&looped.attrs, "decreases")?[..] else {
            return Err(outside("a `while` loop needs exactly one `/// decreases: <expression>` line above it"));
        };
        let text = invariants.iter().map(Term::text).collect::<Vec<_>>().join(" && ");
        let entry = self.invariant(&invariants, state)?;
        self.loop_check("E0525", state, entry, format!("`{text}` does not hold when the loop is reached"), &[]);
        let shown = self.havoc(&looped.body, state);
        state.alive.push(self.invariant(&invariants, state)?);
        let cond = self.condition(&looped.cond, state)?;
        let mut turn = state.clone();
        turn.alive.push(cond.clone());
        let (before, _) = contract(measure, &turn)?;
        self.block(&looped.body, &mut turn, false)?;
        let (after, boolean) = contract(measure, &turn)?;
        if boolean {
            return Err(outside(format!("`decreases: {}` is not a number", measure.text())));
        }
        let kept = self.invariant(&invariants, &turn)?;
        self.loop_check("E0526", &turn, kept, format!("`{text}` is not preserved by a turn of the loop"), &shown);
        let shrinks = format!("(and (>= {before} 0) (< {after} {before}))");
        self.loop_check("E0527", &turn, shrinks, format!("`{}` does not decrease toward zero", measure.text()), &shown);
        state.alive.push(smt::not(&cond));
        Ok(())
    }

    /// A call to a declared dependency: prove its precondition, then know only its contract.
    fn call(&mut self, call: &syn::ExprCall, state: &mut State) -> Res<Called<'a>> {
        let name = show(&call.func).replace(' ', "");
        if ["Ok", "Err", "Some"].contains(&name.as_str()) {
            return Err(outside(format!("`{}` outside return position", show(call))));
        }
        let listed = self.op.uses.iter().find(|used| used.name == name);
        let op = listed.ok_or_else(|| Diagnostic::new("E0412", format!("`{name}` is not listed under `uses`")))?;
        if call.args.len() != op.inputs.len() {
            return Err(outside(format!("`{}` passes {} arguments; `{name}` takes {}", show(call), call.args.len(), op.inputs.len())));
        }
        let mut args = Vec::new();
        for (arg, var) in call.args.iter().zip(&op.inputs) {
            let value = self.eval(arg, state)?;
            args.push(fit(&value, ty_of(var.ty), &show(arg))?.smt);
        }
        let bind = |goal: &str| verify::bind(&op.inputs, &args, goal);
        let pre = verify::precondition(op);
        if pre != "true" {
            let detail = format!("`{}` may break the `requires` of `{name}`", show(call));
            self.body.checks.push(Check { code: "E0524", show: Vec::new(), when: state.alive.clone(), goal: bind(&pre), detail });
        }
        let errors = op.errors.iter().enumerate().map(|(index, case)| (case.name.clone(), bind(&verify::error_condition(op, index))));
        let (ok, errors) = (bind(&verify::no_error(op)), errors.collect());
        Ok(Called { op, ok, errors, outputs: self.results(op, &args) })
    }

    /// Fresh symbols for the outputs of a call, constrained by the callee's contract.
    fn results(&mut self, op: &Operation, args: &[String]) -> Vec<(String, Value)> {
        self.calls += 1;
        let mut outputs = Vec::new();
        for var in &op.outputs {
            let symbol = format!("{}#{}.{}", op.name, self.calls, var.name);
            let value = Value { smt: smt::name(&symbol), ty: ty_of(var.ty) };
            if let Ty::Int(int) = value.ty {
                self.body.facts.push(in_range(&value.smt, int));
            }
            self.body.fresh.push((symbol, verify::sort(var)));
            outputs.push((var.name.clone(), value));
        }
        let values: Vec<String> = outputs.iter().map(|(_, value)| value.smt.clone()).collect();
        let post = verify::bind(&op.outputs, &values, &verify::postcondition(op));
        let promise = format!("(=> (and {} {}) {post})", verify::precondition(op), verify::no_error(op));
        self.body.facts.push(verify::bind(&op.inputs, args, &promise));
        outputs
    }

    fn matching(&mut self, matched: &syn::ExprMatch, state: &mut State, tail: bool) -> Res<Option<Value>> {
        let Expr::Call(call) = &*matched.expr else {
            return Err(outside("`match` on anything but a call to an operation"));
        };
        let called = self.call(call, state)?;
        let arms = matched.arms.iter().map(|arm| called.arm(arm)).collect::<Res<Vec<Arm>>>()?;
        self.chain(&arms, state, tail)
    }

    /// Runs the arms as an if / else-if chain. rustc guarantees they are exhaustive.
    fn chain(&mut self, arms: &[Arm], state: &mut State, tail: bool) -> Res<Option<Value>> {
        let Some((first, rest)) = arms.split_first() else {
            state.alive.push("false".to_string());
            return Ok(None);
        };
        let mut then_state = state.clone();
        then_state.alive.push(first.cond.clone());
        then_state.env.extend(first.bindings.iter().cloned());
        let then_value = match first.body {
            body if tail => self.tail(body, &mut then_state).map(|_| None)?,
            Expr::Block(inner) => self.block(&inner.block, &mut then_state, false)?,
            body @ Expr::Return(_) => self.statement(body, &mut then_state).map(|_| None)?,
            body => Some(self.eval(body, &mut then_state)?),
        };
        let mut else_state = state.clone();
        else_state.alive.push(smt::not(&first.cond));
        let else_value = self.chain(rest, &mut else_state, tail)?;
        if tail {
            return Ok(None);
        }
        merge(state, &first.cond, &then_state, &else_state);
        join(&first.cond, then_value, else_value)
    }

    /// Runs a block. In tail position its final expression is a return value of the function.
    fn block(&mut self, block: &syn::Block, state: &mut State, tail: bool) -> Res<Option<Value>> {
        let scope = state.env.len();
        let mut value = None;
        for (index, stmt) in block.stmts.iter().enumerate() {
            let last = index + 1 == block.stmts.len();
            match stmt {
                Stmt::Local(local) => self.local(local, state)?,
                Stmt::Expr(Expr::While(looped), _) => self.looping(looped, state)?,
                Stmt::Expr(expr, None) if last && tail => self.tail(expr, state)?,
                Stmt::Expr(Expr::If(branch), None) => value = self.branch(branch, state)?,
                Stmt::Expr(Expr::Match(matched), None) => value = self.matching(matched, state, false)?,
                Stmt::Expr(expr, None) if last => value = Some(self.eval(expr, state)?),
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

    fn local(&mut self, local: &syn::Local, state: &mut State) -> Res<()> {
        if matches!(local.pat, syn::Pat::Tuple(_)) {
            return self.destructure(local, state);
        }
        let (pattern, annotation) = match &local.pat {
            syn::Pat::Type(typed) => (&*typed.pat, Some(parse_ty(&show(&typed.ty))?)),
            other => (other, None),
        };
        let syn::Pat::Ident(ident) = pattern else {
            return Err(outside(format!("pattern `{}`; bind one name per `let`", show(pattern))));
        };
        let name = ident.ident.to_string();
        let Some(init) = local.init.as_ref().filter(|init| init.diverge.is_none()) else {
            return Err(outside(format!("`let {name}` needs a plain initializer")));
        };
        let value = self.eval(&init.expr, state)?;
        let value = match (annotation, value.ty) {
            (Some(wanted), _) => fit(&value, wanted, &name)?,
            (None, Ty::Literal(_)) => return Err(outside(format!("`let {name}` needs a type annotation"))),
            (None, _) => value,
        };
        state.env.push((name, value));
        Ok(())
    }

    fn assign(&mut self, target: &Expr, value: Value, state: &mut State) -> Res<()> {
        let name = show(target);
        let Some(slot) = state.env.iter().rposition(|(known, _)| *known == name) else {
            return Err(outside(format!("cannot assign to `{name}`")));
        };
        state.env[slot].1 = fit(&value, state.env[slot].1.ty, &name)?;
        Ok(())
    }

    fn statement(&mut self, expr: &Expr, state: &mut State) -> Res<()> {
        match expr {
            Expr::Return(ret) => {
                let Some(inner) = &ret.expr else { return Err(outside("`return` without a value")) };
                self.tail(inner, state)?;
                state.alive.push("false".to_string());
            }
            Expr::Assign(assign) => {
                let value = self.eval(&assign.right, state)?;
                self.assign(&assign.left, value, state)?;
            }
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
        if exprs.len() != self.op.outputs.len() {
            let detail = format!("`{}` has {} values; the operation declares {}", show(expr), exprs.len(), self.op.outputs.len());
            return Err(outside(detail));
        }
        let mut values = Vec::new();
        for (expr, var) in exprs.into_iter().zip(&self.op.outputs) {
            let value = self.eval(expr, state)?;
            values.push(fit(&value, ty_of(var.ty), &show(expr))?.smt);
        }
        Ok(values)
    }

    fn condition(&mut self, expr: &Expr, state: &mut State) -> Res<String> {
        let value = self.eval(expr, state)?;
        Ok(fit(&value, Ty::Bool, &show(expr))?.smt)
    }

    /// An `if` that execution continues after: both sides are merged back into `state`.
    fn branch(&mut self, branch: &syn::ExprIf, state: &mut State) -> Res<Option<Value>> {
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

    fn eval(&mut self, expr: &Expr, state: &mut State) -> Res<Value> {
        match expr {
            Expr::Lit(lit) => literal(&lit.lit),
            Expr::Path(path) => variable(&show(path).replace(' ', ""), state),
            Expr::Paren(inner) => self.eval(&inner.expr, state),
            Expr::Group(inner) => self.eval(&inner.expr, state),
            Expr::Unary(unary) => self.unary(unary, state),
            Expr::Binary(binary) => self.binary(binary, state),
            Expr::Cast(cast) => self.cast(cast, state),
            Expr::MethodCall(call) => self.method(call, state),
            Expr::If(branch) => self.branch(branch, state)?.ok_or_else(|| outside("`if` without a value used as a value")),
            Expr::Block(inner) => self.block(&inner.block, state, false)?.ok_or_else(|| outside("block without a value used as a value")),
            Expr::Macro(mac) => Err(forbidden(format!("macro `{}!`", show(&mac.mac.path)))),
            Expr::Unsafe(_) => Err(forbidden("`unsafe` block")),
            Expr::While(_) | Expr::Loop(_) | Expr::ForLoop(_) | Expr::Break(_) | Expr::Continue(_) => {
                Err(outside("only `while` loops used as statements are supported, without `break` or `continue`"))
            }
            Expr::Match(matched) => self.matching(matched, state, false)?.ok_or_else(|| outside("`match` without a value used as a value")),
            Expr::Call(call) => match self.call(call, state)?.plain()? {
                [(_, value)] => Ok(value.clone()),
                many => Err(outside(format!("`{}` returns {} values; bind them with `let (a, b) = ..`", show(call), many.len()))),
            },
            other => Err(outside(format!("`{}`", show(other)))),
        }
    }

    fn unary(&mut self, unary: &syn::ExprUnary, state: &mut State) -> Res<Value> {
        let operand = self.eval(&unary.expr, state)?;
        match (&unary.op, operand.ty) {
            (syn::UnOp::Not(_), Ty::Bool) => Ok(Value { smt: smt::not(&operand.smt), ty: Ty::Bool }),
            (syn::UnOp::Neg(_), Ty::Literal(number)) => Ok(Value { smt: smt::int(-number), ty: Ty::Literal(-number) }),
            (syn::UnOp::Neg(_), Ty::Int(int)) => {
                let negated = format!("(- {})", operand.smt);
                self.check(state, in_range(&negated, int), format!("`{}` may overflow {}", show(unary), ty_name(operand.ty)));
                Ok(Value { smt: negated, ty: operand.ty })
            }
            _ => Err(outside(format!("`{}`", show(unary)))),
        }
    }

    fn binary(&mut self, binary: &syn::ExprBinary, state: &mut State) -> Res<Value> {
        let text = show(binary);
        let Some(op) = binop(&binary.op) else { return Err(outside(format!("operator in `{text}`"))) };
        let lhs = self.eval(&binary.left, state)?;
        if op.is_logical() {
            return self.short_circuit(op, lhs, &binary.right, state);
        }
        let rhs = self.eval(&binary.right, state)?;
        let (lhs, rhs) = unify(&lhs, &rhs, &text)?;
        match lhs.ty {
            Ty::Int(int) if op.is_arithmetic() => Ok(self.arithmetic(op, &lhs.smt, &rhs.smt, int, &text, state)),
            Ty::Int(_) => Ok(Value { smt: format!("({} {} {})", smt_op(op), lhs.smt, rhs.smt), ty: Ty::Bool }),
            Ty::Bool if matches!(op, BinOp::Eq | BinOp::Ne) => {
                Ok(Value { smt: format!("({} {} {})", smt_op(op), lhs.smt, rhs.smt), ty: Ty::Bool })
            }
            _ => Err(outside(format!("`{text}`"))),
        }
    }

    /// `&&` and `||`: the right side runs, and is checked, only when the left side lets it.
    fn short_circuit(&mut self, op: BinOp, lhs: Value, right: &Expr, state: &mut State) -> Res<Value> {
        let lhs = fit(&lhs, Ty::Bool, "left operand")?;
        let guard = if op == BinOp::And { lhs.smt.clone() } else { smt::not(&lhs.smt) };
        state.alive.push(guard);
        let rhs = self.condition(right, state);
        state.alive.pop();
        Ok(Value { smt: format!("({} {} {})", smt_op(op), lhs.smt, rhs?), ty: Ty::Bool })
    }

    fn arithmetic(&mut self, op: BinOp, lhs: &str, rhs: &str, int: IntType, text: &str, state: &State) -> Value {
        let ty = Ty::Int(int);
        let overflow = format!("`{text}` may overflow {}", ty_name(ty));
        if !matches!(op, BinOp::Div | BinOp::Rem) {
            let result = format!("({} {lhs} {rhs})", smt_op(op));
            self.check(state, in_range(&result, int), overflow);
            return Value { smt: result, ty };
        }
        self.check(state, format!("(distinct {rhs} 0)"), format!("`{text}` may divide by zero"));
        let (div, rem) = if int.signed { ("tdiv", "trem") } else { ("div", "mod") };
        let quotient = format!("({div} {lhs} {rhs})");
        if int.signed {
            // Only `MIN / -1` overflows; in Rust `MIN % -1` panics too.
            self.check(state, in_range(&quotient, int), overflow);
        }
        let result = if op == BinOp::Div { quotient } else { format!("({rem} {lhs} {rhs})") };
        Value { smt: result, ty }
    }

    fn cast(&mut self, cast: &syn::ExprCast, state: &mut State) -> Res<Value> {
        let value = self.eval(&cast.expr, state)?;
        let target = parse_ty(&show(&cast.ty))?;
        match (value.ty, target) {
            (Ty::Literal(_), Ty::Int(_)) => fit(&value, target, &show(cast)),
            (Ty::Int(from), Ty::Int(to)) => {
                if from.min() < to.min() || from.max() > to.max() {
                    let detail = format!("`{}` may lose information", show(cast));
                    self.check(state, in_range(&value.smt, to), detail);
                }
                Ok(Value { smt: value.smt, ty: target })
            }
            _ => Err(outside(format!("conversion `{}`", show(cast)))),
        }
    }

    fn method(&mut self, call: &syn::ExprMethodCall, state: &mut State) -> Res<Value> {
        let name = call.method.to_string();
        if ["unwrap", "expect", "unwrap_unchecked"].contains(&name.as_str()) {
            return Err(forbidden(format!("`.{name}()`")));
        }
        let unsupported = || outside(format!("method call `{}`", show(call)));
        let [argument] = call.args.iter().collect::<Vec<_>>()[..] else { return Err(unsupported()) };
        let receiver = self.eval(&call.receiver, state)?;
        let argument = self.eval(argument, state)?;
        let (receiver, argument) = unify(&receiver, &argument, &show(call))?;
        let Ty::Int(int) = receiver.ty else { return Err(unsupported()) };
        let (a, b) = (&receiver.smt, &argument.smt);
        let clamp = |e: String| {
            let (min, max) = (smt::int(int.min()), smt::int(int.max()));
            format!("(ite (< {e} {min}) {min} (ite (> {e} {max}) {max} {e}))")
        };
        let smt = match name.as_str() {
            "min" => ite(&format!("(<= {a} {b})"), a, b),
            "max" => ite(&format!("(>= {a} {b})"), a, b),
            "abs_diff" => ite(&format!("(>= {a} {b})"), &format!("(- {a} {b})"), &format!("(- {b} {a})")),
            "saturating_add" => clamp(format!("(+ {a} {b})")),
            "saturating_sub" => clamp(format!("(- {a} {b})")),
            _ => return Err(unsupported()),
        };
        // `abs_diff` of signed integers is unsigned and always fits.
        let ty = if name == "abs_diff" { Ty::Int(IntType { signed: false, ..int }) } else { receiver.ty };
        Ok(Value { smt, ty })
    }
}

fn smt_op(op: BinOp) -> &'static str {
    match op {
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::Eq => "=",
        BinOp::Ne => "distinct",
        other => other.symbol(),
    }
}

fn literal(lit: &syn::Lit) -> Res<Value> {
    match lit {
        syn::Lit::Bool(value) => Ok(Value { smt: value.value.to_string(), ty: Ty::Bool }),
        syn::Lit::Int(int) => {
            let number: i128 = int.base10_parse().map_err(|_| outside(format!("literal `{int}` is too large")))?;
            let untyped = Value { smt: smt::int(number), ty: Ty::Literal(number) };
            if int.suffix().is_empty() {
                Ok(untyped)
            } else {
                fit(&untyped, parse_ty(int.suffix())?, &int.to_string())
            }
        }
        other => Err(outside(format!("literal `{}`", show(other)))),
    }
}

/// A variable in scope, or a constant such as `u64::MAX`.
fn variable(path: &str, state: &State) -> Res<Value> {
    if let Some((_, value)) = state.env.iter().rev().find(|(name, _)| name == path) {
        return Ok(value.clone());
    }
    let limit = path.split_once("::").and_then(|(ty, which)| match (Base::parse(ty), which) {
        (Some(Base::Int(int)), "MAX") => Some((int, int.max())),
        (Some(Base::Int(int)), "MIN") => Some((int, int.min())),
        _ => None,
    });
    match limit {
        Some((int, number)) => Ok(Value { smt: smt::int(number), ty: Ty::Int(int) }),
        None => Err(outside(format!("`{path}` is not a variable in scope"))),
    }
}

/// The value of a two-way choice; a side that returned early contributes none.
fn join(cond: &str, then: Option<Value>, otherwise: Option<Value>) -> Res<Option<Value>> {
    match (then, otherwise) {
        (Some(then), Some(otherwise)) => {
            let (then, otherwise) = unify(&then, &otherwise, "branches")?;
            Ok(Some(Value { smt: ite(cond, &then.smt, &otherwise.smt), ty: then.ty }))
        }
        (then, otherwise) => Ok(then.or(otherwise)),
    }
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

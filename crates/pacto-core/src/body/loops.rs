//! `while` loops: the invariant and the measure the generator writes above them.

use super::*;

/// Names assigned anywhere inside a loop body: what a turn of the loop may change.
#[derive(Default)]
pub(super) struct Assigned(Vec<String>);

impl Assigned {
    fn target(&mut self, left: &Expr) {
        // A write at a position may change any position: the whole list.
        let name = lists::place(left).map_or_else(|| show(left), |(index, _)| show(&index.expr));
        self.0.push(name.replace(' ', ""));
    }

    /// Whether a variable is assigned: by its own name, or as a field of a record assigned whole.
    fn touches(&self, variable: &str) -> bool {
        self.0.iter().any(|name| variable == name || variable.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with('.')))
    }
}

impl<'ast> Visit<'ast> for Assigned {
    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        self.target(&node.left);
        syn::visit::visit_expr_assign(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method == "push" {
            self.target(&node.receiver);
        }
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        if is_compound(&node.op) {
            self.target(&node.left);
        }
        syn::visit::visit_expr_binary(self, node);
    }
}

/// The `/// invariant:` and `/// decreases:` lines above a loop.
pub(super) fn annotations(attrs: &[syn::Attribute], keyword: &str, state: &State) -> Res<Vec<Term>> {
    let found = |(_, value): &(String, Value)| (matches!(value.ty, Ty::Bool | Ty::Bools(_)), element(value.ty).map_or(0, |(_, most)| most));
    let known = |name: &str| state.env.iter().rev().find(|(known, _)| known == name).map(found);
    let mut terms = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("doc")) {
        let syn::Meta::NameValue(meta) = &attr.meta else { continue };
        let Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(text), .. }) = &meta.value else { continue };
        let text = text.value();
        let Some(source) = text.trim().strip_prefix(keyword).and_then(|rest| rest.strip_prefix(':')) else { continue };
        let mut term =
            ir::parse_term(source).map_err(|e| outside(format!("`{keyword}:{source}` is not a contract expression: {}", e.detail)))?;
        ir::resolve(&mut term, &known).map_err(|detail| outside(format!("`{keyword}:{source}`: {detail}")))?;
        terms.push(term);
    }
    Ok(terms)
}

/// `round(num / den)` over the variables in scope; nothing if either side is a condition.
fn rounded(num: &Term, den: &Term, state: &State) -> Option<Res<String>> {
    let sides = contract(num, state).and_then(|num| Ok((num, contract(den, state)?)));
    match sides {
        Ok(((_, true), _) | (_, (_, true))) => None,
        Ok(((num, _), (den, _))) => Some(Ok(smt::nearest(&num, &den))),
        Err(error) => Some(Err(error)),
    }
}

/// What a list in scope holds at a position.
fn held(array: &str, index: &Term, state: &State) -> Res<(String, bool)> {
    let found = state.env.iter().rev().find(|(known, _)| known == array);
    let (_, value) = found.ok_or_else(|| outside(format!("`{array}` in a loop annotation is not a list in scope")))?;
    Ok((smt::select(&value.smt, &contract(index, state)?.0), matches!(value.ty, Ty::Bools(_))))
}

/// A form over every position: the position is one more variable in scope, a number.
fn over_positions(term: &Term, state: &State) -> Res<(String, bool)> {
    let (Term::Quant { var, .. } | Term::Total { var, .. }) = term else { unreachable!("called on a form over positions") };
    let mut inner = state.clone();
    inner.env.push((var.clone(), Value { smt: smt::name(var), ty: Ty::Int(IntType { bits: 64, signed: false }) }));
    match term {
        Term::Quant { all, body, triggers, .. } => {
            let triggers = triggers.iter().map(|trigger| contract(trigger, &inner).map(|(smt, _)| smt)).collect::<Res<Vec<_>>>()?;
            Ok((smt::quantified(*all, var, &contract(body, &inner)?.0, &triggers), true))
        }
        Term::Total { from, to, body, .. } => {
            let whole = match &**body {
                Term::Select { array, index } if **index == Term::Var(var.clone()) => {
                    state.env.iter().rev().find(|(known, _)| known == array).map(|(_, value)| value.smt.clone())
                }
                _ => None,
            };
            let (from, to, body) = (contract(from, state)?.0, contract(to, state)?.0, contract(body, &inner)?.0);
            Ok((smt::total(var, &from, &to, &body, whole.as_deref()), false))
        }
        _ => unreachable!("called on a form over positions"),
    }
}

/// A contract expression over the variables in scope, as SMT; the flag tells whether it is boolean.
pub(super) fn contract(term: &Term, state: &State) -> Res<(String, bool)> {
    let mismatch = || outside(format!("mismatched types in loop annotation `{}`", term.text()));
    Ok(match term {
        Term::Int(value) => (value.to_string(), false),
        Term::Bool(value) => (value.to_string(), true),
        Term::Var(name) | Term::Word { name, .. } => {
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
        Term::Ite { cond, then, other } => {
            let ((cond, condition), (then, left), (other, right)) =
                (contract(cond, state)?, contract(then, state)?, contract(other, state)?);
            if !condition || left != right {
                return Err(mismatch());
            }
            (format!("(ite {cond} {then} {other})"), left)
        }
        Term::Round { num, den } => (rounded(num, den, state).ok_or_else(mismatch)??, false),
        Term::Len(_) | Term::At { .. } | Term::Fold { .. } => contract(&ir::expand(term), state)?,
        Term::Select { array, index } => held(array, index, state)?,
        Term::Quant { .. } | Term::Total { .. } => over_positions(term, state)?,
    })
}

impl<'a> Exec<'a> {
    /// Replaces every variable the loop body assigns by a fresh symbol: "any turn of the loop".
    pub(super) fn havoc(&mut self, body: &syn::Block, state: &mut State) -> Vec<(String, String)> {
        let mut assigned = Assigned::default();
        assigned.visit_block(body);
        self.calls += 1;
        let mut shown = Vec::new();
        for (name, value) in state.env.iter_mut().filter(|(name, _)| assigned.touches(name)) {
            let symbol = format!("{name}@{}", self.calls);
            value.smt = smt::name(&symbol);
            self.body.facts.extend(typed(value));
            self.body.fresh.push((symbol, sort_of(value.ty)));
            match element(value.ty) {
                Some((_, most)) => {
                    shown.extend((0..most.min(lists::SHOWN)).map(|at| (lists::at(name, at), smt::select(&value.smt, &at.to_string()))))
                }
                None => shown.push((name.clone(), value.smt.clone())),
            }
        }
        shown
    }

    pub(super) fn invariant(&self, terms: &[Term], state: &State) -> Res<String> {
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

    pub(super) fn loop_check(&mut self, code: &'static str, at: &State, goal: String, detail: String, show: &[(String, String)]) {
        self.body.checks.push(Check { code, show: show.to_vec(), when: at.alive.clone(), goal, detail });
    }

    /// `while` by its invariant: true on entry, kept by every turn, and all that is known afterwards.
    pub(super) fn looping(&mut self, looped: &syn::ExprWhile, state: &mut State) -> Res<()> {
        if self.op.handles_secrets() {
            // Comparing two runs across a loop needs an invariant over both of them.
            return Err(outside("a loop in an operation that handles secrets"));
        }
        let invariants = annotations(&looped.attrs, "invariant", state)?;
        let [measure] = &annotations(&looped.attrs, "decreases", state)?[..] else {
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
        self.loops += 1;
        self.block(&looped.body, &mut turn, false)?;
        self.loops -= 1;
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
}

//! `wrapping op`: an operation over machine words. Its proof is in another theory, so the rules
//! here keep the two apart: what a caller has to establish or decide is said without arithmetic,
//! and means the same on both sides.

use super::*;
use crate::diag::Span;

/// Names, constants, comparisons and logic: a condition that reads the same over words and over integers.
fn plain(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Unary(op, arg) => *op == UnOp::Not && plain(arg),
        ExprKind::Binary(op, lhs, rhs) => !op.is_arithmetic() && !op.is_bitwise() && plain(lhs) && plain(rhs),
        _ => true,
    }
}

impl<'a> Checker<'a> {
    fn unfit(&mut self, at: Span, detail: impl Into<String>) {
        self.errors.push(Diagnostic::new("E0217", detail.into()).at(at));
    }

    /// The base type and the conditions a parameter of plain type brings with it.
    fn brought(&self, home: &'a File, param: &'a Param) -> (Option<Base>, Vec<&'a Expr>) {
        let own = param.ty.refinement.iter();
        match &param.ty.name {
            TypeName::Base(base) => (Some(*base), own.collect()),
            TypeName::Alias(alias) => match self.world.type_def(home, alias) {
                Some((_, def)) => (Some(def.base), def.refinement.iter().chain(own).collect()),
                None => (None, Vec::new()),
            },
        }
    }

    /// Every base type a parameter stands for, and every condition that holds of it.
    fn spread(&self, param: &'a Param) -> (Vec<Base>, Vec<&'a Expr>) {
        let entity = match &param.ty.name {
            TypeName::Alias(alias) => self.world.entity(self.file, alias),
            TypeName::Base(_) => None,
        };
        let Some((home, entity)) = entity else {
            let (base, conditions) = self.brought(self.file, param);
            return (base.into_iter().collect(), conditions);
        };
        let (mut bases, mut conditions): (Vec<Base>, Vec<&Expr>) = (Vec::new(), entity.invariants.iter().collect());
        for leaf in self.world.leaves(home, entity) {
            let (base, own) = self.brought(leaf.home, leaf.field);
            bases.extend(base);
            conditions.extend(own);
            conditions.extend(leaf.within.iter().flat_map(|inner| &inner.entity.invariants));
        }
        (bases, conditions)
    }

    /// An operation over integers that calls a wrapping one: the proofs that compare two runs do not cross.
    fn calls_wrapping(&mut self, file: &'a File, op: &'a Op) {
        let aside = !op.observes.is_empty() || op.inputs.iter().any(|param| param.secret);
        for used in op.uses.iter().filter(|used| aside && self.world.op(file, &used.text).is_some_and(|(_, other)| other.wrapping)) {
            let detail = format!("`{}` is a wrapping operation: one that observes or handles secrets cannot call it", used.text);
            self.unfit(used.span, detail);
        }
    }

    /// What a wrapping operation may be and may ask for.
    pub(super) fn wrapping(&mut self, file: &'a File, op: &'a Op) {
        if !op.wrapping {
            return self.calls_wrapping(file, op);
        }
        let at = op.name.span;
        if op.external
            || !op.effects.is_empty()
            || !op.observes.is_empty()
            || !op.reveals.is_empty()
            || !op.needs.is_empty()
            || !op.grants.is_empty()
        {
            self.unfit(at, "a wrapping operation is a function of its inputs and nothing else: no effects, capabilities or `extern`");
        }
        for used in &op.uses {
            if self.world.op(file, &used.text).is_some_and(|(_, other)| !other.wrapping) {
                self.unfit(
                    used.span,
                    format!("`{}` is not a wrapping operation: a wrapping operation calls only others like it", used.text),
                );
            }
        }
        for param in op.inputs.iter().chain(&op.outputs) {
            let (bases, _) = self.spread(param);
            if param.secret || bases.iter().any(|base| matches!(base, Base::Int(int) if int.signed)) {
                self.unfit(
                    param.name.span,
                    format!("`{}`: a wrapping operation takes and returns unsigned integers and booleans, none secret", param.name.text),
                );
            }
        }
        let asked =
            op.inputs.iter().flat_map(|param| self.spread(param).1).chain(&op.requires).chain(op.errors.iter().map(|case| &case.when));
        let advice = "a caller has to establish it without knowing how words wrap; say it with names, constants and comparisons";
        for expr in asked.filter(|expr| !plain(expr)).collect::<Vec<_>>() {
            self.unfit(expr.span, format!("a condition on the inputs of a wrapping operation computes: {advice}"));
        }
    }
}

//! Lists in the checker: `type X = list of T max N`, and the forms a contract reads one with.

use super::*;
use crate::diag::Span;

/// The most values a list may be declared to hold. The proof does not depend on it; what does is
/// the Rust a list becomes, which holds its values in place and is copied like a number.
pub const MOST: u32 = 1024;

/// The pieces of a bounded form.
pub(super) struct Parts<'e> {
    pub var: &'e str,
    pub from: &'e Expr,
    pub to: &'e Expr,
    pub filter: Option<&'e Expr>,
    pub body: &'e Expr,
}

/// Whether `expr` reads a list at a position that depends on `var`.
fn indexes(expr: &Expr, var: &str) -> bool {
    let names = [var];
    match &expr.kind {
        ExprKind::At { index, .. } => crate::rules::mentions(index, &names) || indexes(index, var),
        ExprKind::Unary(_, arg) | ExprKind::Truncate(arg, _) | ExprKind::RoundTo(arg, _) => indexes(arg, var),
        ExprKind::Binary(_, lhs, rhs) | ExprKind::Round(lhs, rhs) => indexes(lhs, var) || indexes(rhs, var),
        ExprKind::Fold { from, to, filter, body, .. } => [from, to, body].into_iter().chain(filter).any(|part| indexes(part, var)),
        _ => false,
    }
}

impl<'a> Checker<'a> {
    fn list_error(&mut self, at: Span, detail: impl Into<String>) {
        self.errors.push(Diagnostic::new("E0218", detail.into()).at(at));
    }

    pub(super) fn declare_lists(&mut self, file: &'a File) {
        for def in &file.lists {
            if def.max == 0 || def.max > MOST {
                self.list_error(
                    def.name.span,
                    format!("`{}` holds at most {}: a list holds between 1 and {MOST} values", def.name.text, def.max),
                );
            }
            let element = &def.element.ty;
            let TypeName::Alias(alias) = &element.name else {
                let base = self.base_of(element);
                self.refinement(&element.refinement, base.unwrap_or(Base::Bool), &BTreeMap::new());
                continue;
            };
            if self.world.list(file, alias).is_some() {
                self.list_error(element.span, "a list of lists: a list holds plain values or entities");
            } else if self.world.entity(file, alias).is_some() {
                if element.refinement.is_some() {
                    self.list_error(element.span, "`where` cannot refine an entity; state the condition as an invariant of it");
                }
            } else if let Some(base) = self.base_of(element) {
                self.refinement(&element.refinement, base, &BTreeMap::new());
            }
        }
    }

    /// Declares the length and the first position of a parameter that is a list: enough to type every use.
    pub(super) fn list_param(&mut self, param: &Param, scope: &mut BTreeMap<String, Option<Ty>>) -> bool {
        let TypeName::Alias(alias) = &param.ty.name else { return false };
        let Some((home, def)) = self.world.list(self.file, alias) else { return false };
        let name = &param.name.text;
        if param.ty.refinement.is_some() || param.secret {
            self.list_error(param.ty.span, "a list takes no `where` and no `secret`: say it of what the list holds");
        }
        match &mut self.lists {
            Some(lists) => {
                lists.insert(name.clone(), def.max);
            }
            None => self.list_error(
                param.ty.span,
                "a list is a parameter of an ordinary operation: not a field, and not in an `extern`, `wrapping` or `atomic` one",
            ),
        }
        scope.insert(name.clone(), Some(Ty::List));
        let first = format!("{name}.0");
        let leaves = self.world.element(home, def);
        if leaves.iter().any(|leaf| !leaf.path.is_empty()) {
            scope.insert(first.clone(), Some(Ty::Entity));
        }
        for leaf in leaves {
            for inner in &leaf.within {
                scope.insert(format!("{first}.{}", inner.at), Some(Ty::Entity));
            }
            let place = if leaf.path.is_empty() { first.clone() } else { format!("{first}.{}", leaf.path) };
            let ty = match &leaf.field.ty.name {
                TypeName::Base(base) => Some(Ty::of(*base)),
                TypeName::Alias(alias) => self.world.type_def(leaf.home, alias).map(|(_, def)| Ty::of(def.base)),
            };
            scope.insert(place, ty);
        }
        true
    }

    /// The list a form names, if it is one and can be seen from here.
    fn listed(&mut self, list: &str, expr: &Expr, scope: &Scope) -> bool {
        match self.var(list, expr, scope) {
            Some(Ty::List) => true,
            Some(other) => {
                self.errors.push(Diagnostic::new("E0203", format!("`{list}` is {}, not a list", other.name())).at(expr.span));
                false
            }
            None => false,
        }
    }

    pub(super) fn len(&mut self, list: &str, expr: &Expr, scope: &Scope) -> Option<Ty> {
        self.listed(list, expr, scope).then_some(Ty::Int)
    }

    pub(super) fn at(&mut self, list: &str, index: &Expr, field: &str, expr: &Expr, scope: &Scope) -> Option<Ty> {
        self.expect(index, Ty::Int, scope);
        if !self.listed(list, expr, scope) {
            return None;
        }
        let most = self.lists.as_ref().and_then(|lists| lists.get(list)).copied().unwrap_or(MOST);
        if matches!(index.kind, ExprKind::Int(position) if position >= u64::from(most)) {
            self.list_error(index.span, format!("`{list}` holds at most {most} values: its positions are 0 to {}", most - 1));
        }
        let place = if field.is_empty() { format!("{list}.0") } else { format!("{list}.0.{field}") };
        let found = scope.inputs.get(&place).or_else(|| scope.outputs.get(&place)).copied();
        if found.is_none() {
            self.errors.push(Diagnostic::new("E0201", format!("what `{list}` holds has no field `{field}`")).at(expr.span));
        }
        found.flatten()
    }

    pub(super) fn fold(&mut self, kind: Fold, parts: &Parts, expr: &Expr, scope: &Scope) -> Option<Ty> {
        self.expect(parts.from, Ty::Int, scope);
        self.expect(parts.to, Ty::Int, scope);
        if scope.inputs.contains_key(parts.var) || scope.outputs.contains_key(parts.var) {
            self.list_error(expr.span, format!("`{}` is already the name of something else", parts.var));
        }
        if !indexes(parts.body, parts.var) && !parts.filter.is_some_and(|filter| indexes(filter, parts.var)) {
            let detail =
                format!("`{}` is the position of nothing: `{}` ranges over the positions of the lists it reads", parts.var, kind.word());
            self.list_error(expr.span, detail);
        }
        let mut inputs = scope.inputs.clone();
        inputs.insert(parts.var.to_string(), Some(Ty::Int));
        let inner = Scope { inputs: &inputs, outputs: scope.outputs, outputs_visible: scope.outputs_visible, value: scope.value };
        if let Some(filter) = parts.filter {
            self.expect(filter, Ty::Bool, &inner);
        }
        self.expect(parts.body, if kind == Fold::Sum { Ty::Int } else { Ty::Bool }, &inner);
        Some(if matches!(kind, Fold::Sum | Fold::Count) { Ty::Int } else { Ty::Bool })
    }
}

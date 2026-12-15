//! Lists inside a body. A list is a record like any other: a length, `name.len`, and what it
//! holds, `name.0.field`, which is every position at once: an array, in the proof. Reading at a
//! position is one read of the array and writing is one write, whatever the position and the size.

use super::expr::variable;
use super::records::record;
use super::*;

const SIZE: IntType = IntType { bits: 64, signed: false };

/// How many positions of a list a counterexample shows.
pub(super) const SHOWN: u32 = 8;

fn join(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(".")
}

/// The name a counterexample gives to one position of what a list holds: `brood.0.age` at 3 is `brood.3.age`.
pub(super) fn at(name: &str, position: u32) -> String {
    match name.split_once(".0") {
        Some((list, rest)) => format!("{list}.{position}{rest}"),
        None => name.to_string(),
    }
}

/// `list[index]` under any number of `.field`: the indexing, and the fields after it.
pub(super) fn place(expr: &Expr) -> Option<(&syn::ExprIndex, String)> {
    match expr {
        Expr::Paren(inner) => place(&inner.expr),
        Expr::Index(index) => Some((index, String::new())),
        Expr::Field(field) => place(&field.base).map(|(index, inner)| (index, join(&[&inner, &show(&field.member)]))),
        _ => None,
    }
}

/// What a list holds, or a field of it: one array per plain value.
fn held(list: &str, inner: &str, state: &State) -> Option<Fields> {
    let name = join(&[list, "0", inner]);
    match state.env.iter().rev().find(|(known, _)| *known == name) {
        Some((_, value)) => Some(vec![(String::new(), value.clone())]),
        None => record(&name, state),
    }
}

fn length(list: &str, state: &State) -> Res<Value> {
    let name = format!("{list}.len");
    let found = state.env.iter().rev().find(|(known, _)| *known == name);
    found.map(|(_, value)| value.clone()).ok_or_else(|| outside(format!("`{list}` is not a list in scope")))
}

impl<'a> Exec<'a> {
    /// What a list type holds, by field, as arrays: from the signatures in sight.
    fn list_type(&self, path: &str) -> Option<Vec<(String, Ty)>> {
        let in_sight = std::iter::once(self.op).chain(&self.op.uses);
        let vars = in_sight.flat_map(|op| op.inputs.iter().chain(&op.outputs));
        let mut fields: Vec<(String, Ty)> = Vec::new();
        for (var, part) in vars.filter_map(|var| var.part.as_ref().map(|part| (var, part))) {
            if !var.many() || rustgen::entity_path(self.op.module(), &part.entity) != path {
                continue;
            }
            if !fields.iter().any(|(seen, _)| *seen == part.field) {
                fields.push((part.field.clone(), var_ty(var)));
            }
        }
        (!fields.is_empty()).then_some(fields)
    }

    /// `Brood::new()`: no values, and every position zero.
    pub(super) fn empty_list(&self, call: &syn::ExprCall) -> Option<Fields> {
        let path = show(&call.func).replace(' ', "");
        let fields = self.list_type(path.strip_suffix("::new").filter(|_| call.args.is_empty())?)?;
        let zero = |ty: &Ty| match ty {
            Ty::Bools(_) => "((as const (Array Int Bool)) false)",
            _ => "((as const (Array Int Int)) 0)",
        };
        let mut list = vec![("len".to_string(), Value { smt: "0".to_string(), ty: Ty::Int(SIZE) })];
        list.extend(fields.iter().map(|(field, ty)| (field.clone(), Value { smt: zero(ty).to_string(), ty: *ty })));
        Some(list)
    }

    /// `list.len()`
    pub(super) fn list_len(&self, call: &syn::ExprMethodCall, state: &State) -> Option<Value> {
        let list = show(&call.receiver).replace(' ', "");
        (call.method == "len" && call.args.is_empty()).then(|| length(&list, state).ok()).flatten()
    }

    /// The list and the position of an indexing, with the proof that the position exists.
    fn position(&mut self, index: &syn::ExprIndex, state: &mut State) -> Res<(String, String)> {
        let list = show(&index.expr).replace(' ', "");
        let length = length(&list, state)?;
        let at = self.eval(&index.index, state)?;
        let at = fit(&at, Ty::Int(SIZE), &show(&index.index))?.smt;
        let detail = format!("`{}` may be past the end of the list", show(index));
        self.check(state, format!("(< {at} {})", length.smt), detail);
        Ok((list, at))
    }

    /// `list[i]` or `list[i].field`: one read of each array.
    pub(super) fn read(&mut self, index: &syn::ExprIndex, inner: &str, state: &mut State) -> Res<Fields> {
        let (list, at) = self.position(index, state)?;
        let missing = || outside(format!("`{}` holds nothing called `{inner}`", show(&index.expr)));
        let mut read = held(&list, inner, state).ok_or_else(missing)?;
        for (_, value) in &mut read {
            let (ty, _) = element(value.ty).ok_or_else(missing)?;
            *value = Value { smt: smt::select(&value.smt, &at), ty };
        }
        Ok(read)
    }

    /// `list[i] = value`, or to a field of it: one write to each array.
    pub(super) fn write(&mut self, index: &syn::ExprIndex, inner: &str, fields: Fields, state: &mut State) -> Res<()> {
        let (list, at) = self.position(index, state)?;
        self.store(&list, inner, &at, fields, state)
    }

    fn store(&mut self, list: &str, inner: &str, at: &str, fields: Fields, state: &mut State) -> Res<()> {
        for (field, value) in &fields {
            let name = join(&[list, "0", inner, field]);
            let nothing = || outside(format!("`{list}` holds nothing called `{}`", join(&[inner, field])));
            let old = variable(&name, state, false).map_err(|_| nothing())?;
            let (ty, _) = element(old.ty).ok_or_else(nothing)?;
            let new = fit(value, ty, &name)?;
            self.assign_named(&name, Value { smt: format!("(store {} {at} {})", old.smt, new.smt), ty: old.ty }, state)?;
        }
        Ok(())
    }

    /// `list.push(value)`: the value goes where the length points, and the length moves on.
    pub(super) fn push(&mut self, call: &syn::ExprMethodCall, state: &mut State) -> Res<()> {
        let list = show(&call.receiver).replace(' ', "");
        let [value] = call.args.iter().collect::<Vec<_>>()[..] else { return Err(outside(format!("`{}`", show(call)))) };
        let fields = self.any(value, state)?;
        let length = length(&list, state)?;
        let holds = held(&list, "", state).unwrap_or_default();
        let most = holds.iter().find_map(|(_, value)| element(value.ty)).map_or(0, |(_, most)| most);
        self.check(state, format!("(< {} {most})", length.smt), format!("`{}` may not fit: the list holds at most {most}", show(call)));
        self.store(&list, "", &length.smt, fields, state)?;
        self.assign_named(&format!("{list}.len"), Value { smt: format!("(+ {} 1)", length.smt), ty: length.ty }, state)
    }
}

//! Lists inside a body. A list is a record like any other: a length and the values of every
//! position, named `name.len` and `name.3.field`. Reading or writing at a position that is not a
//! constant touches every position, each under "if this is the one".

use super::expr::variable;
use super::records::record;
use super::*;

const SIZE: IntType = IntType { bits: 64, signed: false };

fn join(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(".")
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

/// What a list holds at one position, or under a field of it.
fn held(list: &str, at: usize, inner: &str, state: &State) -> Option<Fields> {
    let name = join(&[list, &at.to_string(), inner]);
    match state.env.iter().rev().find(|(known, _)| *known == name) {
        Some((_, value)) => Some(vec![(String::new(), value.clone())]),
        None => record(&name, state),
    }
}

fn positions(list: &str, state: &State) -> usize {
    (0..).find(|at| held(list, *at, "", state).is_none()).unwrap_or(0)
}

fn length(list: &str, state: &State) -> Res<Value> {
    let name = format!("{list}.len");
    let found = state.env.iter().rev().find(|(known, _)| *known == name);
    found.map(|(_, value)| value.clone()).ok_or_else(|| outside(format!("`{list}` is not a list in scope")))
}

impl<'a> Exec<'a> {
    /// The fields one position of a list type has, with their types, and how many positions: from the signatures in sight.
    fn list_type(&self, path: &str) -> Option<(u32, Vec<(String, Ty)>)> {
        let in_sight = std::iter::once(self.op).chain(&self.op.uses);
        let vars = in_sight.flat_map(|op| op.inputs.iter().chain(&op.outputs));
        let mut found = None;
        let mut fields: Vec<(String, Ty)> = Vec::new();
        for (var, part) in vars.filter_map(|var| var.part.as_ref().map(|part| (var, part))) {
            if part.positions == 0 || rustgen::entity_path(self.op.module(), &part.entity) != path {
                continue;
            }
            found = Some(part.positions);
            let first = part.field.strip_prefix('0').map(|rest| rest.trim_start_matches('.'));
            if let Some(field) = first.filter(|field| !fields.iter().any(|(seen, _)| seen == field)) {
                fields.push((field.to_string(), var_ty(var)));
            }
        }
        found.map(|positions| (positions, fields))
    }

    /// `Brood::new()`: no values, and every position zero.
    pub(super) fn empty_list(&self, call: &syn::ExprCall) -> Option<Fields> {
        let path = show(&call.func).replace(' ', "");
        let (positions, fields) = self.list_type(path.strip_suffix("::new").filter(|_| call.args.is_empty())?)?;
        let zero = |ty: &Ty| Value { smt: if *ty == Ty::Bool { "false" } else { "0" }.to_string(), ty: *ty };
        let mut list = vec![("len".to_string(), Value { smt: "0".to_string(), ty: Ty::Int(SIZE) })];
        for at in 0..positions {
            list.extend(fields.iter().map(|(field, ty)| (join(&[&at.to_string(), field]), zero(ty))));
        }
        Some(list)
    }

    /// `list.len()`
    pub(super) fn list_len(&self, call: &syn::ExprMethodCall, state: &State) -> Option<Value> {
        let list = show(&call.receiver).replace(' ', "");
        (call.method == "len" && call.args.is_empty()).then(|| length(&list, state).ok()).flatten()
    }

    /// The list and the position of an indexing, with the proof that the position exists.
    fn position(&mut self, index: &syn::ExprIndex, state: &mut State) -> Res<(String, usize, String)> {
        let list = show(&index.expr).replace(' ', "");
        let length = length(&list, state)?;
        let at = self.eval(&index.index, state)?;
        let at = fit(&at, Ty::Int(SIZE), &show(&index.index))?.smt;
        let detail = format!("`{}` may be past the end of the list", show(index));
        self.check(state, format!("(< {at} {})", length.smt), detail);
        Ok((list.clone(), positions(&list, state), at))
    }

    /// `list[i]` or `list[i].field`: the value at each position, under "if `i` is this one".
    pub(super) fn read(&mut self, index: &syn::ExprIndex, inner: &str, state: &mut State) -> Res<Fields> {
        let (list, positions, at) = self.position(index, state)?;
        let missing = || outside(format!("`{}` holds nothing called `{inner}`", show(&index.expr)));
        let mut read = held(&list, positions.saturating_sub(1), inner, state).ok_or_else(missing)?;
        for position in (0..positions.saturating_sub(1)).rev() {
            let here = held(&list, position, inner, state).ok_or_else(missing)?;
            for (field, value) in &mut read {
                let found = here.iter().find(|(known, _)| known == field).ok_or_else(missing)?;
                value.smt = ite(&format!("(= {at} {position})"), &found.1.smt, &value.smt);
            }
        }
        Ok(read)
    }

    /// `list[i] = value`, or to a field of it: every position takes the value if it is the one.
    pub(super) fn write(&mut self, index: &syn::ExprIndex, inner: &str, fields: Fields, state: &mut State) -> Res<()> {
        let (list, positions, at) = self.position(index, state)?;
        self.store(&list, positions, inner, &format!("(= {at} {{}})"), fields, state)
    }

    fn store(&mut self, list: &str, positions: usize, inner: &str, chosen: &str, fields: Fields, state: &mut State) -> Res<()> {
        for position in 0..positions {
            let here = chosen.replace("{}", &position.to_string());
            for (field, value) in &fields {
                let name = join(&[list, &position.to_string(), inner, field]);
                let old = variable(&name, state, false)
                    .map_err(|_| outside(format!("`{list}` holds nothing called `{}`", join(&[inner, field]))))?;
                let new = fit(value, old.ty, &name)?;
                self.assign_named(&name, Value { smt: ite(&here, &new.smt, &old.smt), ty: old.ty }, state)?;
            }
        }
        Ok(())
    }

    /// `list.push(value)`: the value goes where the length points, and the length moves on.
    pub(super) fn push(&mut self, call: &syn::ExprMethodCall, state: &mut State) -> Res<()> {
        let list = show(&call.receiver).replace(' ', "");
        let [value] = call.args.iter().collect::<Vec<_>>()[..] else { return Err(outside(format!("`{}`", show(call)))) };
        let fields = self.any(value, state)?;
        let length = length(&list, state)?;
        let positions = positions(&list, state);
        self.check(
            state,
            format!("(< {} {positions})", length.smt),
            format!("`{}` may not fit: the list holds at most {positions}", show(call)),
        );
        self.store(&list, positions, "", &format!("(= {} {{}})", length.smt), fields, state)?;
        self.assign_named(&format!("{list}.len"), Value { smt: format!("(+ {} 1)", length.smt), ty: length.ty }, state)
    }
}

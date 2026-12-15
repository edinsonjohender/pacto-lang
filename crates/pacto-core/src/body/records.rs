//! Entities inside a body. A record is not one value: it is a set of variables named `name.field`.
//!
//! The proof is structural (fields are matched by name); rustc, the second verifier, checks that
//! every record has the type its position asks for.

use super::*;

/// The fields of a record, by field name. A scalar is a single field with an empty name.
pub(super) type Fields = Vec<(String, Value)>;

/// The record variable `name`, if one is in scope: its latest fields.
pub(super) fn record(name: &str, state: &State) -> Option<Fields> {
    let prefix = format!("{name}.");
    let mut fields: Fields = Vec::new();
    for (known, value) in state.env.iter().rev() {
        if let Some(field) = known.strip_prefix(&prefix).filter(|field| !fields.iter().any(|(seen, _)| seen == field)) {
            fields.push((field.to_string(), value.clone()));
        }
    }
    (!fields.is_empty()).then_some(fields)
}

/// A value that has to be a number or a boolean.
pub(super) fn scalar(fields: Fields, text: &str) -> Res<Value> {
    single(fields).map_err(|_| outside(format!("`{text}` is a record where a number or a boolean is expected")))
}

/// The plain value, or the record back if it is one.
pub(super) fn single(mut fields: Fields) -> Result<Value, Fields> {
    match fields.len() {
        1 if fields[0].0.is_empty() => Ok(fields.remove(0).1),
        _ => Err(fields),
    }
}

/// Names a record under a new variable.
pub(super) fn bind_record(name: &str, fields: Fields, state: &mut State) {
    for (field, value) in fields {
        state.env.push((if field.is_empty() { name.to_string() } else { format!("{name}.{field}") }, value));
    }
}

/// The value of the field `var` stands for, taken from a record and given the declared type.
pub(super) fn field_of(fields: &Fields, var: &ir::Var, text: &str) -> Res<Value> {
    let name = var.part.as_ref().map_or("", |part| part.field.as_str());
    let found = fields.iter().find(|(known, _)| known == name);
    let (_, value) = found.ok_or_else(|| outside(format!("`{text}` has no field `{name}`")))?;
    fit(value, var_ty(var), text)
}

impl<'a> Exec<'a> {
    /// The fields of the entity a literal names, with their types, from the signatures in sight.
    fn declared(&self, path: &str) -> Option<Vec<(String, Ty)>> {
        let in_sight = std::iter::once(self.op).chain(&self.op.uses);
        let vars = in_sight.flat_map(|op| op.inputs.iter().chain(&op.outputs));
        let is = |entity: &str| rustgen::entity_path(self.op.module(), entity) == path;
        let mut fields: Vec<(String, Ty)> = Vec::new();
        for (var, part) in vars.filter_map(|var| var.part.as_ref().map(|part| (var, part))) {
            // The entity may be the parameter's own, or one held inside it: then the field is what follows its place.
            let inside =
                part.within.iter().find(|inner| is(&inner.entity)).and_then(|inner| part.field.strip_prefix(&format!("{}.", inner.at)));
            let Some(field) = inside.or_else(|| is(&part.entity).then_some(part.field.as_str())) else { continue };
            if !fields.iter().any(|(seen, _)| seen == field) {
                // An entity held in a list is declared by what the list holds: one value of it has the type of a position.
                fields.push((field.to_string(), element(var_ty(var)).map_or(var_ty(var), |(ty, _)| ty)));
            }
        }
        (!fields.is_empty()).then_some(fields)
    }

    /// Whether an expression has a record as its value. Decided without evaluating anything.
    pub(super) fn is_record(&self, expr: &Expr, state: &State) -> bool {
        match expr {
            Expr::Paren(inner) => self.is_record(&inner.expr, state),
            Expr::Struct(_) => true,
            Expr::Path(_) | Expr::Field(_) => record(&show(expr).replace(' ', ""), state).is_some(),
            Expr::Call(call) if self.empty_list(call).is_some() => true,
            Expr::Call(call) => self.callee(call).is_some_and(|op| matches!(&ir::slots(&op.outputs)[..], [slot] if slot.entity.is_some())),
            _ => false,
        }
    }

    /// The value of any expression: a record, or a plain value as a single unnamed field.
    pub(super) fn any(&mut self, expr: &Expr, state: &mut State) -> Res<Fields> {
        let missing = |what: &str| outside(format!("{what} without a value used as a value"));
        if let Some((index, inner)) = lists::place(expr) {
            return self.read(index, &inner, state);
        }
        match expr {
            Expr::Paren(inner) => self.any(&inner.expr, state),
            Expr::If(branch) => self.branch(branch, state)?.ok_or_else(|| missing("`if`")),
            Expr::Block(inner) => self.block(&inner.block, state, false)?.ok_or_else(|| missing("block")),
            Expr::Match(matched) => self.matching(matched, state, false)?.ok_or_else(|| missing("`match`")),
            record if self.is_record(record, state) => self.fields(record, state),
            plain => Ok(vec![(String::new(), self.eval(plain, state)?)]),
        }
    }

    /// The fields of an expression that is a record on sight: a literal, a variable or a call.
    fn fields(&mut self, expr: &Expr, state: &mut State) -> Res<Fields> {
        match expr {
            Expr::Paren(inner) => self.fields(&inner.expr, state),
            Expr::Struct(literal) => self.literal(literal, state),
            Expr::Path(_) | Expr::Field(_) => {
                let name = show(expr).replace(' ', "");
                record(&name, state).ok_or_else(|| outside(format!("`{name}` is not a record")))
            }
            Expr::Call(call) if self.empty_list(call).is_some() => Ok(self.empty_list(call).unwrap_or_default()),
            Expr::Call(call) => match self.call(call, state)?.plain()? {
                [one] => Ok(one.clone()),
                many => Err(outside(format!("`{}` returns {} values; bind them with `let (a, b) = ..`", show(call), many.len()))),
            },
            other => Err(outside(format!("`{}` where a record is expected", show(other)))),
        }
    }

    /// `Name { field: value, ..rest }`: every declared field, from the literal or from `rest`.
    fn literal(&mut self, literal: &syn::ExprStruct, state: &mut State) -> Res<Fields> {
        let path = show(&literal.path).replace(' ', "");
        let declared = self.declared(&path).ok_or_else(|| outside(format!("`{path}` is not an entity this operation handles")))?;
        let rest = match &literal.rest {
            Some(rest) => self.any(rest, state)?,
            None => Vec::new(),
        };
        // Each field written is evaluated once: it may be a record, and then it gives several values.
        let mut given: Vec<(String, Fields)> = Vec::new();
        for field in &literal.fields {
            given.push((show(&field.member), self.any(&field.expr, state)?));
        }
        let mut fields = Vec::new();
        for (name, ty) in declared {
            let (head, inner) = name.split_once('.').unwrap_or((&name, ""));
            let value = match given.iter().find(|(written, _)| written == head) {
                Some((_, values)) => {
                    let found = values.iter().find(|(known, _)| known == inner);
                    fit(&found.ok_or_else(|| outside(format!("`{path}` literal: `{head}` has no `{inner}`")))?.1, ty, &name)?
                }
                None => {
                    let inherited = rest.iter().find(|(known, _)| *known == name);
                    inherited.ok_or_else(|| outside(format!("`{path}` literal without field `{name}`")))?.1.clone()
                }
            };
            fields.push((name, value));
        }
        Ok(fields)
    }

    /// Assigns a whole record to a record variable, field by field.
    pub(super) fn assign_record(&mut self, target: &Expr, fields: Fields, state: &mut State) -> Res<()> {
        if let Some((index, inner)) = lists::place(target) {
            return self.write(index, &inner, fields, state);
        }
        let name = show(target).replace(' ', "");
        for (field, value) in fields {
            self.assign_named(&format!("{name}.{field}"), value, state)?;
        }
        Ok(())
    }

    /// One argument or one returned value per parameter of a signature, flattened to its variables.
    pub(super) fn flatten(&mut self, exprs: &[&Expr], vars: &[ir::Var], state: &mut State) -> Res<Vec<String>> {
        let mut values = Vec::new();
        for (expr, slot) in exprs.iter().zip(ir::slots(vars)) {
            let text = show(expr);
            if slot.entity.is_none() {
                let value = self.eval(expr, state)?;
                values.push(fit(&value, var_ty(slot.vars[0]), &text)?.smt);
                continue;
            }
            let fields = self.any(expr, state)?;
            for var in slot.vars {
                values.push(field_of(&fields, var, &text)?.smt);
            }
        }
        Ok(values)
    }
}

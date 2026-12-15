//! Lists in the IR. A list is not one value: it is a length and one variable per plain value it
//! holds, each standing for every position at once: an array, in the proof. What a contract says of
//! every position is one formula with a quantifier, whatever the size of the list.

use super::entities::{inner_invariants, invariants, leaf_var, within};
use super::*;

pub(super) fn list(world: &World, file: &ast::File, def: &ast::ListDef) -> List {
    let element = match &def.element.ty.name {
        ast::TypeName::Alias(alias) => match world.entity(file, alias) {
            Some((home, entity)) => format!("{}.{}", home.module.text, entity.name.text),
            None => world.type_def(file, alias).map_or_else(String::new, |(_, ty)| ty.base.name()),
        },
        ast::TypeName::Base(base) => base.name(),
    };
    List { id: format!("{}.{}", file.module.text, def.name.text), name: def.name.text.clone(), element, max: def.max }
}

/// The position a condition on what a list holds speaks of: every one.
const EACH: &str = "at";

/// A condition on the first position, said of any: `brood.0.age` becomes `brood[at].age`.
fn anywhere(term: &Term, slot: &str, max: u32, vars: &[Var]) -> Term {
    let first = format!("{slot}.0");
    match term {
        Term::Var(name) => match name.strip_prefix(&first).filter(|rest| rest.is_empty() || rest.starts_with('.')) {
            Some(rest) => Term::At {
                list: slot.to_string(),
                index: Box::new(Term::Var(EACH.to_string())),
                field: rest.trim_start_matches('.').to_string(),
                positions: max,
                boolean: vars.iter().any(|var| var.name == *name && var.ty == Base::Bool),
            },
            None => term.clone(),
        },
        other => map(other, &|inner| anywhere(inner, slot, max, vars)),
    }
}

/// What a list holds, as variables: one per plain value, each standing for every position at once.
/// They are named as the first position is, `brood.0.age`. What the type says of a value is said
/// of every position the list reaches.
fn held(world: &World, home: &ast::File, def: &ast::ListDef, parent: &str, slot: &str) -> Vec<Var> {
    let named = |field: &str| if field.is_empty() { format!("{slot}.0") } else { format!("{slot}.0.{field}") };
    let parent = format!("{parent}.0");
    let leaves = world.element(home, def);
    let plain = |leaf: &crate::world::Leaf| match leaf.path.is_empty() {
        true => Var { id: parent.clone(), ..scalar(world, leaf.home, &parent, leaf.field, &named("")) },
        false => leaf_var(world, leaf, &parent, &named),
    };
    let mut vars: Vec<Var> = leaves.iter().map(plain).collect();
    let entity = match &def.element.ty.name {
        ast::TypeName::Alias(alias) => world.entity(home, alias),
        ast::TypeName::Base(_) => None,
    };
    if let Some((_, entity)) = entity {
        vars[0].refinements.extend(invariants(&parent, entity, &named));
        inner_invariants(&leaves, &mut vars, &parent, &named);
    }
    let plain = vars.clone();
    for (var, leaf) in vars.iter_mut().zip(&leaves) {
        for clause in &mut var.refinements {
            clause.term = Term::Fold {
                kind: Fold::All,
                var: EACH.to_string(),
                from: Box::new(Term::Int(0)),
                to: Box::new(Term::Len(slot.to_string())),
                filter: None,
                body: Box::new(anywhere(&clause.term, slot, def.max, &plain)),
                positions: def.max,
            };
            clause.text = clause.term.text();
        }
        let mut inside: Vec<Nested> = Vec::new();
        if let Some((file, entity)) = entity {
            inside.push(Nested { at: "0".to_string(), entity: format!("{}.{}", file.module.text, entity.name.text) });
        }
        inside.extend(within(leaf).into_iter().map(|inner| Nested { at: format!("0.{}", inner.at), ..inner }));
        let field = if leaf.path.is_empty() { "0".to_string() } else { format!("0.{}", leaf.path) };
        var.part = Some(Part { slot: slot.to_string(), entity: String::new(), field, within: inside, positions: def.max });
    }
    vars
}

/// A parameter that is a list: its length, then what it holds.
pub(super) fn vars(world: &World, home: &ast::File, def: &ast::ListDef, op_id: &str, slot: &str) -> Vec<Var> {
    let id = format!("{}.{}", home.module.text, def.name.text);
    let parent = format!("{op_id}.{slot}");
    let fits = Term::bin(BinOp::Le, Term::Len(slot.to_string()), Term::Int(u64::from(def.max)));
    let fits = Clause { id: format!("{parent}.len.where.0"), text: fits.text(), term: fits, span: def.name.span };
    let part = Part { slot: slot.to_string(), entity: String::new(), field: "len".to_string(), within: Vec::new(), positions: def.max };
    let length = Var {
        id: format!("{parent}.len"),
        name: format!("{slot}.len"),
        ty: Base::Int(ast::IntType { bits: 64, signed: false }),
        refinements: vec![fits],
        part: Some(part),
        secret: false,
        word: false,
    };
    let mut vars = vec![length];
    vars.extend(held(world, home, def, &parent, slot));
    for part in vars.iter_mut().filter_map(|var| var.part.as_mut()) {
        part.entity.clone_from(&id);
    }
    vars
}

/// The list terms of an expression. What they need to know of their lists is filled in by `resolve`.
pub(super) fn term(expr: &ast::Expr, subject: &str) -> Term {
    let lower = |part: &ast::Expr| Box::new(super::term(part, subject));
    match &expr.kind {
        ExprKind::Len(list) => Term::Len(list.clone()),
        ExprKind::At { list, index, field } => {
            Term::At { list: list.clone(), index: lower(index), field: field.clone(), positions: 0, boolean: false }
        }
        ExprKind::Fold { kind, var, from, to, filter, body } => Term::Fold {
            kind: *kind,
            var: var.clone(),
            from: lower(from),
            to: lower(to),
            filter: filter.as_ref().map(|filter| lower(filter)),
            body: lower(body),
            positions: 0,
        },
        _ => unreachable!("only the list forms come here"),
    }
}

/// Fills in what every list term needs from the variables in sight: `known` says whether a name is
/// a variable and, if so, whether it is a boolean and how many positions its list has at most.
/// Answers the most positions read.
pub fn resolve(term: &mut Term, known: &dyn Fn(&str) -> Option<(bool, u32)>) -> Result<u32, String> {
    match term {
        Term::Len(list) => known(&format!("{list}.len")).map(|_| 0).ok_or_else(|| format!("`{list}` is not a list in scope")),
        Term::At { list, index, field, positions, boolean } => {
            let place = if field.is_empty() { format!("{list}.0") } else { format!("{list}.0.{field}") };
            (*boolean, *positions) =
                known(&place).ok_or_else(|| format!("`{list}` is not a list in scope, or what it holds has no `{field}`"))?;
            Ok(resolve(index, known)?.max(*positions))
        }
        Term::Fold { var, from, to, filter, body, positions, .. } => {
            let outer = resolve(from, known)?.max(resolve(to, known)?);
            let inner = |name: &str| if name == var { Some((false, 0)) } else { known(name) };
            let filtered = filter.as_mut().map_or(Ok(0), |filter| resolve(filter, &inner))?;
            *positions = resolve(body, &inner)?.max(filtered);
            Ok(outer.max(*positions))
        }
        Term::Un { arg, .. } => resolve(arg, known),
        Term::Bin { lhs, rhs, .. } => Ok(resolve(lhs, known)?.max(resolve(rhs, known)?)),
        Term::Ite { cond, then, other } => Ok(resolve(cond, known)?.max(resolve(then, known)?).max(resolve(other, known)?)),
        Term::Round { num, den } => Ok(resolve(num, known)?.max(resolve(den, known)?)),
        Term::Int(_) | Term::Bool(_) | Term::Var(_) | Term::Word { .. } => Ok(0),
        Term::Select { .. } | Term::Quant { .. } | Term::Total { .. } => unreachable!("a term is unfolded last"),
    }
}

/// An operation with the list terms of its own clauses resolved against its own variables.
pub(super) fn resolved(mut op: Operation) -> Operation {
    let most = |var: &Var| var.part.as_ref().map_or(0, |part| part.positions);
    let vars: Vec<(String, (bool, u32))> =
        op.inputs.iter().chain(&op.outputs).map(|var| (var.name.clone(), (var.ty == Base::Bool, most(var)))).collect();
    if !vars.iter().any(|(_, (_, most))| *most > 0) {
        return op;
    }
    let known = |name: &str| vars.iter().find(|(known, _)| known == name).map(|(_, found)| *found);
    let cases = op.errors.iter_mut().map(|case| &mut case.when);
    for clause in op.requires.iter_mut().chain(&mut op.ensures).chain(&mut op.never).chain(cases) {
        // The checker has seen every list a clause names.
        resolve(&mut clause.term, &known).expect("a clause names lists of its operation");
    }
    op
}

/// `term` with the position `var` under another name.
fn named(term: &Term, var: &str, name: &str) -> Term {
    match term {
        Term::Var(found) if found == var => Term::Var(name.to_string()),
        other => map(other, &|inner| named(inner, var, name)),
    }
}

/// The same term with `each` applied to the terms directly inside it.
fn map(term: &Term, each: &dyn Fn(&Term) -> Term) -> Term {
    let boxed = |inner: &Term| Box::new(each(inner));
    match term {
        Term::Un { op, arg } => Term::Un { op: *op, arg: boxed(arg) },
        Term::Bin { op, lhs, rhs } => Term::bin(*op, each(lhs), each(rhs)),
        Term::At { list, index, field, positions, boolean } => {
            Term::At { list: list.clone(), index: boxed(index), field: field.clone(), positions: *positions, boolean: *boolean }
        }
        Term::Fold { kind, var, from, to, filter, body, positions } => Term::Fold {
            kind: *kind,
            var: var.clone(),
            from: boxed(from),
            to: boxed(to),
            filter: filter.as_ref().map(|filter| boxed(filter)),
            body: boxed(body),
            positions: *positions,
        },
        Term::Ite { cond, then, other } => Term::ite(each(cond), each(then), each(other)),
        Term::Round { num, den } => Term::Round { num: boxed(num), den: boxed(den) },
        Term::Select { array, index } => Term::Select { array: array.clone(), index: boxed(index) },
        Term::Quant { all, var, body, triggers } => {
            Term::Quant { all: *all, var: var.clone(), body: boxed(body), triggers: triggers.iter().map(each).collect() }
        }
        Term::Total { var, from, to, body } => Term::Total { var: var.clone(), from: boxed(from), to: boxed(to), body: boxed(body) },
        leaf => leaf.clone(),
    }
}

/// The name a position takes in the proof: no variable of an operation or of a body can have it.
fn bound(var: &str) -> String {
    format!("{var}?")
}

/// The reads at exactly the position `var`, anywhere in a term: what a quantifier is triggered by.
fn reads(term: &Term, var: &str, found: &mut Vec<Term>) {
    match term {
        Term::Select { index, .. } => {
            if **index == Term::Var(var.to_string()) && !found.contains(term) {
                found.push(term.clone());
            }
            reads(index, var, found);
        }
        Term::Un { arg, .. } => reads(arg, var, found),
        Term::Bin { lhs, rhs, .. } | Term::Round { num: lhs, den: rhs } => [lhs, rhs].into_iter().for_each(|part| reads(part, var, found)),
        Term::Ite { cond, then, other } => [cond, then, other].into_iter().for_each(|part| reads(part, var, found)),
        Term::Quant { body, .. } => reads(body, var, found),
        Term::Total { from, to, body, .. } => [from, to, body].into_iter().for_each(|part| reads(part, var, found)),
        _ => {}
    }
}

/// `all` and `any`: one formula about every position, whatever the size of the list.
fn every(term: &Term) -> Term {
    let Term::Fold { kind, var, from, to, filter, body, .. } = term else { unreachable!("called on a bounded form") };
    let name = bound(var);
    let here = Term::Var(name.clone());
    let mut inside = Term::bin(BinOp::And, Term::bin(BinOp::Le, expand(from), here.clone()), Term::bin(BinOp::Lt, here, expand(to)));
    if let Some(filter) = filter {
        inside = Term::bin(BinOp::And, inside, expand(&named(filter, var, &name)));
    }
    let body = expand(&named(body, var, &name));
    let body = Term::bin(if *kind == Fold::All { BinOp::Implies } else { BinOp::And }, inside, body);
    let mut triggers = Vec::new();
    reads(&body, &name, &mut triggers);
    Term::Quant { all: *kind == Fold::All, var: name, body: Box::new(body), triggers }
}

/// The larger of a term and zero, and the smaller of a term and a length.
fn clamped(from: &Term, to: &Term, length: &Term) -> (Term, Term) {
    let from = match expand(from) {
        Term::Int(from) => Term::Int(from),
        from => Term::ite(Term::bin(BinOp::Ge, from.clone(), Term::Int(0)), from, Term::Int(0)),
    };
    let to = match expand(to) {
        to if to == *length => to,
        to => Term::ite(Term::bin(BinOp::Le, to.clone(), length.clone()), to, length.clone()),
    };
    (from, to)
}

/// `sum` and `count`: a total the solver knows by its definition, one position at a time, and by
/// what is true of any total. A sum of what a list holds, as it is, is the total of the list itself
/// between the ends that fall inside it; anything else is the total of what the form says of a position.
fn total(term: &Term) -> Term {
    let Term::Fold { kind, var, from, to, filter, body, .. } = term else { unreachable!("called on a bounded form") };
    let name = bound(var);
    if let (Fold::Sum, None, Term::At { list, index, field, boolean: false, .. }) = (kind, filter, &**body) {
        if **index == Term::Var(var.clone()) {
            let array = if field.is_empty() { format!("{list}.0") } else { format!("{list}.0.{field}") };
            let (from, to) = clamped(from, to, &Term::Var(format!("{list}.len")));
            let body = Term::Select { array, index: Box::new(Term::Var(name.clone())) };
            return Term::Total { var: name, from: Box::new(from), to: Box::new(to), body: Box::new(body) };
        }
    }
    let body = expand(&named(body, var, &name));
    let filter = filter.as_ref().map(|filter| expand(&named(filter, var, &name)));
    let adds = match (kind, filter) {
        (Fold::Sum, Some(filter)) => Term::ite(filter, body, Term::Int(0)),
        (Fold::Sum, None) => body,
        (_, Some(filter)) => Term::ite(Term::bin(BinOp::And, filter, body), Term::Int(1), Term::Int(0)),
        (_, None) => Term::ite(body, Term::Int(1), Term::Int(0)),
    };
    Term::Total { var: name, from: Box::new(expand(from)), to: Box::new(expand(to)), body: Box::new(adds) }
}

/// The same term without lists: over the length and what the list holds, read at a position.
/// A read at or past the length, or before the first position, is zero, or false.
pub fn expand(term: &Term) -> Term {
    match term {
        Term::Len(list) => Term::Var(format!("{list}.len")),
        Term::At { list, index, field, boolean, .. } => {
            let array = if field.is_empty() { format!("{list}.0") } else { format!("{list}.0.{field}") };
            let nothing = if *boolean { Term::Bool(false) } else { Term::Int(0) };
            let index = expand(index);
            let below = Term::bin(BinOp::Lt, index.clone(), Term::Var(format!("{list}.len")));
            let inside = match index {
                Term::Int(_) => below,
                _ => Term::bin(BinOp::And, Term::bin(BinOp::Le, Term::Int(0), index.clone()), below),
            };
            Term::ite(inside, Term::Select { array, index: Box::new(index) }, nothing)
        }
        Term::Fold { kind: Fold::Sum | Fold::Count, .. } => total(term),
        Term::Fold { .. } => every(term),
        other => map(other, &expand),
    }
}

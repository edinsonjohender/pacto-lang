//! Lists in the IR. A list is not one value: it is a length and one variable per plain value at
//! each position, and what a contract says of it unfolds into a formula over those. No quantifier.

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

/// The variables of one position. What is said of a value holds only if the list reaches that far.
fn position(world: &World, home: &ast::File, def: &ast::ListDef, parent: &str, slot: &str, at: u32) -> Vec<Var> {
    let named = |field: &str| if field.is_empty() { format!("{slot}.{at}") } else { format!("{slot}.{at}.{field}") };
    let parent = format!("{parent}.{at}");
    let leaves = world.element(home, def);
    let mut vars: Vec<Var> = Vec::new();
    for leaf in &leaves {
        let var = match leaf.path.is_empty() {
            true => Var { id: parent.clone(), ..scalar(world, leaf.home, &parent, leaf.field, &named("")) },
            false => leaf_var(world, leaf, &parent, &named),
        };
        vars.push(var);
    }
    let entity = match &def.element.ty.name {
        ast::TypeName::Alias(alias) => world.entity(home, alias),
        ast::TypeName::Base(_) => None,
    };
    if let Some((_, entity)) = entity {
        vars[0].refinements.extend(invariants(&parent, entity, &named));
        inner_invariants(&leaves, &mut vars, &parent, &named);
    }
    let reached = Term::bin(BinOp::Lt, Term::Int(u64::from(at)), Term::Len(slot.to_string()));
    for (var, leaf) in vars.iter_mut().zip(&leaves) {
        for clause in &mut var.refinements {
            clause.term = Term::bin(BinOp::Implies, reached.clone(), clause.term.clone());
            // Shown as a contract writes it: `brood[3].age`, where the variable is `brood.3.age`.
            clause.text = clause.term.text().replace(&format!("{slot}.{at}"), &format!("{slot}[{at}]"));
        }
        let mut inside: Vec<Nested> = Vec::new();
        if let Some((file, entity)) = entity {
            inside.push(Nested { at: at.to_string(), entity: format!("{}.{}", file.module.text, entity.name.text) });
        }
        inside.extend(within(leaf).into_iter().map(|inner| Nested { at: format!("{at}.{}", inner.at), ..inner }));
        let field = if leaf.path.is_empty() { at.to_string() } else { format!("{at}.{}", leaf.path) };
        var.part = Some(Part { slot: slot.to_string(), entity: String::new(), field, within: inside, positions: def.max });
    }
    vars
}

/// A parameter that is a list: its length, then the variables of every position.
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
    vars.extend((0..def.max).flat_map(|at| position(world, home, def, &parent, slot, at)));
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
/// a variable and, if so, whether it is a boolean. Answers the most positions read.
pub fn resolve(term: &mut Term, known: &dyn Fn(&str) -> Option<bool>) -> Result<u32, String> {
    match term {
        Term::Len(list) => known(&format!("{list}.len")).map(|_| 0).ok_or_else(|| format!("`{list}` is not a list in scope")),
        Term::At { list, index, field, positions, boolean } => {
            let place = |at: u32| if field.is_empty() { format!("{list}.{at}") } else { format!("{list}.{at}.{field}") };
            *boolean = known(&place(0)).ok_or_else(|| format!("`{list}` is not a list in scope, or what it holds has no `{field}`"))?;
            *positions = (1..).find(|at| known(&place(*at)).is_none()).unwrap_or(1);
            Ok(resolve(index, known)?.max(*positions))
        }
        Term::Fold { var, from, to, filter, body, positions, .. } => {
            let outer = resolve(from, known)?.max(resolve(to, known)?);
            let inner = |name: &str| if name == var { Some(false) } else { known(name) };
            let filtered = filter.as_mut().map_or(Ok(0), |filter| resolve(filter, &inner))?;
            *positions = resolve(body, &inner)?.max(filtered);
            Ok(outer.max(*positions))
        }
        Term::Un { arg, .. } => resolve(arg, known),
        Term::Bin { lhs, rhs, .. } => Ok(resolve(lhs, known)?.max(resolve(rhs, known)?)),
        Term::Ite { cond, then, other } => Ok(resolve(cond, known)?.max(resolve(then, known)?).max(resolve(other, known)?)),
        Term::Round { num, den } => Ok(resolve(num, known)?.max(resolve(den, known)?)),
        Term::Int(_) | Term::Bool(_) | Term::Var(_) | Term::Word { .. } => Ok(0),
    }
}

/// An operation with the list terms of its own clauses resolved against its own variables.
pub(super) fn resolved(mut op: Operation) -> Operation {
    let vars: Vec<(String, bool)> = op.inputs.iter().chain(&op.outputs).map(|var| (var.name.clone(), var.ty == Base::Bool)).collect();
    if !vars.iter().any(|(name, _)| name.ends_with(".len")) {
        return op;
    }
    let known = |name: &str| vars.iter().find(|(known, _)| known == name).map(|(_, boolean)| *boolean);
    let cases = op.errors.iter_mut().map(|case| &mut case.when);
    for clause in op.requires.iter_mut().chain(&mut op.ensures).chain(&mut op.never).chain(cases) {
        // The checker has seen every list a clause names.
        resolve(&mut clause.term, &known).expect("a clause names lists of its operation");
    }
    op
}

/// `term` with the position `var` fixed.
fn fixed(term: &Term, var: &str, at: u64) -> Term {
    match term {
        Term::Var(name) if name == var => Term::Int(at),
        other => map(other, &|inner| fixed(inner, var, at)),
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
        leaf => leaf.clone(),
    }
}

/// One position of `all` or `any`: what it says if the position is in range and passes the filter.
fn turn(term: &Term, at: u64) -> Term {
    let Term::Fold { kind, var, from, to, filter, body, .. } = term else { unreachable!("called on a bounded form") };
    let here = Term::Int(at);
    let mut inside = Term::bin(BinOp::And, Term::bin(BinOp::Le, expand(from), here.clone()), Term::bin(BinOp::Lt, here, expand(to)));
    if let Some(filter) = filter {
        inside = Term::bin(BinOp::And, inside, expand(&fixed(filter, var, at)));
    }
    let body = expand(&fixed(body, var, at));
    Term::bin(if *kind == Fold::All { BinOp::Implies } else { BinOp::And }, inside, body)
}

/// `sum` and `count` as a difference of running totals: the total up to `to` less the total up to
/// `from`. One more position is then one more term, which is what a loop that adds needs to see.
fn total(term: &Term) -> Term {
    let Term::Fold { kind, var, from, to, filter, body, positions } = term else { unreachable!("called on a bounded form") };
    let adds = |at: u64| {
        let body = expand(&fixed(body, var, at));
        let filter = filter.as_ref().map(|filter| expand(&fixed(filter, var, at)));
        match (kind, filter) {
            (Fold::Sum, Some(filter)) => Term::ite(filter, body, Term::Int(0)),
            (Fold::Sum, None) => body,
            (_, Some(filter)) => Term::ite(Term::bin(BinOp::And, filter, body), Term::Int(1), Term::Int(0)),
            (_, None) => Term::ite(body, Term::Int(1), Term::Int(0)),
        }
    };
    let mut running = vec![Term::Int(0)];
    for at in 0..u64::from(*positions) {
        running.push(Term::bin(BinOp::Add, running[at as usize].clone(), adds(at)));
    }
    let up_to = |end: &Term| match expand(end) {
        Term::Int(end) => running[(end as usize).min(running.len() - 1)].clone(),
        end => {
            let reaches = |at: usize| Term::bin(BinOp::Le, end.clone(), Term::Int(at as u64));
            let last = running[running.len() - 1].clone();
            (0..running.len() - 1).rev().fold(last, |rest, at| Term::ite(reaches(at), running[at].clone(), rest))
        }
    };
    match (up_to(from), up_to(to)) {
        (Term::Int(0), whole) => whole,
        (start, end) => Term::ite(Term::bin(BinOp::Lt, expand(from), expand(to)), Term::bin(BinOp::Sub, end, start), Term::Int(0)),
    }
}

/// The same term without lists: over the length and the variables of each position.
pub fn expand(term: &Term) -> Term {
    match term {
        Term::Len(list) => Term::Var(format!("{list}.len")),
        Term::At { list, index, field, positions, boolean } => {
            let place = |at: u32| Term::Var(if field.is_empty() { format!("{list}.{at}") } else { format!("{list}.{at}.{field}") });
            let nothing = if *boolean { Term::Bool(false) } else { Term::Int(0) };
            let index = expand(index);
            let length = Term::Var(format!("{list}.len"));
            if let Term::Int(at) = index {
                let Some(at) = u32::try_from(at).ok().filter(|at| at < positions) else { return nothing };
                return Term::ite(Term::bin(BinOp::Lt, index, length), place(at), nothing);
            }
            let is = |at: u32| Term::bin(BinOp::Eq, index.clone(), Term::Int(u64::from(at)));
            let found = (0..*positions).rev().fold(nothing.clone(), |rest, at| Term::ite(is(at), place(at), rest));
            Term::ite(Term::bin(BinOp::Lt, index.clone(), length), found, nothing)
        }
        Term::Fold { kind: Fold::Sum | Fold::Count, .. } => total(term),
        Term::Fold { kind, positions, .. } => {
            let turns = (0..u64::from(*positions)).map(|at| turn(term, at));
            let (op, empty) = if *kind == Fold::All { (BinOp::And, true) } else { (BinOp::Or, false) };
            turns.reduce(|all, part| Term::bin(op, all, part)).unwrap_or(Term::Bool(empty))
        }
        other => map(other, &expand),
    }
}

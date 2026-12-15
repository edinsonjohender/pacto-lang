//! `/// assert:` above a statement: a step the generator gives the solver, proved there and known after.

use super::loops::{annotations, contract};
use super::*;

fn is_assert(attr: &syn::Attribute) -> bool {
    let syn::Meta::NameValue(meta) = &attr.meta else { return false };
    let Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(text), .. }) = &meta.value else { return false };
    attr.path().is_ident("doc") && text.value().trim().starts_with("assert:")
}

fn take(attrs: &mut Vec<syn::Attribute>, found: &mut Vec<syn::Attribute>) {
    found.extend(attrs.iter().filter(|attr| is_assert(attr)).cloned());
    attrs.retain(|attr| !is_assert(attr));
}

/// Takes the assertions written above an expression. Above one that starts with a smaller one
/// (`i = i + 1;`, `after.push(x);`) Rust hangs them from that part and then refuses them.
fn take_above(expr: &mut Expr, found: &mut Vec<syn::Attribute>) -> Res<()> {
    let (attrs, part) = match expr {
        Expr::Assign(e) => (&mut e.attrs, Some(&mut *e.left)),
        Expr::Binary(e) => (&mut e.attrs, Some(&mut *e.left)),
        Expr::Index(e) => (&mut e.attrs, Some(&mut *e.expr)),
        Expr::Field(e) => (&mut e.attrs, Some(&mut *e.base)),
        Expr::MethodCall(e) => (&mut e.attrs, Some(&mut *e.receiver)),
        Expr::Call(e) => (&mut e.attrs, Some(&mut *e.func)),
        Expr::Cast(e) => (&mut e.attrs, Some(&mut *e.expr)),
        Expr::Path(e) => (&mut e.attrs, None),
        Expr::While(e) => (&mut e.attrs, None),
        Expr::If(e) => (&mut e.attrs, None),
        Expr::Match(e) => (&mut e.attrs, None),
        Expr::Return(e) => (&mut e.attrs, None),
        Expr::Tuple(e) => (&mut e.attrs, None),
        _ => return Ok(()),
    };
    take(attrs, found);
    let Some(part) = part else { return Ok(()) };
    let mut inside = Vec::new();
    take_above(part, &mut inside)?;
    match inside.is_empty() {
        true => Ok(()),
        false => Err(outside("`/// assert:` above an assignment or a call; write it above a `let`, a `while`, an `if` or a `return`")),
    }
}

impl Exec<'_> {
    /// Each `/// assert:` above a statement has to follow from what is known there, and is known
    /// from there on. Gives back the statement without them.
    pub(super) fn asserted(&mut self, stmt: &Stmt, state: &mut State) -> Res<Stmt> {
        let mut stmt = stmt.clone();
        let mut found = Vec::new();
        match &mut stmt {
            Stmt::Local(local) => take(&mut local.attrs, &mut found),
            Stmt::Expr(expr, _) => take_above(expr, &mut found)?,
            _ => {}
        }
        for term in annotations(&found, "assert", state)? {
            let (goal, boolean) = contract(&term, state)?;
            if !boolean {
                return Err(outside(format!("`assert: {}` is not a condition", term.text())));
            }
            self.loop_check("E0528", state, goal.clone(), format!("`{}` does not follow where it is asserted", term.text()), &[]);
            state.alive.push(goal);
        }
        Ok(stmt)
    }
}

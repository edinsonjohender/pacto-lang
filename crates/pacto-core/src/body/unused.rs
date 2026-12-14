//! The result of a write says whether it happened. A body that drops it cannot know.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use syn::visit::Visit;
use syn::{Expr, Pat, Stmt};

struct Dropped<'a> {
    writers: Vec<&'a str>,
    found: Vec<String>,
}

/// A pattern that keeps nothing: `_`, `_name`, or a tuple of them.
fn ignores(pat: &Pat) -> bool {
    match pat {
        Pat::Wild(_) => true,
        Pat::Ident(ident) => ident.ident.to_string().starts_with('_'),
        Pat::Type(typed) => ignores(&typed.pat),
        Pat::Tuple(tuple) => tuple.elems.iter().all(ignores),
        _ => false,
    }
}

impl Dropped<'_> {
    /// The operation an expression calls, if the expression is nothing but that call.
    fn check(&mut self, expr: &Expr) {
        let call = match expr {
            Expr::Try(tried) => &tried.expr,
            Expr::Paren(inner) => &inner.expr,
            other => other,
        };
        let Expr::Call(call) = call else { return };
        let Expr::Path(path) = &*call.func else { return };
        let Some(name) = path.path.segments.last().map(|segment| segment.ident.to_string()) else { return };
        if self.writers.contains(&name.as_str()) {
            self.found.push(name);
        }
    }
}

impl<'ast> Visit<'ast> for Dropped<'_> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::Expr(expr, Some(_)) => self.check(expr),
            Stmt::Local(local) if ignores(&local.pat) => {
                if let Some(init) = &local.init {
                    self.check(&init.expr);
                }
            }
            _ => {}
        }
        syn::visit::visit_stmt(self, stmt);
    }
}

/// Every call that writes to storage and whose result the body throws away.
pub fn dropped_writes(op: &Operation, block: &syn::Block) -> Vec<Diagnostic> {
    let writers = op.uses.iter().filter(|used| used.writes).map(|used| used.name.as_str()).collect();
    let mut pass = Dropped { writers, found: Vec::new() };
    pass.visit_block(block);
    let detail =
        |name: &String| format!("the result of `{name}` is thrown away: it says whether the write happened, and the body must use it");
    pass.found.iter().map(|name| Diagnostic::new("E0574", detail(name)).on(&op.id)).collect()
}

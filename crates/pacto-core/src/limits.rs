//! Hard size limits: they block code accumulation.

use crate::diag::Diagnostic;
use syn::visit::Visit;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_lines: usize,
    pub max_complexity: usize,
    pub max_growth: usize,
    /// Report writes that can stop halfway as notes, not as errors.
    pub warn_non_atomic: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_lines: 40, max_complexity: 10, max_growth: 15, warn_non_atomic: false }
    }
}

pub fn lines(body: &str) -> usize {
    body.lines().filter(|line| !line.trim().is_empty()).count()
}

#[derive(Default)]
struct Decisions(usize);

impl<'ast> Visit<'ast> for Decisions {
    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.0 += 1;
        syn::visit::visit_expr_if(self, node);
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.0 += 1;
        syn::visit::visit_expr_while(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.0 += node.arms.len().saturating_sub(1);
        syn::visit::visit_expr_match(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        if matches!(node.op, syn::BinOp::And(_) | syn::BinOp::Or(_)) {
            self.0 += 1;
        }
        syn::visit::visit_expr_binary(self, node);
    }
}

/// Cyclomatic complexity: 1 plus each decision point (`if`, `&&`, `||`).
pub fn complexity(block: &syn::Block) -> usize {
    let mut decisions = Decisions::default();
    decisions.visit_block(block);
    decisions.0 + 1
}

pub fn check(limits: &Limits, body: &str, block: &syn::Block, node: &str) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let (size, paths) = (lines(body), complexity(block));
    if size > limits.max_lines {
        let detail = format!("the body has {size} lines; the maximum is {}", limits.max_lines);
        errors.push(Diagnostic::new("E0610", detail).on(node));
    }
    if paths > limits.max_complexity {
        let detail = format!("cyclomatic complexity is {paths}; the maximum is {}", limits.max_complexity);
        errors.push(Diagnostic::new("E0610", detail).on(node));
    }
    errors
}

/// A fix that grows too much over the previous attempt is a patch, not a regeneration.
pub fn check_growth(limits: &Limits, previous: &str, body: &str, node: &str) -> Option<Diagnostic> {
    let growth = lines(body).saturating_sub(lines(previous));
    (growth > limits.max_growth).then(|| {
        let detail = format!("the fix adds {growth} lines; the maximum is {}", limits.max_growth);
        Diagnostic::new("E0711", detail).on(node)
    })
}

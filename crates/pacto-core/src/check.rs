//! Name and type checker. Collects every error, not just the first.

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::world::World;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    Int,
    Bool,
}

impl Ty {
    fn of(base: Base) -> Ty {
        if base == Base::Bool {
            Ty::Bool
        } else {
            Ty::Int
        }
    }

    fn name(&self) -> &'static str {
        if *self == Ty::Bool {
            "boolean"
        } else {
            "integer"
        }
    }
}

/// Which names an expression can see, depending on where it appears.
struct Scope<'a> {
    inputs: &'a BTreeMap<String, Option<Ty>>,
    outputs: &'a BTreeMap<String, Option<Ty>>,
    outputs_visible: bool,
    /// Type of `value`, if the expression is a refinement.
    value: Option<Ty>,
}

struct Checker<'a> {
    file: &'a File,
    world: &'a World<'a>,
    /// The errors operations may return, if the project has a catalog.
    catalog: Option<BTreeSet<&'a str>>,
    errors: Vec<Diagnostic>,
}

/// Checks a file on its own: every name it uses must be declared in it.
pub fn check(file: &File) -> Vec<Diagnostic> {
    check_in(file, &World::single(file))
}

/// Checks a file as part of a project: names may point to other modules.
pub fn check_in(file: &File, world: &World) -> Vec<Diagnostic> {
    let mut checker = Checker { file, world, catalog: world.catalog(), errors: Vec::new() };
    checker.declare_types(file);
    checker.unique(file.ops.iter().map(|op| &op.name), "operation");
    checker.unique(file.errors.iter(), "error");
    for op in &file.ops {
        checker.op(op);
        checker.uses(file, op);
    }
    checker.errors
}

fn op_id(file: &File, op: &Op) -> String {
    format!("{}.{}", file.module.text, op.name.text)
}

/// Whether `from` can reach the operation `target` by following `uses`, across modules.
fn reaches(world: &World, file: &File, from: &Op, target: &str, seen: &mut BTreeSet<String>) -> bool {
    from.uses.iter().filter_map(|used| world.op(file, &used.text)).any(|(home, op)| {
        let id = op_id(home, op);
        id == target || (seen.insert(id) && reaches(world, home, op, target, seen))
    })
}

impl<'a> Checker<'a> {
    fn unique<'n>(&mut self, names: impl Iterator<Item = &'n Name>, what: &str) {
        let mut seen = BTreeSet::new();
        for name in names {
            if !seen.insert(name.text.as_str()) {
                let detail = format!("{what} `{}` is already declared", name.text);
                self.errors.push(Diagnostic::new("E0202", detail).at(name.span));
            }
        }
    }

    fn declare_types(&mut self, file: &'a File) {
        self.unique(file.types.iter().map(|def| &def.name), "type");
        for def in &file.types {
            if Base::parse(&def.name.text).is_some() {
                let detail = format!("`{}` is a base type and cannot be redefined", def.name.text);
                self.errors.push(Diagnostic::new("E0202", detail).at(def.name.span));
            }
            let empty = BTreeMap::new();
            self.refinement(&def.refinement, def.base, &empty);
        }
    }

    fn refinement(&mut self, refinement: &Option<Expr>, base: Base, inputs: &BTreeMap<String, Option<Ty>>) {
        let Some(expr) = refinement else { return };
        let outputs = BTreeMap::new();
        let scope = Scope { inputs, outputs: &outputs, outputs_visible: false, value: Some(Ty::of(base)) };
        self.expect(expr, Ty::Bool, &scope);
    }

    fn base_of(&mut self, ty: &TypeRef) -> Option<Base> {
        match &ty.name {
            TypeName::Base(base) => Some(*base),
            TypeName::Alias(alias) => {
                let found = self.world.type_def(self.file, alias).map(|(_, def)| def.base);
                if found.is_none() {
                    let detail = format!("type `{alias}` is not declared");
                    self.errors.push(Diagnostic::new("E0206", detail).at(ty.span));
                }
                found
            }
        }
    }

    fn params(&mut self, params: &[Param]) -> BTreeMap<String, Option<Ty>> {
        let mut scope = BTreeMap::new();
        for param in params {
            // A parameter of unknown type enters untyped: it already has its error.
            let base = self.base_of(&param.ty);
            if let Some(base) = base {
                self.refinement(&param.ty.refinement, base, &BTreeMap::new());
            }
            scope.insert(param.name.text.clone(), base.map(Ty::of));
        }
        scope
    }

    fn uses(&mut self, file: &File, op: &Op) {
        self.unique(op.uses.iter(), "dependency");
        for used in &op.uses {
            if self.world.op(file, &used.text).is_none() {
                let place = if used.text.contains('.') { "any module" } else { "this module" };
                let detail = format!("`{}` is not an operation of {place}", used.text);
                self.errors.push(Diagnostic::new("E0201", detail).at(used.span));
            }
        }
        if reaches(self.world, file, op, &op_id(file, op), &mut BTreeSet::new()) {
            let detail = format!("`{}` uses itself, directly or through other operations", op.name.text);
            self.errors.push(Diagnostic::new("E0207", detail).at(op.name.span));
        }
    }

    fn op(&mut self, op: &Op) {
        self.unique(op.inputs.iter().chain(&op.outputs).map(|p| &p.name), "parameter");
        self.unique(op.errors.iter().map(|e| &e.name), "error");
        self.in_catalog(op);
        let inputs = self.params(&op.inputs);
        let outputs = self.params(&op.outputs);
        let before = Scope { inputs: &inputs, outputs: &outputs, outputs_visible: false, value: None };
        let after = Scope { inputs: &inputs, outputs: &outputs, outputs_visible: true, value: None };
        for expr in op.requires.iter().chain(op.errors.iter().map(|e| &e.when)) {
            self.expect(expr, Ty::Bool, &before);
        }
        for expr in op.ensures.iter().chain(&op.never) {
            self.expect(expr, Ty::Bool, &after);
        }
    }

    /// In a project an operation can only return errors that the catalog declares.
    fn in_catalog(&mut self, op: &Op) {
        let Some(catalog) = &self.catalog else { return };
        for case in op.errors.iter().filter(|case| !catalog.contains(case.name.text.as_str())) {
            let detail = format!("`{}` is not declared in the error catalog", case.name.text);
            self.errors.push(Diagnostic::new("E0209", detail).at(case.name.span));
        }
    }

    fn expect(&mut self, expr: &Expr, wanted: Ty, scope: &Scope) {
        let Some(found) = self.infer(expr, scope) else { return };
        if found != wanted {
            let detail = format!("expected {}, found {}", wanted.name(), found.name());
            self.errors.push(Diagnostic::new("E0203", detail).at(expr.span));
        }
    }

    /// `None` if the expression already produced an error: avoids cascading errors.
    fn infer(&mut self, expr: &Expr, scope: &Scope) -> Option<Ty> {
        match &expr.kind {
            ExprKind::Int(_) => Some(Ty::Int),
            ExprKind::Bool(_) => Some(Ty::Bool),
            ExprKind::Value => self.value(expr, scope),
            ExprKind::Var(name) => self.var(name, expr, scope),
            ExprKind::Unary(op, operand) => {
                let ty = if *op == UnOp::Not { Ty::Bool } else { Ty::Int };
                self.expect(operand, ty, scope);
                Some(ty)
            }
            ExprKind::Binary(op, lhs, rhs) => self.binary(*op, lhs, rhs, scope),
        }
    }

    fn value(&mut self, expr: &Expr, scope: &Scope) -> Option<Ty> {
        if scope.value.is_none() {
            let detail = "`value` can only be used after `where`";
            self.errors.push(Diagnostic::new("E0204", detail).at(expr.span));
        }
        scope.value
    }

    fn var(&mut self, name: &str, expr: &Expr, scope: &Scope) -> Option<Ty> {
        if let Some(ty) = scope.inputs.get(name) {
            return *ty;
        }
        let error = match scope.outputs.get(name) {
            Some(ty) if scope.outputs_visible => return *ty,
            Some(_) => Diagnostic::new("E0205", format!("`{name}` is an output and does not exist yet here")),
            None if scope.value.is_some() => Diagnostic::new("E0201", format!("`{name}`: a refinement can only name `value`")),
            None => Diagnostic::new("E0201", format!("`{name}` is neither an input nor an output")),
        };
        self.errors.push(error.at(expr.span));
        None
    }

    fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, scope: &Scope) -> Option<Ty> {
        if op.is_logical() {
            self.expect(lhs, Ty::Bool, scope);
            self.expect(rhs, Ty::Bool, scope);
            return Some(Ty::Bool);
        }
        if op.is_arithmetic() || op.is_ordering() {
            self.expect(lhs, Ty::Int, scope);
            self.expect(rhs, Ty::Int, scope);
            return Some(if op.is_arithmetic() { Ty::Int } else { Ty::Bool });
        }
        // `==` and `!=` accept any type, but the same one on both sides.
        let left = self.infer(lhs, scope);
        let right = self.infer(rhs, scope);
        if let (Some(left), Some(right)) = (left, right) {
            if left != right {
                let detail = format!("comparing {} with {}", left.name(), right.name());
                self.errors.push(Diagnostic::new("E0203", detail).at(rhs.span));
            }
        }
        Some(Ty::Bool)
    }
}

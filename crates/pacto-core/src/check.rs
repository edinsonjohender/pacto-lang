//! Name and type checker. Collects every error, not just the first.

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::world::World;
use std::collections::{BTreeMap, BTreeSet};

mod observes;

/// Everything an operation can touch outside its inputs and outputs.
pub const EFFECTS: &[&str] = &["time", "random", "network", "files", "storage", "secrets", "log"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    Int,
    Bool,
    /// A parameter that is an entity: only its fields have values.
    Entity,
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
        match self {
            Ty::Bool => "boolean",
            Ty::Int => "integer",
            Ty::Entity => "an entity (name one of its fields)",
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
    checker.declare_entities(file);
    checker.unique(file.ops.iter().map(|op| &op.name), "operation");
    checker.unique(file.errors.iter(), "error");
    for op in &file.ops {
        checker.op(op);
        checker.uses(file, op);
    }
    for def in &file.atomics {
        let inputs = checker.params(&def.inputs);
        let scope = Scope { inputs: &inputs, outputs: &BTreeMap::new(), outputs_visible: false, value: None };
        def.requires.iter().for_each(|expr| checker.expect(expr, Ty::Bool, &scope));
    }
    checker.errors.extend(crate::store_rules::check(file, world));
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
        self.unique(
            file.types.iter().map(|def| &def.name).chain(file.entities.iter().map(|def| &def.name)).chain(&file.capabilities),
            "type",
        );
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

    fn declare_entities(&mut self, file: &'a File) {
        for def in &file.entities {
            self.unique(def.fields.iter().map(|field| &field.name), "field");
            if let Some(reserved) = def.fields.iter().find(|field| field.name.text == "new") {
                let detail = "`new` is reserved: it is the name of the generated constructor";
                self.errors.push(Diagnostic::new("E0202", detail).at(reserved.name.span));
            }
            let fields = self.params(&def.fields);
            if let Some(nested) = def.fields.iter().find(|field| fields.get(&field.name.text) == Some(&Some(Ty::Entity))) {
                let detail = format!("field `{}` is an entity; fields are integers or booleans", nested.name.text);
                self.errors.push(Diagnostic::new("E0214", detail).at(nested.ty.span));
            }
            let outputs = BTreeMap::new();
            let scope = Scope { inputs: &fields, outputs: &outputs, outputs_visible: false, value: None };
            for invariant in &def.invariants {
                self.expect(invariant, Ty::Bool, &scope);
            }
        }
    }

    /// The type of a field, looked up where its entity is declared. Its errors are reported there.
    fn field_ty(&self, home: &File, field: &Param) -> Option<Ty> {
        match &field.ty.name {
            TypeName::Base(base) => Some(Ty::of(*base)),
            TypeName::Alias(alias) => self.world.type_def(home, alias).map(|(_, def)| Ty::of(def.base)),
        }
    }

    /// Declares `name.field` for every field if the parameter is an entity.
    fn entity_param(&mut self, param: &Param, scope: &mut BTreeMap<String, Option<Ty>>) -> bool {
        let TypeName::Alias(alias) = &param.ty.name else { return false };
        let Some((home, entity)) = self.world.entity(self.file, alias) else { return false };
        if param.ty.refinement.is_some() {
            let detail = "`where` cannot refine an entity; state the condition with `requires` or as an invariant";
            self.errors.push(Diagnostic::new("E0214", detail).at(param.ty.span));
        }
        if param.secret {
            let detail = "`secret` marks a value; mark the fields of the entity that are secret";
            self.errors.push(Diagnostic::new("E0214", detail).at(param.ty.span));
        }
        scope.insert(param.name.text.clone(), Some(Ty::Entity));
        for field in &entity.fields {
            scope.insert(format!("{}.{}", param.name.text, field.name.text), self.field_ty(home, field));
        }
        true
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
            if self.entity_param(param, &mut scope) {
                continue;
            }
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

    /// The effects an operation has through what it uses, each with the operation it comes from.
    fn inherited(&self, file: &File, op: &Op) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        for (name, used) in op.uses.iter().filter_map(|name| self.world.op(file, &name.text).map(|(_, used)| (name, used))) {
            for effect in &used.effects {
                found.entry(effect.text.clone()).or_insert_with(|| name.text.clone());
            }
        }
        found
    }

    /// Effects are exact: an operation declares every effect it has, and no other.
    fn effects(&mut self, file: &File, op: &Op) {
        let mut wrong = |at: &Name, detail: String| self.errors.push(Diagnostic::new("E0420", detail).at(at.span));
        for effect in op.effects.iter().filter(|effect| !EFFECTS.contains(&effect.text.as_str())) {
            wrong(effect, format!("`{}` is not an effect; the effects are {}", effect.text, EFFECTS.join(", ")));
        }
        if op.external {
            if op.effects.is_empty() {
                wrong(&op.name, format!("external operation `{}` must say which effect it stands for", op.name.text));
            }
            if !op.uses.is_empty() || !op.errors.is_empty() {
                let detail = "has no implementation here: no `uses`, and no `error` (a failure is one of its outputs)";
                wrong(&op.name, format!("external operation `{}` {detail}", op.name.text));
            }
            return;
        }
        let inherited = self.inherited(file, op);
        let declared: BTreeSet<&str> = op.effects.iter().map(|effect| effect.text.as_str()).collect();
        let mut wrong = |at: &Name, detail: String| self.errors.push(Diagnostic::new("E0420", detail).at(at.span));
        for (effect, source) in inherited.iter().filter(|(effect, _)| !declared.contains(effect.as_str())) {
            wrong(&op.name, format!("`{}` has effect `{effect}` through `{source}`; declare it with `effects: {effect}`", op.name.text));
        }
        for effect in op.effects.iter().filter(|effect| EFFECTS.contains(&effect.text.as_str()) && !inherited.contains_key(&effect.text)) {
            wrong(effect, format!("`{}` declares effect `{}`, which nothing it uses has", op.name.text, effect.text));
        }
    }

    /// Capabilities exist, and an operation needs every capability that what it uses needs.
    fn capabilities(&mut self, file: &File, op: &Op) {
        let mut wrong = |code: &'static str, at: &Name, detail: String| self.errors.push(Diagnostic::new(code, detail).at(at.span));
        for name in op.needs.iter().chain(&op.grants).filter(|name| self.world.capability(file, &name.text).is_none()) {
            wrong("E0201", name, format!("`{}` is not a declared capability", name.text));
        }
        if op.external && !(op.needs.is_empty() && op.grants.is_empty() && op.quotas.is_empty()) {
            wrong("E0430", &op.name, format!("external operation `{}` takes no `needs`, `grants` or `quota`", op.name.text));
        }
        let held: BTreeSet<String> = op.needs.iter().filter_map(|name| self.world.capability(file, &name.text)).collect();
        for (name, home, used) in op.uses.iter().filter_map(|name| self.world.op(file, &name.text).map(|(home, used)| (name, home, used))) {
            for needed in used.needs.iter().filter_map(|needed| self.world.capability(home, &needed.text)).filter(|id| !held.contains(id)) {
                let detail = format!("`{}` uses `{}`, which needs `{needed}`; declare `needs: {needed}`", op.name.text, name.text);
                wrong("E0430", &op.name, detail);
            }
        }
        for quota in op.quotas.iter().filter(|quota| !op.effects.iter().any(|had| had.text == quota.effect.text)) {
            wrong("E0420", &quota.effect, format!("`quota` on `{}`, an effect `{}` does not have", quota.effect.text, op.name.text));
        }
    }

    fn op(&mut self, op: &Op) {
        self.unique(op.effects.iter(), "effect");
        for at_least in [false, true] {
            self.unique(op.quotas.iter().filter(|quota| quota.at_least == at_least).map(|quota| &quota.effect), "quota");
        }
        self.effects(self.file, op);
        self.capabilities(self.file, op);
        self.errors.extend(crate::rules::check(self.file, op, self.world));
        self.unique(op.inputs.iter().chain(&op.outputs).map(|p| &p.name), "parameter");
        self.unique(op.errors.iter().map(|e| &e.name), "error");
        self.in_catalog(op);
        let inputs = self.params(&op.inputs);
        let outputs = self.params(&op.outputs);
        let seen = self.observed(op, &inputs);
        let before = Scope { inputs: &inputs, outputs: &outputs, outputs_visible: false, value: None };
        // An error and a guarantee are decided after the body ran: they may speak of what it observed.
        let late = Scope { inputs: &seen, outputs: &outputs, outputs_visible: false, value: None };
        let after = Scope { inputs: &seen, outputs: &outputs, outputs_visible: true, value: None };
        for expr in &op.requires {
            self.expect(expr, Ty::Bool, &before);
        }
        for case in &op.errors {
            self.expect(&case.when, Ty::Bool, &late);
        }
        for expr in op.ensures.iter().chain(&op.never) {
            self.expect(expr, Ty::Bool, &after);
        }
        for expr in &op.reveals {
            if self.infer(expr, &before) == Some(Ty::Entity) {
                self.errors.push(Diagnostic::new("E0214", "`reveals` names a value, not a whole entity").at(expr.span));
            }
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
            ExprKind::Decimal { .. } | ExprKind::Truncate(..) => {
                self.errors.push(Diagnostic::new("E0215", "a decimal reached the checker before its scale was resolved").at(expr.span));
                None
            }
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
            if left == Ty::Entity && right == Ty::Entity {
                let detail = "entities are compared field by field";
                self.errors.push(Diagnostic::new("E0214", detail).at(rhs.span));
            } else if left != right {
                let detail = format!("comparing {} with {}", left.name(), right.name());
                self.errors.push(Diagnostic::new("E0203", detail).at(rhs.span));
            }
        }
        Some(Ty::Bool)
    }
}

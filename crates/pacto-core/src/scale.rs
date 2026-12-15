//! Fixed-scale decimals: `type Food = u64 scale 3` counts thousandths.
//!
//! A scale is a discipline on the text of a contract, not a new kind of number. This pass checks that
//! only values of the same scale are added and compared, and rewrites what is left into plain integers:
//! `1.250` becomes 1250 and `truncate(x, 3)` a division by the power of ten between the two scales.
//! After it, the checker, the IR and the solver see only integers.

use crate::ast::{BinOp, Expr, ExprKind, File, Op, Param, TypeName, UnOp};
use crate::diag::Diagnostic;
use std::collections::BTreeMap;

/// The scale of every declared type and entity field, as `module.Type` and `module.Entity.field`.
#[derive(Default)]
pub struct Scales(BTreeMap<String, u32>);

/// What the names of one contract stand for. A name that is missing has no known scale and fits any.
struct Env<'a> {
    names: BTreeMap<String, u32>,
    value: Option<u32>,
    errors: &'a mut Vec<Diagnostic>,
}

fn qualified(module: &str, name: &str) -> String {
    if name.contains('.') {
        name.to_string()
    } else {
        format!("{module}.{name}")
    }
}

impl Scales {
    pub fn declared(files: &[&File]) -> Scales {
        let mut scales = Scales::default();
        for file in files {
            let module = &file.module.text;
            scales.0.extend(file.types.iter().filter(|def| def.scale > 0).map(|def| (format!("{module}.{}", def.name.text), def.scale)));
        }
        let world = crate::world::World::project(files.to_vec());
        for file in files {
            for entity in &file.entities {
                for leaf in world.leaves(file, entity) {
                    let scale = scales.of_type(&leaf.home.module.text, &leaf.field.ty.name);
                    scales.0.insert(format!("{}.{}.{}", file.module.text, entity.name.text, leaf.path), scale);
                }
            }
        }
        scales
    }

    fn of_type(&self, module: &str, name: &TypeName) -> u32 {
        match name {
            TypeName::Base(_) => 0,
            TypeName::Alias(alias) => self.0.get(&qualified(module, alias)).copied().unwrap_or(0),
        }
    }

    /// The names a list of parameters brings: a plain one under its name, an entity as `name.field`.
    fn bring(&self, module: &str, params: &[Param], names: &mut BTreeMap<String, u32>) {
        for param in params {
            names.insert(param.name.text.clone(), self.of_type(module, &param.ty.name));
            let TypeName::Alias(alias) = &param.ty.name else { continue };
            let prefix = format!("{}.", qualified(module, alias));
            for (field, scale) in self.0.range(prefix.clone()..).take_while(|(key, _)| key.starts_with(&prefix)) {
                names.insert(format!("{}.{}", param.name.text, &field[prefix.len()..]), *scale);
            }
        }
    }
}

fn power(shift: u32, at: &Expr) -> Result<u64, Diagnostic> {
    10u64.checked_pow(shift).ok_or_else(|| Diagnostic::new("E0215", format!("10^{shift} does not fit in 64 bits")).at(at.span))
}

/// An expression as it was written, for a message: decimals keep their point.
fn text(expr: &Expr) -> String {
    fn named(expr: &mut Expr) {
        match &mut expr.kind {
            ExprKind::Decimal { units, scale } => {
                let digits = format!("{units:0>width$}", width = *scale as usize + 1);
                let (whole, part) = digits.split_at(digits.len() - *scale as usize);
                expr.kind = ExprKind::Var(format!("{whole}.{part}"));
            }
            ExprKind::Truncate(inner, to) => expr.kind = ExprKind::Var(format!("truncate({}, {to})", text(inner))),
            ExprKind::RoundTo(inner, to) => expr.kind = ExprKind::Var(format!("round({}, {to})", text(inner))),
            ExprKind::Round(num, den) => expr.kind = ExprKind::Var(format!("round({} / {})", text(num), text(den))),
            ExprKind::Unary(_, arg) => named(arg),
            ExprKind::Binary(_, lhs, rhs) => {
                named(lhs);
                named(rhs);
            }
            _ => {}
        }
    }
    let mut copy = expr.clone();
    named(&mut copy);
    crate::ir::refinement_text(&copy)
}

impl Env<'_> {
    fn same(&mut self, written: &(String, String), at: &Expr, scales: (Option<u32>, Option<u32>)) -> Option<u32> {
        if let (Some(left), Some(right)) = scales {
            if left != right {
                let (lhs, rhs) = written;
                let detail = format!("`{lhs}` has scale {left} and `{rhs}` has scale {right}: bring one to the other with `truncate`");
                self.errors.push(Diagnostic::new("E0215", detail).at(at.span));
            }
        }
        scales.0.or(scales.1)
    }

    fn binary(&mut self, op: BinOp, lhs: &mut Expr, rhs: &mut Expr) -> Option<u32> {
        let written = (text(lhs), text(rhs));
        let scales = (self.fix(lhs), self.fix(rhs));
        match op {
            BinOp::Mul => Some(scales.0.unwrap_or(0) + scales.1.unwrap_or(0)).filter(|_| scales != (None, None)),
            BinOp::Div => match (scales.0.unwrap_or(0), scales.1.unwrap_or(0)) {
                (left, right) if left >= right => Some(left - right).filter(|_| scales != (None, None)),
                (left, right) => {
                    let detail = format!("`{}` has scale {left}, less than the {right} of `{}`, which divides it", written.0, written.1);
                    self.errors.push(Diagnostic::new("E0215", detail).at(lhs.span));
                    None
                }
            },
            BinOp::Add | BinOp::Sub | BinOp::Rem => self.same(&written, lhs, scales),
            _ if op.is_logical() => None,
            _ => self.same(&written, lhs, scales).and(None),
        }
    }

    /// `truncate(inner, to)` as a division or a product by a power of ten.
    fn truncate(&mut self, inner: &mut Expr, to: u32) -> Result<ExprKind, Diagnostic> {
        let from = self.fix(inner).unwrap_or(0);
        let (op, shift) = if from >= to { (BinOp::Div, from - to) } else { (BinOp::Mul, to - from) };
        let by = Expr { kind: ExprKind::Int(power(shift, inner)?), span: inner.span };
        Ok(ExprKind::Binary(op, Box::new(inner.clone()), Box::new(by)))
    }

    /// `round(inner, to)`: a division to the nearest by a power of ten, or a product by one.
    fn round(&mut self, inner: &mut Expr, to: u32) -> Result<ExprKind, Diagnostic> {
        let from = self.fix(inner).unwrap_or(0);
        let by = |shift: u32| power(shift, inner).map(|by| Box::new(Expr { kind: ExprKind::Int(by), span: inner.span }));
        match from > to {
            true => Ok(ExprKind::Round(Box::new(inner.clone()), by(from - to)?)),
            false => Ok(ExprKind::Binary(BinOp::Mul, Box::new(inner.clone()), by(to - from)?)),
        }
    }

    /// Checks an expression, rewrites its decimals into integers and returns its scale, if it has one.
    fn fix(&mut self, expr: &mut Expr) -> Option<u32> {
        let (kind, scale) = match &mut expr.kind {
            // Zero is zero at every scale.
            ExprKind::Int(0) | ExprKind::Bool(_) => return None,
            ExprKind::Int(_) => return Some(0),
            ExprKind::Value => return self.value,
            ExprKind::Var(name) => return self.names.get(name.as_str()).copied(),
            ExprKind::Len(_) => return Some(0),
            // What a list holds is not followed here: a position fits any scale.
            ExprKind::At { index, .. } => return self.fix(index).and(None),
            ExprKind::Fold { from, to, filter, body, .. } => {
                [from, to, body].into_iter().chain(filter).for_each(|part| {
                    self.fix(part);
                });
                return None;
            }
            ExprKind::Unary(UnOp::Neg, arg) => return self.fix(arg),
            ExprKind::Unary(UnOp::Not, arg) => return self.fix(arg).and(None),
            ExprKind::Binary(op, lhs, rhs) => return self.binary(*op, lhs, rhs),
            ExprKind::Decimal { units, scale } => (ExprKind::Int(*units), *scale),
            // A rounded quotient has the scale a plain one has.
            ExprKind::Round(num, den) => return self.binary(BinOp::Div, num, den),
            ExprKind::RoundTo(inner, to) => match self.round(inner, *to) {
                Ok(kind) => (kind, *to),
                Err(error) => {
                    self.errors.push(error);
                    return None;
                }
            },
            ExprKind::Truncate(inner, to) => match self.truncate(inner, *to) {
                Ok(kind) => (kind, *to),
                Err(error) => {
                    self.errors.push(error);
                    return None;
                }
            },
        };
        expr.kind = kind;
        Some(scale)
    }

    fn all<'e>(&mut self, exprs: impl IntoIterator<Item = &'e mut Expr>) {
        for expr in exprs {
            self.fix(expr);
        }
    }

    /// The `where` written next to each parameter, with `value` at that parameter's scale.
    fn refinements(&mut self, scales: &Scales, module: &str, params: &mut [Param]) {
        for param in params {
            self.value = Some(scales.of_type(module, &param.ty.name));
            self.all(&mut param.ty.refinement);
        }
        self.value = None;
    }
}

fn operation(op: &mut Op, module: &str, scales: &Scales, hosts: &BTreeMap<String, Vec<u32>>, errors: &mut Vec<Diagnostic>) {
    let mut env = Env { names: BTreeMap::new(), value: None, errors };
    scales.bring(module, &op.inputs, &mut env.names);
    env.refinements(scales, module, &mut op.inputs);
    env.all(&mut op.requires);
    for seen in &mut op.observes {
        env.all(&mut seen.args);
        let answered = hosts.get(&qualified(module, &seen.op.text)).cloned().unwrap_or_default();
        env.names.extend(seen.names.iter().zip(answered).map(|(name, scale)| (name.text.clone(), scale)));
    }
    env.all(op.errors.iter_mut().map(|case| &mut case.when));
    env.all(&mut op.reveals);
    scales.bring(module, &op.outputs, &mut env.names);
    env.refinements(scales, module, &mut op.outputs);
    env.all(op.ensures.iter_mut().chain(&mut op.never));
}

/// The scales of what each operation returns, as `module.op`: what an observation of it is named with.
pub fn answers(files: &[&File], scales: &Scales) -> BTreeMap<String, Vec<u32>> {
    let of = |file: &File, op: &Op| op.outputs.iter().map(|param| scales.of_type(&file.module.text, &param.ty.name)).collect();
    files.iter().flat_map(|file| file.ops.iter().map(move |op| (format!("{}.{}", file.module.text, op.name.text), of(file, op)))).collect()
}

/// Checks the scales of one file and leaves it with integers only.
pub fn resolve(file: &mut File, scales: &Scales, hosts: &BTreeMap<String, Vec<u32>>) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let module = file.module.text.clone();
    for def in &mut file.types {
        Env { names: BTreeMap::new(), value: Some(def.scale), errors: &mut errors }.all(&mut def.refinement);
    }
    for entity in &mut file.entities {
        let mut env = Env { names: BTreeMap::new(), value: None, errors: &mut errors };
        scales.bring(&module, &entity.fields, &mut env.names);
        env.refinements(scales, &module, &mut entity.fields);
        env.all(&mut entity.invariants);
    }
    for op in &mut file.ops {
        operation(op, &module, scales, hosts, &mut errors);
    }
    errors
}

/// One file on its own.
pub fn resolve_alone(file: &mut File) -> Vec<Diagnostic> {
    let scales = Scales::declared(&[file]);
    let hosts = answers(&[file], &scales);
    resolve(file, &scales, &hosts)
}

//! What a contract may let out, decided on the contract alone: secrets and capabilities.
//!
//! The proof of a body covers what the body does. These rules cover what happens around it: a call
//! refused at the public surface, a host that is handed a secret, a capability given away.

use crate::ast::{Expr, ExprKind, File, Name, Op, Param, TypeName};
use crate::diag::Diagnostic;
use crate::world::World;

pub(crate) fn mentions(expr: &Expr, names: &[&str]) -> bool {
    match &expr.kind {
        ExprKind::Var(name) => names.contains(&name.as_str()),
        ExprKind::Unary(_, arg) => mentions(arg, names),
        ExprKind::Binary(_, lhs, rhs) => mentions(lhs, names) || mentions(rhs, names),
        ExprKind::Truncate(arg, _) | ExprKind::RoundTo(arg, _) => mentions(arg, names),
        ExprKind::Round(num, den) => mentions(num, names) || mentions(den, names),
        ExprKind::Len(list) => names.contains(&list.as_str()),
        ExprKind::At { list, index, .. } => names.contains(&list.as_str()) || mentions(index, names),
        ExprKind::Fold { from, to, filter, body, .. } => [from, to, body].into_iter().chain(filter).any(|part| mentions(part, names)),
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Value | ExprKind::Decimal { .. } => false,
    }
}

/// Whether a call can be refused because of the value of this parameter.
fn refined(param: &Param, file: &File, world: &World) -> bool {
    let by_type = |alias: &str| world.type_def(file, alias).is_some_and(|(_, def)| def.refinement.is_some());
    param.ty.refinement.is_some() || matches!(&param.ty.name, TypeName::Alias(alias) if by_type(alias))
}

fn leak(at: &Name, detail: String) -> Diagnostic {
    Diagnostic::new("E0550", detail).at(at.span)
}

/// A call outside the contract is refused before proved code runs, and the refusal is public:
/// a condition on a secret would tell the caller something about it.
fn refusals(file: &File, op: &Op, world: &World, errors: &mut Vec<Diagnostic>) {
    let secrets: Vec<&Param> = op.inputs.iter().filter(|param| param.secret).collect();
    let advice = "a call that breaks it is refused, and the refusal is public; state it as an `error` and say so with `reveals`";
    for param in secrets.iter().filter(|param| refined(param, file, world)) {
        errors.push(leak(&param.name, format!("`{}` is secret and its type has a `where`: {advice}", param.name.text)));
    }
    let names: Vec<&str> = secrets.iter().map(|param| param.name.text.as_str()).collect();
    for expr in op.requires.iter().filter(|expr| mentions(expr, &names)) {
        errors.push(Diagnostic::new("E0550", format!("`requires` depends on a secret: {advice}")).at(expr.span));
    }
}

/// A host that receives a secret can put it in what it returns. Nothing here can prove it does not,
/// so the contract has to say it: the outputs are secret too, or `reveals` states what they may show.
fn hosts(op: &Op, errors: &mut Vec<Diagnostic>) {
    let Some(secret) = op.inputs.iter().find(|param| param.secret) else { return };
    if !op.external || !op.reveals.is_empty() {
        return;
    }
    for output in op.outputs.iter().filter(|output| !output.secret) {
        let detail = format!(
            "external operation `{}` receives the secret `{}` and returns `{}`, which is public: mark it `secret`, or state with `reveals` what it may show",
            op.name.text, secret.name.text, output.name.text
        );
        errors.push(leak(&output.name, detail));
    }
}

/// A capability is handed out when an operation returns outputs. One that cannot fail and asks for
/// nothing hands it to every caller.
fn grants(op: &Op, errors: &mut Vec<Diagnostic>) {
    let Some(granted) = op.grants.first() else { return };
    if op.errors.is_empty() && op.needs.is_empty() {
        let detail = format!(
            "`{}` grants `{}` to every caller: it has no `error` to return and needs no capability itself",
            op.name.text, granted.text
        );
        errors.push(Diagnostic::new("E0430", detail).at(granted.span));
    }
}

/// `storage(read)` and `storage(write)`: only on storage, and for an operation with a body only
/// what its dependencies make it. `non_atomic` needs a reason and something to excuse.
fn storage(file: &File, op: &Op, world: &World, errors: &mut Vec<Diagnostic>) {
    let writes = world.writes(file, op);
    for (effect, mode) in &op.modes {
        let derived = if writes { "write" } else { "read" };
        let detail = if effect.text != "storage" {
            format!("`{}` takes no `({})`: only `storage` says how it is used", effect.text, mode.text)
        } else if !["read", "write"].contains(&mode.text.as_str()) {
            format!("`storage({})`: storage is used for `read` or for `write`", mode.text)
        } else if !op.external && mode.text != derived {
            format!("`{}` declares `storage({})`; what it uses makes it `storage({derived})`", op.name.text, mode.text)
        } else {
            continue;
        };
        errors.push(Diagnostic::new("E0420", detail).at(mode.span));
    }
    for (index, excuse) in op.non_atomic.iter().enumerate() {
        let reason = &excuse.reason;
        if !crate::atomic::NAMES.contains(&excuse.risk.text.as_str()) {
            let detail = format!(
                "`non_atomic` names the rule it leaves aside, `several_writes` or `write_before_error`: `{}` is neither",
                excuse.risk.text
            );
            errors.push(Diagnostic::new("E0450", detail).at(excuse.risk.span));
        }
        if op.non_atomic[..index].iter().any(|earlier| earlier.risk.text == excuse.risk.text) {
            errors.push(Diagnostic::new("E0450", format!("`{}` is left aside twice", excuse.risk.text)).at(excuse.risk.span));
        }
        if reason.text.trim().is_empty() {
            errors
                .push(Diagnostic::new("E0450", "`non_atomic` needs a reason: say why stopping halfway is acceptable here").at(reason.span));
        }
        if op.external || !writes {
            let detail = format!("`{}` does not write to storage through other operations: `non_atomic` excuses nothing", op.name.text);
            errors.push(Diagnostic::new("E0450", detail).at(reason.span));
        }
    }
}

/// A quota that asks for more uses than it allows can be kept by no body.
fn bounds(op: &Op, errors: &mut Vec<Diagnostic>) {
    for least in op.quotas.iter().filter(|quota| quota.at_least) {
        let most = op.quotas.iter().find(|quota| !quota.at_least && quota.effect.text == least.effect.text);
        if let Some(most) = most.filter(|most| most.bound < least.bound) {
            let detail = format!("`quota` asks for at least {} and at most {} uses of `{}`", least.bound, most.bound, least.effect.text);
            errors.push(Diagnostic::new("E0420", detail).at(least.effect.span));
        }
    }
}

pub fn check(file: &File, op: &Op, world: &World) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    storage(file, op, world, &mut errors);
    bounds(op, &mut errors);
    refusals(file, op, world, &mut errors);
    hosts(op, &mut errors);
    grants(op, &mut errors);
    errors
}

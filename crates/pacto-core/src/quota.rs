//! How many times one call uses an effect: at most `max` and at least `min`, however the call ends.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::smt::{self, Query};
use crate::verify::{Body, Call, Obligation};

/// The most uses of `effect` one call can stand for, or why that cannot be said.
fn most(call: &Call, effect: &str) -> Result<u64, String> {
    let callee = &call.callee;
    if !callee.effects.iter().any(|had| had == effect) {
        return Ok(0);
    }
    if call.in_loop {
        return Err(format!("`{}` is called inside a loop: its uses of `{effect}` are not bounded", callee.id));
    }
    match callee.quotas.iter().find(|quota| quota.effect == effect).and_then(|quota| quota.max) {
        _ if callee.external => Ok(1),
        Some(max) => Ok(max),
        None => Err(format!("`{}` has effect `{effect}` and no quota for it", callee.id)),
    }
}

/// The uses of `effect` a call is sure to make. What is not known counts as none.
fn least(call: &Call, effect: &str) -> u64 {
    let callee = &call.callee;
    match callee.quotas.iter().find(|quota| quota.effect == effect) {
        _ if call.in_loop || !callee.effects.iter().any(|had| had == effect) => 0,
        _ if callee.external => 1,
        Some(quota) => quota.min,
        None => 0,
    }
}

/// What cannot be counted at all, before asking the solver anything.
pub(crate) fn unbounded(op: &Operation, body: &Body) -> Vec<Diagnostic> {
    let limited = op.quotas.iter().filter(|quota| quota.max.is_some());
    let pairs = limited.flat_map(|quota| body.calls.iter().map(move |call| (quota, call)));
    let failed = pairs.filter_map(|(quota, call)| most(call, &quota.effect).err().map(|detail| (quota, detail)));
    failed.map(|(quota, detail)| Diagnostic::new("E0560", detail).on(format!("{}.quota.{}", op.id, quota.effect))).collect()
}

pub(crate) fn obligations(op: &Operation, body: &Body) -> Vec<Obligation> {
    let labels: Vec<String> = op.inputs.iter().map(|var| var.name.clone()).collect();
    let show: Vec<String> = labels.iter().map(|label| smt::name(label)).collect();
    let mut found = Vec::new();
    for quota in &op.quotas {
        let node = format!("{}.quota.{}", op.id, quota.effect);
        let sum = |uses: &dyn Fn(&Call) -> u64| {
            let counted = body.calls.iter().map(|call| (call, uses(call))).filter(|(_, uses)| *uses > 0);
            counted.map(|(call, uses)| format!("(ite {} {uses} 0)", smt::and(&call.when))).collect::<Vec<_>>().join(" ")
        };
        if let Some(max) = quota.max {
            let goal = format!("(<= (+ 0 0 {}) {max})", sum(&|call| most(call, &quota.effect).unwrap_or(0)));
            let detail = format!("may use `{}` more than {max} time(s) in one call", quota.effect);
            let query = Query { assumptions: Vec::new(), goal, show: show.clone() };
            found.push(Obligation { code: "E0560", node: node.clone(), detail, query, labels: labels.clone() });
        }
        // The least is owed on every path: an attempt that ends in an error is still an attempt to record.
        for path in body.paths.iter().filter(|_| quota.min > 0) {
            let goal = format!("(>= (+ 0 0 {}) {})", sum(&|call| least(call, &quota.effect)), quota.min);
            let detail = format!("may end without using `{}` at least {} time(s)", quota.effect, quota.min);
            let query = Query { assumptions: path.when.clone(), goal, show: show.clone() };
            found.push(Obligation { code: "E0560", node: node.clone(), detail, query, labels: labels.clone() });
        }
    }
    found
}

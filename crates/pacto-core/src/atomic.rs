//! Writes to storage: at most one in a call, and none on a path that ends in an error.
//!
//! Two writes are two chances to stop halfway, and a write before an error is a change the caller
//! was told did not happen. Both are counted on the paths of the body, as `quota` counts calls.
//! A contract can take either risk on purpose with `non_atomic`, the name of the rule and a reason.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::smt::{self, Query};
use crate::verify::{Body, Call, Obligation, Outcome};

/// The codes of the two risks. `settle` treats them apart from every other error.
pub const RISKS: [&str; 2] = ["E0570", "E0571"];
/// What a contract calls each risk, in the order of `RISKS`.
pub const NAMES: [&str; 2] = ["several_writes", "write_before_error"];
/// An exception that excuses nothing.
pub const UNNEEDED: &str = "W0572";

/// Whether the contract leaves aside the rule behind `code`.
fn excused(op: &Operation, code: &str) -> bool {
    let named = |name: &str| op.non_atomic.iter().any(|excuse| excuse.risk == name);
    RISKS.iter().zip(NAMES).any(|(risk, name)| *risk == code && named(name))
}

fn concerned(op: &Operation) -> bool {
    op.writes && !op.external
}

fn writes(body: &Body) -> impl Iterator<Item = &Call> {
    body.calls.iter().filter(|call| call.callee.writes)
}

/// Why a call cannot be counted as one write.
fn uncounted(call: &Call) -> Option<String> {
    let id = &call.callee.id;
    if call.in_loop {
        return Some(format!("`{id}` writes to storage inside a loop: how many times is not known"));
    }
    excused(&call.callee, "E0570").then(|| format!("`{id}` is `non_atomic`: one call to it may write more than once"))
}

/// What cannot be counted at all, before asking the solver anything.
pub(crate) fn unbounded(op: &Operation, body: &Body) -> Vec<Diagnostic> {
    let found = writes(body).filter_map(uncounted).filter(|_| concerned(op));
    found.map(|detail| Diagnostic::new("E0570", detail).on(&op.id)).collect()
}

pub(crate) fn obligations(op: &Operation, body: &Body) -> Vec<Obligation> {
    if !concerned(op) {
        return Vec::new();
    }
    let labels: Vec<String> = op.inputs.iter().map(|var| var.name.clone()).collect();
    let obligation = |code: &'static str, detail: &str, goal: String| {
        let query = Query { assumptions: Vec::new(), goal, show: labels.iter().map(|label| smt::name(label)).collect() };
        Obligation { code, node: op.id.clone(), detail: detail.to_string(), query, labels: labels.clone() }
    };
    let made: Vec<String> = writes(body).filter(|call| uncounted(call).is_none()).map(|call| smt::and(&call.when)).collect();
    let mut found = Vec::new();
    if made.len() > 1 {
        let count: Vec<String> = made.iter().map(|when| format!("(ite {when} 1 0)")).collect();
        let detail = "may write to storage more than once in one call: if a later write fails, the earlier one stays";
        found.push(obligation("E0570", detail, format!("(<= (+ {}) 1)", count.join(" "))));
    }
    let failing = body.paths.iter().filter(|path| matches!(path.outcome, Outcome::Error(_)));
    let both: Vec<String> =
        failing.flat_map(|path| made.iter().map(|when| format!("(not (and {} {when}))", smt::and(&path.when)))).collect();
    if !both.is_empty() {
        found.push(obligation("E0571", "may write to storage and then return an error", smt::and(&both)));
    }
    found
}

/// What becomes of the two risks once the proof is done: errors, unless the contract takes that one on
/// purpose or the project only warns. Returns the errors that stand and the notes that do not stop anything.
pub fn settle(op: &Operation, errors: Vec<Diagnostic>, warn: bool) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    let (taken, left): (Vec<Diagnostic>, Vec<Diagnostic>) = errors.into_iter().partition(|error| excused(op, error.code));
    let (risks, rest): (Vec<Diagnostic>, Vec<Diagnostic>) = left.into_iter().partition(|error| RISKS.contains(&error.code));
    let mut notes = Vec::new();
    // Only a finished proof can say an exception excuses nothing.
    if risks.is_empty() && rest.is_empty() && concerned(op) {
        let idle = RISKS.iter().zip(NAMES).filter(|(risk, _)| excused(op, risk) && !taken.iter().any(|error| error.code == **risk));
        let detail = |name: &str| format!("this body does nothing `{name}` would excuse: that `non_atomic` is not needed");
        notes.extend(idle.map(|(_, name)| Diagnostic::new(UNNEEDED, detail(name)).on(&op.id)));
    }
    if warn {
        notes.extend(risks);
        return (rest, notes);
    }
    (risks.into_iter().chain(rest).collect(), notes)
}

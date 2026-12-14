//! `observes`: tying the names of a contract to what the body was actually answered.
//!
//! The contract names the result of one call to an external operation. The body may make that call
//! at most once, with the arguments the contract gives. Where it makes it, the name is the answer;
//! where it does not, the name stands for anything, so a clause that depends on it cannot be proved.

use crate::diag::Diagnostic;
use crate::ir::{Observed, Operation, Var};
use crate::smt::{self, Query, Sort};
use crate::verify::{self, Body, Call, Obligation};

/// A call the contract did not describe.
pub const UNDECLARED: &str = "E0580";

pub(crate) fn vars(op: &Operation) -> impl Iterator<Item = &Var> {
    op.observes.iter().flat_map(|seen| &seen.vars)
}

/// The names a contract gives to the results of `callee`, as symbols of the proof.
pub(crate) fn symbols(op: &Operation, callee: &str) -> Vec<(String, Sort)> {
    let seen = op.observes.iter().filter(|seen| seen.op == callee);
    seen.flat_map(|seen| &seen.vars).map(|var| (var.name.clone(), verify::sort(var))).collect()
}

fn calls<'b>(body: &'b Body, seen: &'b Observed) -> impl DoubleEndedIterator<Item = &'b Call> {
    body.calls.iter().filter(move |call| call.callee.id == seen.op)
}

/// Each observed name is the result of the call that was made. One equation per name: where no call
/// is made the name equals itself, so it stays free and the facts can never contradict each other.
pub(crate) fn facts(op: &Operation, body: &Body) -> Vec<String> {
    let mut facts = Vec::new();
    for seen in &op.observes {
        for (index, var) in seen.vars.iter().enumerate() {
            let name = smt::name(&var.name);
            let made = calls(body, seen).rev();
            let value =
                made.fold(name.clone(), |otherwise, call| format!("(ite {} {} {otherwise})", smt::and(&call.when), call.results[index]));
            facts.push(format!("(= {name} {value})"));
        }
    }
    facts
}

/// What cannot be tied to a name at all, before asking the solver anything.
pub(crate) fn unbounded(op: &Operation, body: &Body) -> Vec<Diagnostic> {
    let looped = op.observes.iter().filter(|seen| calls(body, seen).any(|call| call.in_loop));
    let detail =
        |seen: &Observed| format!("`{}` is observed by the contract and called inside a loop: which call is meant is not known", seen.op);
    looped.map(|seen| Diagnostic::new(UNDECLARED, detail(seen)).on(&op.id)).collect()
}

pub(crate) fn obligations(op: &Operation, body: &Body) -> Vec<Obligation> {
    let labels: Vec<String> = op.inputs.iter().map(|var| var.name.clone()).collect();
    let show: Vec<String> = labels.iter().map(|label| smt::name(label)).collect();
    let mut found = Vec::new();
    let mut push = |detail: String, goal: String| {
        let query = Query { assumptions: Vec::new(), goal, show: show.clone() };
        found.push(Obligation { code: UNDECLARED, node: op.id.clone(), detail, query, labels: labels.clone() });
    };
    for seen in &op.observes {
        let made: Vec<&Call> = calls(body, seen).collect();
        if made.len() > 1 {
            let count: Vec<String> = made.iter().map(|call| format!("(ite {} 1 0)", smt::and(&call.when))).collect();
            push(
                format!("may call `{}` more than once: the contract observes one call", seen.op),
                format!("(<= (+ {}) 1)", count.join(" ")),
            );
        }
        for call in made {
            let same: Vec<String> =
                call.args.iter().zip(&seen.args).map(|(arg, clause)| format!("(= {arg} {})", smt::term(&clause.term))).collect();
            let goal = format!("(=> {} {})", smt::and(&call.when), smt::and(&same));
            push(format!("calls `{}` with other arguments than the contract observes", seen.op), goal);
        }
    }
    found
}

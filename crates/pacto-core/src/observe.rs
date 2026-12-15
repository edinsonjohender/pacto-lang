//! `observes`: tying the names of a contract to what the body was actually answered.
//!
//! The contract names the result of a call to an external operation: the first `observes` of an
//! operation names its first call on a path, the second its second. The body may make as many calls
//! as the contract names, with the arguments the contract gives. Where it makes the call, the name
//! is the answer; where it does not, the name stands for anything, so a clause that depends on it
//! cannot be proved.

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

/// The observations of one external operation, in the order the contract writes them.
fn groups(op: &Operation) -> Vec<Vec<&Observed>> {
    let mut groups: Vec<Vec<&Observed>> = Vec::new();
    for seen in &op.observes {
        match groups.iter_mut().find(|group| group[0].op == seen.op) {
            Some(group) => group.push(seen),
            None => groups.push(vec![seen]),
        }
    }
    groups
}

fn calls<'b>(body: &'b Body, host: &str) -> Vec<&'b Call> {
    body.calls.iter().filter(|call| call.callee.id == host).collect()
}

fn made(call: &Call) -> String {
    format!("(ite {} 1 0)", smt::and(&call.when))
}

/// "This is the call the `nth` observation names": it is made, and `nth` calls were made before it.
/// Calls are recorded in the order of the program, so the ones before it on a path are before it here.
fn is_nth(calls: &[&Call], index: usize, nth: usize, only: bool) -> String {
    let when = smt::and(&calls[index].when);
    if only {
        return when;
    }
    let before: Vec<String> = calls[..index].iter().map(|call| made(call)).collect();
    format!("(and {when} (= (+ 0 {}) {nth}))", before.join(" "))
}

/// Each observed name is the result of the call it names. One equation per name: where that call is
/// not made the name equals itself, so it stays free and the facts can never contradict each other.
pub(crate) fn facts(op: &Operation, body: &Body) -> Vec<String> {
    let mut facts = Vec::new();
    for group in groups(op) {
        let calls = calls(body, &group[0].op);
        for (nth, seen) in group.iter().enumerate() {
            for (index, var) in seen.vars.iter().enumerate() {
                let name = smt::name(&var.name);
                let choose = |otherwise: String, call: usize| {
                    format!("(ite {} {} {otherwise})", is_nth(&calls, call, nth, group.len() == 1), calls[call].results[index])
                };
                let value = (0..calls.len()).rev().fold(name.clone(), choose);
                facts.push(format!("(= {name} {value})"));
            }
        }
    }
    facts
}

/// What cannot be tied to a name at all, before asking the solver anything.
pub(crate) fn unbounded(op: &Operation, body: &Body) -> Vec<Diagnostic> {
    let looped = groups(op).into_iter().filter(|group| calls(body, &group[0].op).iter().any(|call| call.in_loop));
    let detail = |host: &str| format!("`{host}` is observed by the contract and called inside a loop: which call is meant is not known");
    looped.map(|group| Diagnostic::new(UNDECLARED, detail(&group[0].op)).on(&op.id)).collect()
}

fn too_many(host: &str, named: usize) -> String {
    match named {
        1 => format!("may call `{host}` more than once: the contract observes one call"),
        _ => format!("may call `{host}` more than {named} times: the contract observes {named} calls"),
    }
}

pub(crate) fn obligations(op: &Operation, body: &Body) -> Vec<Obligation> {
    let labels: Vec<String> = op.inputs.iter().map(|var| var.name.clone()).collect();
    let show: Vec<String> = labels.iter().map(|label| smt::name(label)).collect();
    let mut found = Vec::new();
    let mut push = |detail: String, goal: String| {
        let query = Query { assumptions: Vec::new(), goal, show: show.clone() };
        found.push(Obligation { code: UNDECLARED, node: op.id.clone(), detail, query, labels: labels.clone() });
    };
    for group in groups(op) {
        let (host, only) = (&group[0].op, group.len() == 1);
        let calls = calls(body, host);
        if calls.len() > group.len() {
            let count: Vec<String> = calls.iter().map(|call| made(call)).collect();
            push(too_many(host, group.len()), format!("(<= (+ {}) {})", count.join(" "), group.len()));
        }
        for index in 0..calls.len() {
            for (nth, seen) in group.iter().enumerate() {
                let given = calls[index].args.iter().zip(&seen.args);
                let same: Vec<String> = given.map(|(arg, clause)| format!("(= {arg} {})", smt::term(&clause.term))).collect();
                let goal = format!("(=> {} {})", is_nth(&calls, index, nth, only), smt::and(&same));
                push(format!("calls `{host}` with other arguments than the contract observes"), goal);
            }
        }
    }
    found
}

/// What the generator is told about the calls the contract names.
pub(crate) fn told(op: &Operation) -> String {
    let mut text = String::new();
    for group in groups(op) {
        let host = &group[0].op;
        let names = |seen: &Observed| seen.vars.iter().map(|var| format!("`{}`", var.name)).collect::<Vec<_>>().join(", ");
        let args = |seen: &Observed| seen.args.iter().map(|clause| clause.text.as_str()).collect::<Vec<_>>().join(", ");
        if let [seen] = group[..] {
            text.push_str(&format!(
                "\n## Observed\nThe contract calls what `{host}` answers {0}. Call `{host}` at most once on any path, with exactly these arguments: ({1}). \
                 Every `ensures` and `error` that mentions {0} is about the answer of that call, so make the call before you decide them.\n",
                names(seen),
                args(seen)
            ));
            continue;
        }
        let each: Vec<String> = group
            .iter()
            .enumerate()
            .map(|(nth, seen)| format!("- call {}: arguments ({}), answer named {}\n", nth + 1, args(seen), names(seen)))
            .collect();
        text.push_str(&format!(
            "\n## Observed\nThe contract names the answers of {} calls to `{host}`, in the order your code makes them on a path:\n{}\
             Make at most {} calls to `{host}` on any path, in this order and with exactly these arguments. \
             Every `ensures` and `error` that mentions one of the names is about the answer of that call.\n",
            group.len(),
            each.concat(),
            group.len()
        ));
    }
    text
}

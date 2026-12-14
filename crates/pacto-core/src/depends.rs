//! The result of a write says whether it happened. This proves the operation listens.
//!
//! The body is run twice in one formula, as for secrets, but here only the result of one call differs
//! between the two runs. If everything the operation returns and does is the same in both, whatever
//! that call answered, the result was thrown away: named or not, read or not.

use crate::diag::Diagnostic;
use crate::flow::Second;
use crate::ir::Operation;
use crate::smt::{self, Answer, Prover, Query, Sort};
use crate::verify::{Body, Call, Outcome, Path};

fn same_outcome(second: &Second, first: &Path, other: &Path) -> String {
    match (&first.outcome, &other.outcome) {
        (Outcome::Error(a), Outcome::Error(b)) => (a == b).to_string(),
        (Outcome::Values(a), Outcome::Values(b)) => {
            smt::and(&a.iter().zip(b).map(|(a, b)| format!("(= {a} {})", second.of(b))).collect::<Vec<_>>())
        }
        _ => "false".to_string(),
    }
}

/// Everything a caller or the outside can see is the same in both runs: how the call ends, what it
/// returns, which operations with effects are called and with what.
fn unchanged(second: &Second, body: &Body) -> String {
    let mut same = Vec::new();
    for (first, other) in body.paths.iter().flat_map(|first| body.paths.iter().map(move |other| (first, other))) {
        let together = smt::and(&[smt::and(&first.when), second.of(&smt::and(&other.when))]);
        same.push(format!("(=> {together} {})", same_outcome(second, first, other)));
    }
    for call in body.calls.iter().filter(|call| !call.callee.effects.is_empty()) {
        let when = smt::and(&call.when);
        same.push(second.same(&when));
        same.extend(call.args.iter().map(|arg| format!("(=> {when} {})", second.same(arg))));
    }
    smt::and(&same)
}

/// Two questions about one call: can its result take two values at all, and if so, does anything change.
fn asked(op: &Operation, call: &Call, body: &Body) -> (Second, Vec<(String, Sort)>, [Query; 2]) {
    // The answer of a call is its results and, for a callee with a body, what it observed on the way.
    let own = |name: &String| call.results.contains(&smt::name(name)) || call.seen.contains(&smt::name(name));
    // The names the contract gives to this call's results differ with them.
    let differing: Vec<(String, Sort)> =
        body.fresh.iter().filter(|(name, _)| own(name)).cloned().chain(crate::observe::symbols(op, &call.callee.id)).collect();
    let second = Second { symbols: differing.iter().map(|(name, _)| name.clone()).collect() };
    let primed = differing.iter().map(|(name, sort)| (format!("{name}'"), *sort)).collect();
    let fixed = smt::and(&call.results.iter().map(|result| second.same(result)).collect::<Vec<_>>());
    let query = |goal: String| Query { assumptions: Vec::new(), goal, show: Vec::new() };
    let queries = [query(fixed), query(unchanged(&second, body))];
    (second, primed, queries)
}

/// One error per call that writes and whose result changes nothing. Also how many questions were asked.
pub(crate) fn check(
    op: &Operation,
    body: &Body,
    consts: &[(String, Sort)],
    base: &[String],
    solver: &dyn Prover,
) -> (Vec<Diagnostic>, usize) {
    let mut errors = Vec::new();
    // A call inside a loop is left out: what a loop assigns is replaced by "any turn of the loop",
    // so nothing can be followed from its result. Such a write is already `E0570` unless excused.
    let writes: Vec<&Call> = body.calls.iter().filter(|call| call.callee.writes && !call.in_loop && op.writes && !op.external).collect();
    for call in &writes {
        let (second, primed, queries) = asked(op, call, body);
        let consts: Vec<(String, Sort)> = consts.iter().cloned().chain(primed).collect();
        let facts: Vec<String> = base.iter().cloned().chain(second.all(base)).collect();
        match solver.prove(&consts, &facts, &queries).as_deref() {
            Err(error) => errors.push(error.clone()),
            // The contract of the callee leaves one possible result: there is nothing to listen to.
            Ok([Answer::Proved, _]) => {}
            // A result that can differ, and a pair of runs where something else differs with it.
            Ok([_, Answer::Refuted(_)]) => {}
            Ok(_) => {
                let detail = format!(
                    "nothing this operation returns or does depends on the result of `{}`: it says whether the write happened",
                    call.callee.name
                );
                errors.push(Diagnostic::new("E0574", detail).on(&op.id));
            }
        }
    }
    errors.dedup_by(|a, b| a.detail == b.detail);
    (errors, writes.len() * 2)
}

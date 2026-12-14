//! What is proved about an atomic operation before Pacto writes it.
//!
//! The code of an atomic operation is generated whole, so its shape needs no proof: it loads, runs
//! one proved operation and saves, and returns every error before the first save. What depends on
//! the contract is proved here: two names never stand for the same stored entry, and the operation
//! it runs is always called inside its contract.

use crate::diag::Diagnostic;
use crate::ir::{self, Atomic, Var};
use crate::smt::{self, Answer, Prover, Query, Sort};
use crate::verify::{self, Obligation};

/// The same entry of a store reached under two names.
pub const ALIASED: &str = "E0573";

fn vars(atomic: &Atomic) -> impl Iterator<Item = &Var> {
    atomic.inputs.iter().chain(atomic.loads.iter().flat_map(|load| &load.vars))
}

/// What holds when the operation it runs is reached: the inputs are valid, and so is everything loaded.
fn assumptions(atomic: &Atomic) -> Vec<String> {
    let mut facts: Vec<String> = vars(atomic).filter_map(verify::range).collect();
    facts.extend(vars(atomic).flat_map(|var| verify::terms(&var.refinements)));
    facts.extend(verify::terms(&atomic.requires));
    facts
}

fn obligation(atomic: &Atomic, code: &'static str, node: String, detail: String, goal: String) -> Obligation {
    let labels: Vec<String> = atomic.inputs.iter().map(|var| var.name.clone()).collect();
    let show = labels.iter().map(|name| smt::name(name)).collect();
    Obligation { code, node, detail, query: Query { assumptions: assumptions(atomic), goal, show }, labels }
}

/// Two keys of the same store are never equal.
fn differ(atomic: &Atomic, a: &[String], b: &[String], detail: String) -> Obligation {
    let equal: Vec<String> = a.iter().zip(b).map(|(a, b)| format!("(= {} {})", smt::name(a), smt::name(b))).collect();
    obligation(atomic, ALIASED, atomic.id.clone(), detail, smt::not(&smt::and(&equal)))
}

/// Loaded twice, an entry would be changed as two separate values; saved twice, one change would be lost.
fn aliasing(atomic: &Atomic) -> Vec<Obligation> {
    let mut found = Vec::new();
    for (index, load) in atomic.loads.iter().enumerate() {
        for other in atomic.loads[..index].iter().filter(|other| other.store == load.store) {
            let detail =
                format!("`{}` and `{}` may be the same entry of `{}`: require their keys to differ", other.name, load.name, load.store);
            found.push(differ(atomic, &other.keys, &load.keys, detail));
        }
    }
    for (index, save) in atomic.saves.iter().enumerate() {
        for other in atomic.saves[..index].iter().filter(|other| other.store == save.store) {
            let detail = format!(
                "`{}` and `{}` may be saved to the same entry of `{}`: require their keys to differ",
                other.value, save.value, save.store
            );
            found.push(differ(atomic, &other.keys, &save.keys, detail));
        }
    }
    found
}

/// The operation it runs, called with what was loaded, is inside its contract.
fn called(atomic: &Atomic) -> Obligation {
    let run = &atomic.run;
    let mut values = Vec::new();
    for (slot, arg) in ir::slots(&run.op.inputs).iter().zip(&run.args) {
        let name = |var: &&Var| match &var.part {
            Some(part) => smt::name(&format!("{arg}.{}", part.field)),
            None => smt::name(arg),
        };
        values.extend(slot.vars.iter().map(name));
    }
    let goal = verify::bind(&run.op.inputs, &values, &verify::precondition(&run.op));
    let detail = format!("`{}` may be run outside what it requires", run.op.id);
    obligation(atomic, "E0524", atomic.id.clone(), detail, goal)
}

/// Everything the contract of an atomic operation gets wrong, each with an input that shows it.
pub fn check(atomic: &Atomic, solver: &dyn Prover) -> Vec<Diagnostic> {
    let consts: Vec<(String, Sort)> = vars(atomic).map(|var| (var.name.clone(), verify::sort(var))).collect();
    let impossible = Query { assumptions: assumptions(atomic), goal: "false".to_string(), show: Vec::new() };
    match solver.prove(&consts, &[], &[impossible]) {
        Ok(answers) if answers == [Answer::Proved] => {
            return vec![Diagnostic::new("E0501", "no input satisfies both the refined types and the `requires` clauses").on(&atomic.id)];
        }
        Ok(_) => {}
        Err(error) => return vec![error],
    }
    let mut found = aliasing(atomic);
    found.push(called(atomic));
    verify::solve(&consts, &[], found, solver)
}

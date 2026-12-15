//! What a counterexample shows, and how: the values of the inputs, and of a list its first positions.

use crate::ir::{Operation, Var};
use crate::smt;
use std::collections::BTreeMap;

/// How many positions of a list a counterexample shows.
const SHOWN: u32 = 8;

/// A variable as a counterexample shows it, given the expression that stands for it: itself, or,
/// of what a list holds, its first positions. Those past the length are dropped when it is read.
pub(crate) fn shown(var: &Var, value: &str) -> Vec<(String, String)> {
    let Some(part) = var.part.as_ref().filter(|_| var.many()) else { return vec![(var.name.clone(), value.to_string())] };
    let rest = &var.name[part.slot.len() + 2..];
    (0..part.positions.min(SHOWN)).map(|at| (format!("{}.{at}{rest}", part.slot), smt::select(value, &at.to_string()))).collect()
}

/// The inputs of an operation as a counterexample shows them: labels, and the expressions to ask for.
pub(crate) fn inputs_shown(op: &Operation) -> (Vec<String>, Vec<String>) {
    op.inputs.iter().flat_map(|var| shown(var, &smt::name(&var.name))).unzip()
}

/// Every position of an array holds a value of the type. Past the length too: nothing reads there.
pub(crate) fn every_in_range(array: &str, int: crate::ast::IntType) -> String {
    let read = smt::select(array, "|at?|");
    let within = format!("(and (>= {read} {}) (<= {read} {}))", smt::int(int.min()), int.max());
    smt::quantified(true, "at?", &within, &[read])
}

/// `18446744073709551615` → `2^64-1`: type limits read better this way.
fn pretty(value: &str) -> String {
    let Ok(number) = value.parse::<i128>() else { return value.to_string() };
    for bits in [63u32, 64] {
        let power = 1i128 << bits;
        match number {
            n if n == power => return format!("2^{bits}"),
            n if n == power - 1 => return format!("2^{bits}-1"),
            n if n == -power => return format!("-2^{bits}"),
            _ => {}
        }
    }
    value.to_string()
}

/// The values the solver gave, by label. Of a list, only what it holds: the positions past its length say nothing.
pub(super) fn counterexample(labels: Vec<String>, values: &[String]) -> BTreeMap<String, String> {
    let mut counterexample: BTreeMap<String, String> = labels.into_iter().zip(values.iter().map(|v| pretty(v))).collect();
    let lengths: Vec<(String, usize)> =
        counterexample.iter().filter_map(|(name, value)| Some((format!("{}.", name.strip_suffix(".len")?), value.parse().ok()?))).collect();
    let past = |name: &str, (list, length): &(String, usize)| {
        let position = name.strip_prefix(list.as_str()).and_then(|rest| rest.split('.').next()).and_then(|at| at.parse::<usize>().ok());
        position.is_some_and(|at| at >= *length)
    };
    counterexample.retain(|name, _| !lengths.iter().any(|list| past(name, list)));
    counterexample
}

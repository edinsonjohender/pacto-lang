//! What a counterexample shows, and how: the values of the inputs, and of a list its first positions.

use crate::ir::{Operation, Var};
use crate::smt;
use crate::smt::Answer;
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

/// The conditions of a contract as written: what `&&` joins outside every bracket.
fn conditions(text: &str) -> Vec<&str> {
    let (mut depth, mut start, mut found) = (0i32, 0, Vec::new());
    for (at, letter) in text.char_indices() {
        match letter {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '&' if depth == 0 && text[at..].starts_with("&&") => {
                found.push(text[start..at].trim());
                start = at + 2;
            }
            _ => {}
        }
    }
    found.push(text[start..].trim());
    found
}

/// Which conditions of a goal asked one at a time got no answer, in the words of the contract. Said
/// only when the contract has as many conditions as were asked: otherwise there is no telling which.
pub(super) fn left_open(detail: &str, answers: &[Answer]) -> String {
    let written = detail.split('`').nth(1).map(conditions).unwrap_or_default();
    if answers.len() < 2 || written.len() != answers.len() {
        return String::new();
    }
    let open: Vec<String> =
        written.iter().zip(answers).filter(|(_, answer)| **answer == Answer::Unknown).map(|(text, _)| format!("`{text}`")).collect();
    let proved = answers.len() - open.len();
    format!("; left open: {}; the other {proved} proved", open.join(", "))
}

#[cfg(test)]
mod tests {
    use super::{conditions, left_open};
    use crate::smt::Answer;

    #[test]
    fn the_conditions_left_open_are_named_as_written() {
        let detail = "loop invariant not preserved: `i <= n && all(k in 0 .. i: a[k] > 0 && b[k]) && t == sum(k in 0 .. i: a[k])`";
        assert_eq!(conditions("x && (y && z) && w"), ["x", "(y && z)", "w"]);
        let answers = [Answer::Proved, Answer::Proved, Answer::Unknown];
        assert_eq!(left_open(detail, &answers), "; left open: `t == sum(k in 0 .. i: a[k])`; the other 2 proved");
        assert_eq!(left_open(detail, &answers[..2]), "");
        assert_eq!(left_open(detail, &answers[..1]), "");
    }
}

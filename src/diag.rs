//! Errors as data: fixed code, location and counterexample.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub line: u32,
    pub col: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub title: &'static str,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    /// Stable identifier of the specification node involved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<BTreeMap<String, String>>,
}

/// A diagnostic read back from disk; code and title are re-linked to the catalog.
#[derive(Deserialize)]
struct Stored {
    code: String,
    detail: String,
    span: Option<Span>,
    node: Option<String>,
    counterexample: Option<BTreeMap<String, String>>,
}

impl<'de> Deserialize<'de> for Diagnostic {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Stored::deserialize(deserializer).map(Diagnostic::from)
    }
}

impl From<Stored> for Diagnostic {
    fn from(stored: Stored) -> Self {
        let code = lookup(&stored.code).map(|entry| entry.0).unwrap_or("E0000");
        let base = Diagnostic::new(code, stored.detail);
        Diagnostic { span: stored.span, node: stored.node, counterexample: stored.counterexample, ..base }
    }
}

/// (code, title, long explanation for `pacto explain`).
pub const CATALOG: &[(&str, &str, &str)] = &[
    ("E0001", "file not readable", "The specification file does not exist or could not be read."),
    ("E0002", "unknown operation", "The module declares no operation with that name."),
    ("E0101", "unexpected character", "The text contains a character that is not part of the language."),
    ("E0102", "unexpected token", "The specification does not follow the grammar: something else was expected at that position."),
    ("E0103", "non-canonical clause order", "The clauses of an operation always go in this order: requires, ensures, never, error."),
    ("E0104", "integer literal out of range", "An integer literal cannot exceed 2^64-1."),
    ("E0201", "undefined name", "The expression uses a name that is neither an input nor an output of the operation."),
    ("E0202", "duplicate name", "Two types, operations, parameters or errors share a name, or the name is reserved."),
    ("E0203", "mismatched types", "An operator receives a value of the wrong type, or a clause is not boolean."),
    ("E0204", "`value` outside a refinement", "`value` only exists inside `where`, where it names the refined value."),
    ("E0205", "output not available", "`requires` and `when` are evaluated before the operation runs: they cannot name outputs."),
    ("E0206", "undefined type", "The type is neither a base type nor a `type` declared in the module."),
    ("E0207", "cyclic dependency", "An operation cannot use itself, directly or through other operations: recursion is outside the MVP."),
    ("E0412", "forbidden dependency", "The implementation calls something its contract does not list under `uses`. Dependencies are declared by the human, not chosen by the generator."),
    ("E0501", "contradictory contracts", "The refined types and the `requires` clauses cannot hold together: the operation admits no input."),
    ("E0502", "possible division by zero in a contract", "A contract divides by something that may be zero. Add a condition that rules it out before dividing."),
    ("E0520", "guarantee not proved", "There is a valid input for which the implementation returns outputs that break an `ensures` clause or an output refinement."),
    ("E0521", "`never` violated", "There is a valid input for which the implementation returns outputs that satisfy a condition declared as `never`."),
    ("E0522", "possible runtime failure", "The implementation may overflow an integer, divide by zero or lose information in a conversion."),
    ("E0523", "error returned outside its condition", "The implementation returns an error when its `when` does not hold, or returns outputs when it had to return an error."),
    ("E0524", "call precondition not proved", "The implementation calls an operation with arguments that may break its `requires` or the refined types of its inputs."),
    ("E0525", "loop invariant does not hold on entry", "The invariant written for a `while` loop is false the first time the loop is reached."),
    ("E0526", "loop invariant not preserved", "Assuming the invariant and the loop condition, one turn of the loop can end in a state where the invariant is false. The invariant is the only thing known about the loop afterwards, so it must say enough and be kept."),
    ("E0527", "loop may not terminate", "The `decreases` expression of a `while` loop must be non-negative whenever the loop runs and strictly smaller after every turn."),
    ("E0530", "the solver did not conclude", "The solver ran out of time without proving or refuting the obligation. That does not prove the code wrong, but without a proof it is not accepted."),
    ("E0531", "solver not available", "Pacto needs Z3 to prove contracts. Install it or set the PACTO_Z3 variable to the path of the executable."),
    ("E0540", "rustc rejects the code", "The code passed the proof but the Rust compiler, which acts as a second verifier, does not accept it."),
    ("E0610", "size limit exceeded", "A generated function cannot exceed 40 lines or cyclomatic complexity 10. Restructure instead of accumulating."),
    ("E0701", "unstructured output", "The generator must answer with a JSON object that has a `body` field."),
    ("E0702", "generator not available", "No generator is configured, or it could not be run. Use --generator or the PACTO_GENERATOR variable."),
    ("E0710", "fix without a prior diagnosis", "An accepted implementation already exists for this version of the specification. It is replaced only after a counterexample or a failing test."),
    ("E0711", "the fix grew too much", "A fix cannot add more than 15 lines over the previous attempt. Regenerate from scratch instead of patching."),
    ("E0720", "attempts exhausted", "The generator could not meet the specification within the attempt limit. The case escalates to the human with the evidence of every attempt."),
    ("E0730", "no verified implementation", "Nothing is built without verification: every operation needs an implementation that passed the verifier for the current version of its contract."),
    ("E0801", "forbidden construct", "The protocol forbids `unsafe`, macros (including `panic!` and `unreachable!`) and `unwrap`/`expect` in generated code."),
    ("E0802", "outside the verifiable subset", "The MVP verifier only understands `let`, assignment, `if`, `match` on a call, `return`, arithmetic, comparisons, integer conversions, a few methods, calls to operations listed under `uses`, and `while` loops annotated with an invariant and a `decreases` measure."),
];

pub fn lookup(code: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    CATALOG.iter().find(|entry| entry.0 == code)
}

impl Diagnostic {
    pub fn new(code: &'static str, detail: impl Into<String>) -> Self {
        let title = lookup(code).map(|entry| entry.1).unwrap_or("unknown error");
        Diagnostic { code, title, detail: detail.into(), span: None, node: None, counterexample: None }
    }

    pub fn at(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    pub fn on(mut self, node: impl Into<String>) -> Self {
        self.node = Some(node.into());
        self
    }

    pub fn with_counterexample(mut self, values: BTreeMap<String, String>) -> Self {
        self.counterexample = Some(values);
        self
    }

    /// Human-readable format.
    pub fn render(&self, file: &str) -> String {
        let mut out = format!("error[{}]: {}\n  → {}\n", self.code, self.title, self.detail);
        if let Some(values) = &self.counterexample {
            let pairs: Vec<String> = values.iter().map(|(k, v)| format!("{k} = {v}")).collect();
            out.push_str(&format!("  → counterexample: {}\n", pairs.join(", ")));
        }
        if let Some(span) = self.span {
            out.push_str(&format!("  at {}:{}:{}\n", file, span.line, span.col));
        }
        out
    }
}

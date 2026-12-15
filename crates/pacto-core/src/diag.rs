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
    /// The file the error is in, when a project has several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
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
    file: Option<String>,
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
        Diagnostic { file: stored.file, span: stored.span, node: stored.node, counterexample: stored.counterexample, ..base }
    }
}

/// (code, title, long explanation for `pacto explain`).
pub const CATALOG: &[(&str, &str, &str)] = &[
    ("E0001", "file not readable", "The specification file does not exist or could not be read."),
    ("E0002", "unknown operation", "The module declares no operation with that name."),
    ("E0003", "invalid project", "The directory is not a Pacto project, or its `pacto.toml` cannot be read. Run `pacto init` to create one."),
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
    ("E0209", "error not in the catalog", "In a project every error an operation returns is declared once, with `error Name`, in a file under `contracts/errors`. Declare it there or use an existing one."),
    ("E0210", "duplicate module", "Two files declare the same module. Module names are unique across the project."),
    ("E0211", "error declared outside the catalog", "`error Name` declarations live only under `contracts/errors`, so the project has a single list of errors."),
    ("E0213", "duplicate of a shared definition", "A type or an operation repeats one that already exists under `contracts/shared`. Use the shared one instead of declaring it again."),
    ("E0214", "invalid use of an entity", "An entity is a record: a contract names its fields (`account.balance`), a field is an integer, a boolean or another entity but never the entity itself, and a condition on an entity goes in an invariant or in `requires`."),
    ("E0412", "forbidden dependency", "The implementation calls something its contract does not list under `uses`. Dependencies are declared by the human, not chosen by the generator."),
    ("E0420", "effects do not match", "An operation declares exactly the effects it has: those of the operations it uses, and no other. An external operation declares the effect it stands for."),
    ("E0430", "capability missing", "An operation that needs a capability can only be reached by callers that hold it: an operation that uses it declares the same `needs`."),
    ("E0215", "scales differ", "A type declared with `scale N` counts a unit in 10^N parts: `1.250` is a value of scale 3. Only values of the same scale can be added, subtracted or compared. A product has the sum of the scales, a quotient their difference. `truncate(x, N)` brings `x` to scale N, toward zero. A whole number written without a point has scale 0; zero fits every scale."),
    ("E0216", "bits outside a wrapping operation", "`^`, `&`, `|`, `<<` and `>>` work on the bits of a machine word. A contract is otherwise about mathematical integers, which have no bits: write the operation as a `wrapping op`."),
    ("E0217", "invalid wrapping operation", "A `wrapping op` computes over unsigned machine words: `+ - *` wrap and the bit operators exist. It is a function of its inputs only, it calls only wrapping operations, and what it asks of its inputs (`where`, `requires`, the condition of an `error`) is said with names, constants and comparisons, so that a caller outside can establish it."),
    ("E0218", "invalid use of a list", "`type X = list of T max N` is up to N values of one type, N between 1 and 1024. A contract reads a list with `len(x)`, a position `x[i]` or `x[i].field`, and the bounded forms `all`, `any`, `sum` and `count` over positions: `sum(i in 0 .. len(x) where x[i].age > 3: x[i].count)`. A list is a parameter of an ordinary operation; it is not compared whole, refined, or held in a field."),
    ("E0470", "invalid observation", "`observes: name = op(args)` names the results of one call to an external operation listed under `uses`. One name per result, plain public results only, and arguments written over the inputs and what was observed before. The names can be used in `ensures`, `never` and `error`, not in `requires`."),
    ("E0580", "observation not made as declared", "The contract names the answers of calls to an external operation, in the order they are made. The body calls it more times than the contract names on some path, with other arguments than those of the call it is, or inside a loop, so a name cannot be tied to one answer."),
    ("E0460", "invalid store or atomic operation", "An atomic operation loads entities from stores by key, runs one proved operation with no effects, saves every entity that operation returns in place of something it loaded, and declares an error for each thing it loads that may not be there. Keys and arguments are inputs of the operation."),
    ("E0450", "exception without cause", "`non_atomic` takes on purpose the risk of writes that stop halfway. It needs a reason in quotes, and an operation that writes to storage through the operations it uses."),
    ("E0440", "not allowed by the architecture", "`pacto.toml` says which modules form each layer, which layers a layer may depend on and which effects it may have. A shared module never depends on one that is not shared."),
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
    ("E0528", "assertion not proved", "A `/// assert:` line above a statement states something that does not follow from what is known at that point."),
    ("E0530", "the solver did not conclude", "The solver ran out of time without proving or refuting the obligation. That does not prove the code wrong, but without a proof it is not accepted."),
    ("E0531", "solver not available", "Pacto needs Z3 to prove contracts. `pacto setup` downloads the pinned version into Pacto's own directory and checks it against a known hash; otherwise install Z3 yourself and set the PACTO_Z3 variable to the path of the executable."),
    ("E0532", "the solver could not be installed", "`pacto setup` could not fetch or unpack Z3. The message says which step failed. Downloading the archive by hand and setting PACTO_Z3 to the executable inside it does the same thing."),
    ("E0533", "the download does not match its hash", "What came down is not what Pacto expects, byte for byte, so nothing was installed. A truncated or tampered download looks like this; running `pacto setup` again is the first thing to try."),
    ("E0540", "rustc rejects the code", "The code passed the proof but the Rust compiler, which acts as a second verifier, does not accept it."),
    ("E0550", "a secret may leak", "With the same public inputs and different secrets, the implementation can return different public outputs, return a different error, or hand a different value to an external operation. State what may be revealed with `reveals`, or mark the output `secret`."),
    ("E0574", "result of a write thrown away", "The body calls an operation that writes to storage, and nothing it returns or does afterwards depends on what that call answered. The result says whether the write happened. Proved by running the body twice with two different results and finding no difference; naming the result and reading it is not enough."),
    ("E0573", "the same stored entry under two names", "An atomic operation loads two entries of one store whose keys can be equal. Loaded twice, the entry is changed as two separate values and the last one saved wins. Add a `requires` that makes the keys differ."),
    ("E0570", "more than one write", "There is an input for which the implementation writes to storage more than once in one call. If the second write fails, the first one stays. Write once, use an operation that does, or state `non_atomic` with a reason in the contract."),
    ("E0571", "a write before an error", "There is an input for which the implementation writes to storage and then returns an error: the caller is told the operation failed, and something changed. Make every check before the write."),
    ("W0572", "exception not needed", "The contract says `non_atomic`, and this implementation writes at most once and never before an error. The exception can be removed."),
    ("E0560", "quota not kept", "There is an input for which the implementation uses an effect more times than its `quota` allows, or fewer times than it asks for, or the number of uses cannot be bounded."),
    ("E0610", "size limit exceeded", "A generated function cannot exceed 40 lines or cyclomatic complexity 10. Restructure instead of accumulating."),
    ("E0611", "contract size limit exceeded", "A contract file or a module is larger than `pacto.toml` allows. Split it: small units are what keeps the context of a generator small."),
    ("E0701", "unstructured output", "The generator must answer with a JSON object that has a `body` field."),
    ("E0702", "generator not available", "No generator is configured, or it could not be run. Use --generator or the PACTO_GENERATOR variable."),
    ("E0710", "fix without a prior diagnosis", "An accepted implementation already exists for this version of the specification. It is replaced only after a counterexample or a failing test."),
    ("E0711", "the fix grew too much", "A fix cannot add more than 15 lines over the previous attempt. Regenerate from scratch instead of patching."),
    ("E0720", "attempts exhausted", "The generator could not meet the specification within the attempt limit. The case escalates to the human with the evidence of every attempt."),
    ("E0730", "no verified implementation", "Nothing is built without verification: every operation needs an implementation that passed the verifier for the current version of its contract."),
    ("E0731", "generated code was edited", "A file under `impl` differs from what Pacto generated. Generated code is never edited by hand: change the contract and build again."),
    ("E0732", "implementation out of date", "The contract of an operation, or of something it depends on, changed after its implementation was accepted. Build again."),
    ("E0801", "forbidden construct", "The protocol forbids `unsafe`, macros (including `panic!` and `unreachable!`) and `unwrap`/`expect` in generated code."),
    ("E0802", "outside the verifiable subset", "The MVP verifier only understands `let`, assignment, `if`, `match` on a call, `return`, arithmetic, comparisons, integer conversions, a few methods, calls to operations listed under `uses`, and `while` loops annotated with an invariant and a `decreases` measure."),
    ("E0810", "secret in the project", "A file contains what looks like a credential. Secrets live in the environment, never in the repository: remove it and rotate it."),
    ("E0811", "secrets are not protected", "`.env.example` lists names only, without values, and `.env` must be ignored by git."),
];

pub fn lookup(code: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    CATALOG.iter().find(|entry| entry.0 == code)
}

impl Diagnostic {
    pub fn new(code: &'static str, detail: impl Into<String>) -> Self {
        let title = lookup(code).map(|entry| entry.1).unwrap_or("unknown error");
        Diagnostic { code, title, detail: detail.into(), file: None, span: None, node: None, counterexample: None }
    }

    pub fn at(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    pub fn in_file(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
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

    /// Human-readable format. `file` is used when the diagnostic does not name one itself.
    pub fn render(&self, file: &str) -> String {
        let file = self.file.as_deref().unwrap_or(file);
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

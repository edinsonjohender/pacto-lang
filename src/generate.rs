//! The generator is a replaceable component: anything that turns a prompt into a body.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::limits::Limits;
use crate::rustgen;
use serde::Deserialize;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub struct Request<'a> {
    pub op: &'a Operation,
    /// 1 for the first attempt.
    pub attempt: u32,
    /// Why the previous attempt was rejected; empty on the first.
    pub feedback: &'a [Diagnostic],
    pub limits: &'a Limits,
}

/// The structured output of a generator.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Proposal {
    pub body: String,
    /// A change to the specification the generator suggests. Only a human can apply it.
    #[serde(default)]
    pub spec_change: Option<String>,
}

pub trait Generator {
    fn name(&self) -> String;
    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic>;
}

const RULES: &str = "\
- Write only the function body. The signature is fixed.
- Contract arithmetic is over mathematical integers. Your code uses machine integers and must be provably free of overflow and division by zero on every path.
- Allowed: `let` (annotate the type when the initializer is a bare literal), `let mut` and assignment, `if`/`else`, `return`, `+ - * / %`, comparisons, `&& || !`, `as` between integer types (`u128`/`i128` are available as intermediates, up to 2^127-1), `.min() .max() .abs_diff() .saturating_add() .saturating_sub()`, constants such as `u64::MAX`.
- Forbidden: `unsafe`, macros (`panic!`, `unreachable!`, ...), `unwrap`/`expect`, `for`/`loop`/`break`/`continue`, calls to anything not listed under `Operations you may call`, and anything else not listed as allowed.
- Several outputs are returned as a tuple in declared order.
- `while` loops are allowed only with doc comments right above them that state what the verifier may assume:
    /// invariant: i <= n && total == i * step
    /// decreases: n - i
    while i < n { .. }
  Annotations use contract syntax over mathematical integers (`&&`, `||`, `!`, `==>`, comparisons, `+ - * / %`) and may name inputs and local variables. After the loop the verifier knows only the invariant and that the condition is false, so the invariant must say enough to prove the contract. It must hold on entry and after every turn. `decreases` must be non-negative while the loop runs and strictly smaller after every turn.";

const OUTPUT: &str = "\
Answer with one JSON object and nothing else: {\"body\": \"<the Rust body>\"}
If you believe the contract cannot be met, still give your best body and add \"spec_change\": \"<what you would change and why>\". Only a human can change the contract.";

fn feedback(request: &Request) -> String {
    if request.feedback.is_empty() {
        return String::new();
    }
    let errors = serde_json::to_string_pretty(request.feedback).expect("diagnostics serialize");
    format!(
        "\n## Attempt {}: the previous attempt was rejected\n{errors}\nWrite a new body from scratch. Do not patch: a body more than {} lines longer than the previous one is rejected.\n",
        request.attempt, request.limits.max_growth
    )
}

/// The contracts of the operations this one may call. Never their implementations.
fn dependencies(op: &Operation) -> String {
    if op.uses.is_empty() {
        return String::new();
    }
    let describe = |used: &Operation| {
        let enum_text = rustgen::error_enum(used).map(|text| format!("{text}\n")).unwrap_or_default();
        format!("{enum_text}{}\n{}\n", rustgen::signature(used), rustgen::contract(used).join("\n"))
    };
    let listed: Vec<String> = op.uses.iter().map(describe).collect();
    format!(
        "\n## Operations you may call\nYou know only their contracts. Every call must provably meet the `requires` and `where` of the callee; you may rely on its `ensures`.\n\
         An operation that can fail returns a `Result`: handle it with `match callee(..) {{ Ok(x) => .., Err(CalleeError::Name) => .., }}`. Bind several outputs with `let (a, b) = callee(..);`.\n\n{}",
        listed.join("\n")
    )
}

/// Minimal context: the contract of this operation and nothing about the rest of the project.
pub fn prompt(request: &Request) -> String {
    let op = request.op;
    let enum_text = rustgen::error_enum(op).map(|text| format!("{text}\n")).unwrap_or_default();
    let errors_rule = if op.errors.is_empty() {
        String::new()
    } else {
        let name = rustgen::error_enum_name(op);
        format!("\n- Return `Err({name}::<Name>)` exactly when the contract says so, and `Ok(..)` otherwise.")
    };
    format!(
        "You are implementing one operation of a Pacto specification. A verifier, not a person, decides whether your code is accepted.\n\n\
         ## Contract of `{}`\n{}\n\n## Rust signature\n{enum_text}{}\n{}\n## Rules\n{RULES}{errors_rule}\n\
         - At most {} lines and cyclomatic complexity {}.\n\n## Output\n{OUTPUT}\n{}",
        op.name,
        rustgen::contract(op).join("\n"),
        rustgen::signature(op),
        dependencies(op),
        request.limits.max_lines,
        request.limits.max_complexity,
        feedback(request)
    )
}

/// Reads the JSON object out of a generator's answer, tolerating text around it.
pub fn parse_output(text: &str) -> Result<Proposal, Diagnostic> {
    let object = text.find('{').zip(text.rfind('}')).filter(|(start, end)| start < end).map(|(start, end)| &text[start..=end]);
    let Some(object) = object else {
        return Err(Diagnostic::new("E0701", "the answer contains no JSON object"));
    };
    serde_json::from_str(object).map_err(|error| Diagnostic::new("E0701", format!("invalid JSON answer: {error}")))
}

/// Runs an external command: prompt on stdin, structured answer on stdout.
pub struct CommandGenerator {
    pub command: String,
}

impl Generator for CommandGenerator {
    fn name(&self) -> String {
        format!("command:{}", self.command)
    }

    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic> {
        let failed = |why: String| Diagnostic::new("E0702", format!("`{}`: {why}", self.command));
        let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
        let mut child = Command::new(shell)
            .args([flag, &self.command])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let text = prompt(request);
        let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
        let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
        let _ = writer.join();
        if !output.status.success() {
            return Err(failed(String::from_utf8_lossy(&output.stderr).trim().to_string()));
        }
        parse_output(&String::from_utf8_lossy(&output.stdout))
    }
}

/// Replays recorded attempts from `<dir>/<operation>/<attempt>.rs`. Deterministic: for tests and benchmarks.
pub struct FixtureGenerator {
    pub dir: PathBuf,
}

impl Generator for FixtureGenerator {
    fn name(&self) -> String {
        "fixtures".to_string()
    }

    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic> {
        let file = self.dir.join(&request.op.name).join(format!("{}.rs", request.attempt));
        match std::fs::read_to_string(&file) {
            Ok(body) => Ok(Proposal { body, spec_change: None }),
            Err(error) => Err(Diagnostic::new("E0702", format!("{}: {error}", file.display()))),
        }
    }
}

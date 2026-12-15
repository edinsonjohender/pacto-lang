//! What a generator is asked and what it answers. The generator itself is a replaceable component.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use crate::limits::Limits;
use crate::rustgen;
use serde::Deserialize;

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
- Contract arithmetic is over mathematical integers. Your code uses machine integers and must be provably free of overflow and division by zero on every path. In a contract `/` drops the remainder, as in Rust, and `round(a / b)` is the quotient to the nearest whole number, a half away from zero: for values that are not negative, `(a + b / 2) / b` in a type wide enough.
- Allowed: `let` (annotate the type when the initializer is a bare literal), `let mut` and assignment, `if`/`else`, `return`, `+ - * / %`, comparisons, `&& || !`, `as` between integer types (`u128`/`i128` are available as intermediates), `.min() .max() .abs_diff() .saturating_add() .saturating_sub() .saturating_mul()`, constants such as `u64::MAX`.
- Forbidden: `unsafe`, macros (`panic!`, `unreachable!`, ...), `unwrap`/`expect`, `for`/`loop`/`break`/`continue`, calls to anything not listed under `Operations you may call`, and anything else not listed as allowed.
- Several outputs are returned as a tuple in declared order.
- `while` loops are allowed only with doc comments right above them that state what the verifier may assume:
    /// invariant: i <= n && total == i * step
    /// decreases: n - i
    while i < n { .. }
  Annotations use contract syntax over mathematical integers (`&&`, `||`, `!`, `==>`, comparisons, `+ - * / %`) and may name inputs and local variables. After the loop the verifier knows only the invariant and that the condition is false, so the invariant must say enough to prove the contract. It must hold on entry and after every turn. `decreases` must be non-negative while the loop runs and strictly smaller after every turn.
- A doc comment `/// assert: <condition>` right above a `let`, a `while`, an `if` or a `return` gives the verifier a step: it is proved at that point and known from there on. It is never needed for a simple body. Use it when the verifier answers `did not conclude` and names what it left open: state the fact that links what is known to it, such as two expressions being equal (`/// assert: start + j == len(list)`).";

/// What a body does with a list, added to the rules of an operation that has one in sight.
const LIST_RULES: &str = "
- Lists. A list type is given under `Records` with all it offers: `Name::new()` (empty), `.len()` (a `usize`), `list[i]` and `list[i].field` to read, the same on the left of `=` or `+=` to write, and `.push(value)`. Nothing else: no iterators, no `for`, no `pop`. A list is copied like a number: `let mut after = brood;`.
  The verifier must prove that every position read or written is below `.len()`, and that every `push` finds room. Positions are `usize`: write `let mut i: usize = 0;` and convert what you read with `as`.
  In a contract and in loop annotations: `len(list)`, `list[i]`, `list[i].field`, and the bounded forms `all(k in a .. b: cond)`, `any(k in a .. b: cond)`, `sum(k in a .. b: number)`, `count(k in a .. b: cond)`, each with an optional `where cond` before the colon. A loop over a list needs an invariant that says, with these forms, what holds of the positions already visited (`total == sum(k in 0 .. i: list[k].count)`), and of the list being built (`len(after) == i && all(k in 0 .. i: after[k].age == brood[k].age + 1)`). When you change a list in place, the invariant must also say that the positions not yet visited are as they were. If a value you write into a list has conditions (`where`), the invariant must carry them for the positions written so far.";

/// The rules of a wrapping operation: machine words, where the others have mathematical integers.
const WORD_RULES: &str = "\
- Write only the function body. The signature is fixed.
- This is a wrapping operation: the contract is over unsigned machine words. In it `+ - *` wrap at the width of their operands, a literal takes the width of what it meets, and `^ & | << >>` are the operators on bits, with the precedence they have in Rust.
- In your code `+ - *` written plainly must still be provably free of overflow. Where the contract wraps, say so: `.wrapping_add() .wrapping_sub() .wrapping_mul()`.
- Allowed: `let` (annotate the type when the initializer is a bare literal), `let mut` and assignment, `if`/`else`, `return`, `+ - * / %`, `^ & | << >>` and `!` on words, their assignment forms (`^=`, `<<=`, ...), comparisons, `&& || !`, `as` between unsigned integer types (to a narrower one it keeps the low bits; `u128` is available), `.min() .max()`, constants such as `u64::MAX`. A shift must be provably by less than the width of what it shifts.
- Forbidden: `unsafe`, macros (`panic!`, `unreachable!`, ...), `unwrap`/`expect`, every loop, signed integers, calls to anything not listed under `Operations you may call`, and anything else not listed as allowed.
- Several outputs are returned as a tuple in declared order.";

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
        let place = if used.module() == op.module() {
            String::new()
        } else {
            let (call, errors) = (rustgen::call_path(op, used), rustgen::error_enum_path(op, used));
            format!("// Declared in module `{}`: call it as `{call}(..)`; its errors, if any, are `{errors}::Name`.\n", used.module())
        };
        format!("{place}{enum_text}{}\n{}\n", rustgen::signature(used), rustgen::contract(used).join("\n"))
    };
    let listed: Vec<String> = op.uses.iter().map(describe).collect();
    format!(
        "\n## Operations you may call\nYou know only their contracts. Every call must provably meet the `requires` and `where` of the callee; you may rely on its `ensures`.\n\
         An operation that can fail returns a `Result`: handle it with `match callee(..) {{ Ok(x) => .., Err(CalleeError::Name) => .., }}`. Bind several outputs with `let (a, b) = callee(..);`.\n\n{}",
        listed.join("\n")
    )
}

/// The entities in the signature: what they are in Rust, and the only ways to handle them.
fn entities(op: &Operation) -> String {
    let records = rustgen::records(op);
    if records.is_empty() {
        return String::new();
    }
    format!(
        "\n## Records\n{records}\nRead a field as `account.balance`. Build a new value with a literal, `Name {{ field: value, ..other }}`; a record has no methods. \
         The contract names fields the same way, and its `where` lines include the invariants: assume them for every input, prove them for every output.\n"
    )
}

/// What an operation with effects or secrets has to know beyond its contract.
fn boundaries(op: &Operation) -> String {
    let mut text = String::new();
    if !op.hosts().is_empty() {
        text.push_str(
            "\n## Effects\nThis operation reaches the outside world only through `host`, its first parameter. Pass it as the first argument to every operation \
             you call whose signature takes it: `callee(host, ..)`. Do nothing else with it. Two calls to the same operation may return different values.\n",
        );
    }
    text.push_str(&storage(op));
    text.push_str(&crate::observe::told(op));
    if op.handles_secrets() {
        let reveal = match op.reveals.is_empty() {
            true => "Nothing about them may be revealed.".to_string(),
            false => "The only thing that may be learned about them is the value of each `reveals` expression.".to_string(),
        };
        text.push_str(&format!(
            "\n## Secrets\nThe inputs listed under `secret:` are secret. {reveal} The verifier runs your code twice with different secrets and the same \
             public inputs: every output not listed under `secret:`, which error is returned, whether an operation that takes `host` is called and every \
             argument it receives that is not secret must come out the same. Do not branch on a secret to decide any of those. No loops.\n"
        ));
    }
    text
}

/// The names of the outputs in the order the signature returns them: its types alone do not say.
fn returned(op: &Operation) -> String {
    let names: Vec<&str> = crate::ir::slots(&op.outputs).iter().map(|slot| slot.name).collect();
    if names.len() < 2 {
        return String::new();
    }
    format!("The values returned are, in this order: `({})`. The contract calls them by these names.\n", names.join(", "))
}

/// Minimal context: the contract of this operation and nothing about the rest of the project.
pub fn prompt(request: &Request) -> String {
    let op = request.op;
    let enum_text = rustgen::error_enum(op).map(|text| format!("{text}\n")).unwrap_or_default();
    let errors_rule = if op.errors.is_empty() {
        String::new()
    } else {
        let name = rustgen::error_enum_name(op);
        let order = if op.errors.len() > 1 { " When several error conditions hold, the first one declared wins." } else { "" };
        format!("\n- Return `Err({name}::<Name>)` exactly when the contract says so, and `Ok(..)` otherwise.{order}")
    };
    let in_sight = || std::iter::once(op).chain(&op.uses).flat_map(|op| op.inputs.iter().chain(&op.outputs));
    let lists = in_sight().any(|var| var.part.as_ref().is_some_and(|part| part.positions > 0));
    let errors_rule = format!("{errors_rule}{}", if lists { LIST_RULES } else { "" });
    format!(
        "You are implementing one operation of a Pacto specification. A verifier, not a person, decides whether your code is accepted.\n\n\
         ## Contract of `{}`\n{}\n\n## Rust signature\n{enum_text}{}\n{}{}{}{}\n## Rules\n{}{errors_rule}\n\
         - At most {} lines and cyclomatic complexity {}.\n\n## Output\n{OUTPUT}\n{}",
        op.name,
        rustgen::contract(op).join("\n"),
        rustgen::signature(op),
        returned(op),
        entities(op),
        boundaries(op),
        dependencies(op),
        if op.wrapping { WORD_RULES } else { RULES },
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

/// What a body that writes to storage has to respect, and what its contract left aside.
fn storage(op: &Operation) -> String {
    if !op.writes || op.external {
        return String::new();
    }
    let aside = |name: &str| op.non_atomic.iter().find(|excuse| excuse.risk == name);
    let mut text =
        "\n## Storage\nThis operation writes to storage. Use the result of every call that writes: it says whether the write happened.\n"
            .to_string();
    match aside("several_writes") {
        Some(excuse) => text.push_str(&format!("The contract lets it write more than once: \"{}\".\n", excuse.reason)),
        None => text.push_str("In one call, make at most one call to an operation whose contract says `effects: storage(write)`.\n"),
    }
    match aside("write_before_error") {
        Some(excuse) => text.push_str(&format!("The contract lets it return an error after writing: \"{}\".\n", excuse.reason)),
        None => text.push_str(
            "Write only after every check that returns an error: on a path that returns an error nothing may have been written.\n",
        ),
    }
    text
}

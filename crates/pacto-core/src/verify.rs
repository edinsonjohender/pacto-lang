//! Contracts → proof obligations → errors with a counterexample.

use crate::ast::Base;
use crate::diag::Diagnostic;
use crate::ir::{Clause, Operation, Term, Var};
use crate::smt::{self, Answer, Prover, Query, Sort};

mod shown;

pub(crate) use shown::{every_in_range, inputs_shown, shown};

/// An implementation as the verifier sees it: its paths and its internal checks.
/// Every expression is SMT over the inputs of the operation.
#[derive(Debug, Clone, Default)]
pub struct Body {
    pub paths: Vec<Path>,
    pub checks: Vec<Check>,
    /// Symbols that stand for the results of calls to other operations.
    pub fresh: Vec<(String, Sort)>,
    /// What the contracts of the called operations say about those symbols.
    pub facts: Vec<String>,
    /// Every call to another operation, in the order the body makes them.
    pub calls: Vec<Call>,
}

/// One call to another operation, as the verifier sees it.
#[derive(Debug, Clone)]
pub struct Call {
    pub callee: Operation,
    /// Conditions under which the call is made.
    pub when: Vec<String>,
    /// One expression per input variable of the callee, and one symbol per output variable.
    pub args: Vec<String>,
    pub results: Vec<String>,
    /// Symbols for what the callee observed of the outside while it ran.
    pub seen: Vec<String>,
    /// Made inside a loop: how many times is not known.
    pub in_loop: bool,
}

#[derive(Debug, Clone)]
pub struct Path {
    /// Conditions under which this path is taken.
    pub when: Vec<String>,
    pub outcome: Outcome,
}

#[derive(Debug, Clone)]
pub enum Outcome {
    /// One expression per declared output, in order.
    Values(Vec<String>),
    Error(String),
}

/// Something that must hold inside the body (no overflow, no division by zero).
#[derive(Debug, Clone)]
pub struct Check {
    pub code: &'static str,
    /// Extra (label, expression) pairs worth showing in a counterexample.
    pub show: Vec<(String, String)>,
    pub when: Vec<String>,
    pub goal: String,
    pub detail: String,
}

pub(crate) struct Obligation {
    pub(crate) code: &'static str,
    pub(crate) node: String,
    pub(crate) detail: String,
    pub(crate) query: Query,
    /// Labels for `query.show`, in the same order.
    pub(crate) labels: Vec<String>,
}

pub fn sort(var: &Var) -> Sort {
    match var.ty {
        Base::Bool if var.many() => Sort::Bools,
        Base::Int(int) if var.many() => Sort::Ints(int),
        Base::Bool => Sort::Bool,
        Base::Int(int) if var.word => Sort::Bits(int.bits),
        Base::Int(_) => Sort::Int,
    }
}

pub(crate) fn range(var: &Var) -> Option<String> {
    let Base::Int(int) = var.ty else { return None };
    if var.word {
        // A word has exactly the values of its type.
        return None;
    }
    let name = smt::name(&var.name);
    if var.many() {
        return Some(every_in_range(&name, int));
    }
    Some(format!("(and (>= {name} {}) (<= {name} {}))", smt::int(int.min()), int.max()))
}

pub(crate) fn terms(clauses: &[Clause]) -> impl Iterator<Item = String> + '_ {
    clauses.iter().map(|clause| smt::term(&clause.term))
}

/// What the implementation may take for granted: ranges, input refinements and `requires`.
fn assumptions(op: &Operation) -> Vec<String> {
    let known = || op.inputs.iter().chain(crate::observe::vars(op));
    let mut facts: Vec<String> = known().filter_map(range).collect();
    facts.extend(known().flat_map(|var| terms(&var.refinements)));
    facts.extend(terms(&op.requires));
    facts
}

/// What a caller must establish: input refinements and `requires`.
pub fn precondition(op: &Operation) -> String {
    let parts: Vec<String> = op.inputs.iter().flat_map(|var| terms(&var.refinements)).chain(terms(&op.requires)).collect();
    smt::and(&parts)
}

/// What a caller may assume about returned outputs: refinements, `ensures`, and no `never`.
pub fn postcondition(op: &Operation) -> String {
    let positive = op.outputs.iter().flat_map(|var| terms(&var.refinements)).chain(terms(&op.ensures));
    let parts: Vec<String> = positive.chain(terms(&op.never).map(|term| smt::not(&term))).collect();
    smt::and(&parts)
}

/// Evaluates `goal` with each variable standing for the given expression.
pub fn bind(vars: &[Var], values: &[String], goal: &str) -> String {
    if vars.is_empty() {
        return goal.to_string();
    }
    let bindings: Vec<String> = vars.iter().zip(values).map(|(var, value)| format!("({} {value})", smt::name(&var.name))).collect();
    format!("(let ({}) {goal})", bindings.join(" "))
}

/// Exact condition under which error `index` is returned: its own and no earlier one.
pub fn error_condition(op: &Operation, index: usize) -> String {
    let mut parts: Vec<String> = terms(&[op.errors[index].when.clone()]).collect();
    parts.extend(op.errors[..index].iter().map(|case| smt::not(&smt::term(&case.when.term))));
    smt::and(&parts)
}

pub fn no_error(op: &Operation) -> String {
    smt::and(&op.errors.iter().map(|case| smt::not(&smt::term(&case.when.term))).collect::<Vec<_>>())
}

/// Binds the output names to the expressions a path returns.
fn with_outputs(op: &Operation, values: &[String], goal: &str) -> String {
    bind(&op.outputs, values, goal)
}

struct Builder<'a> {
    op: &'a Operation,
    found: Vec<Obligation>,
}

impl Builder<'_> {
    fn push(&mut self, code: &'static str, node: &str, detail: String, when: &[String], goal: String, outputs: &[String]) {
        let extra: Vec<(String, String)> = self.op.outputs.iter().zip(outputs).flat_map(|(var, value)| shown(var, value)).collect();
        self.push_showing(code, node, detail, when, goal, &extra);
    }

    /// Like `push`, with extra labelled expressions to report in a counterexample.
    fn push_showing(&mut self, code: &'static str, node: &str, detail: String, when: &[String], goal: String, extra: &[(String, String)]) {
        let (inputs, asked) = inputs_shown(self.op);
        let labels = inputs.into_iter().chain(extra.iter().map(|(label, _)| label.clone())).collect();
        let show = asked.into_iter().chain(extra.iter().map(|(_, value)| value.clone())).collect();
        let query = Query { assumptions: when.to_vec(), goal, show };
        self.found.push(Obligation { code, node: node.to_string(), detail, query, labels });
    }

    fn error_path(&mut self, path: &Path, error: &str) {
        let op = self.op;
        let Some(index) = op.errors.iter().position(|case| case.name == error) else {
            let detail = format!("returns error `{error}`, which the operation does not declare");
            return self.push("E0523", &op.id, detail, &path.when, "false".to_string(), &[]);
        };
        let case = &op.errors[index];
        let earlier = if index == 0 { "" } else { ", or an error declared before it applies" };
        let detail = format!("returns `{error}` where `{}` does not hold{earlier}", case.when.text);
        self.push("E0523", &case.id, detail, &path.when, error_condition(op, index), &[]);
    }

    fn value_path(&mut self, path: &Path, values: &[String]) {
        let op = self.op;
        if !op.errors.is_empty() {
            let detail = "returns outputs in a case where it had to return an error".to_string();
            self.push("E0523", &op.id, detail, &path.when, no_error(op), values);
        }
        let mut when = path.when.clone();
        when.push(no_error(op));
        let positive = op.outputs.iter().flat_map(|var| &var.refinements).chain(&op.ensures);
        for clause in positive {
            let goal = with_outputs(op, values, &smt::term(&clause.term));
            self.push("E0520", &clause.id, format!("`{}` does not hold", clause.text), &when, goal, values);
        }
        for clause in &op.never {
            let goal = with_outputs(op, values, &smt::not(&smt::term(&clause.term)));
            self.push("E0521", &clause.id, format!("`{}` can happen", clause.text), &when, goal, values);
        }
    }
}

fn obligations(op: &Operation, body: &Body) -> Vec<Obligation> {
    let mut builder = Builder { op, found: Vec::new() };
    builder.found.extend(crate::quota::obligations(op, body));
    for check in &body.checks {
        builder.push_showing(check.code, &op.id, check.detail.clone(), &check.when, check.goal.clone(), &check.show);
    }
    for path in &body.paths {
        match &path.outcome {
            Outcome::Error(error) => builder.error_path(path, error),
            Outcome::Values(values) => builder.value_path(path, values),
        }
    }
    builder.found
}

fn diagnose(obligation: Obligation, answers: Vec<Answer>) -> Option<Diagnostic> {
    let open = shown::left_open(&obligation.detail, &answers);
    let values = match together(answers) {
        Answer::Proved => return None,
        Answer::Unknown => {
            let detail = format!("the solver did not conclude: {}{open}", obligation.detail);
            return Some(Diagnostic::new("E0530", detail).on(obligation.node));
        }
        Answer::Refuted(values) => values,
    };
    let counterexample = shown::counterexample(obligation.labels, &values);
    Some(Diagnostic::new(obligation.code, obligation.detail).on(obligation.node).with_counterexample(counterexample))
}

fn consts(op: &Operation) -> Vec<(String, Sort)> {
    op.inputs.iter().chain(&op.outputs).chain(crate::observe::vars(op)).map(|var| (var.name.clone(), sort(var))).collect()
}

/// The answer to a goal from the answers to its conditions: a counterexample to one is one to all.
fn together(answers: Vec<Answer>) -> Answer {
    let refuted = answers.iter().find(|answer| matches!(answer, Answer::Refuted(_))).cloned();
    let proved = answers.iter().all(|answer| *answer == Answer::Proved);
    refuted.unwrap_or(if proved { Answer::Proved } else { Answer::Unknown })
}

pub(crate) fn solve(consts: &[(String, Sort)], base: &[String], found: Vec<Obligation>, solver: &dyn Prover) -> Vec<Diagnostic> {
    if found.is_empty() {
        return Vec::new();
    }
    // A goal about every position of a list is asked one condition at a time.
    let parts: Vec<Vec<String>> = found.iter().map(|o| smt::conjuncts(&o.query.goal)).collect();
    let asked = |(o, parts): (&Obligation, &Vec<String>)| {
        parts.iter().map(|goal| Query { goal: goal.clone(), ..o.query.clone() }).collect::<Vec<_>>()
    };
    let queries: Vec<Query> = found.iter().zip(&parts).flat_map(asked).collect();
    let mut answers = match solver.prove(consts, base, &queries) {
        Ok(answers) => answers.into_iter(),
        Err(error) => return vec![error],
    };
    let answers: Vec<Vec<Answer>> = parts.iter().map(|parts| answers.by_ref().take(parts.len()).collect()).collect();
    let mut errors: Vec<Diagnostic> = Vec::new();
    for diagnostic in found.into_iter().zip(answers).filter_map(|(o, a)| diagnose(o, a)) {
        // The same contract can fail on several paths: the first is enough.
        if !errors.iter().any(|e| (e.code, &e.node, &e.detail) == (diagnostic.code, &diagnostic.node, &diagnostic.detail)) {
            errors.push(diagnostic);
        }
    }
    errors
}

/// Proves that an implementation meets the contract of its operation.
pub fn verify(op: &Operation, body: &Body, solver: &dyn Prover) -> Vec<Diagnostic> {
    verify_counted(op, body, solver).0
}

/// Like `verify`, and also reports how many obligations were sent to the solver.
pub fn verify_counted(op: &Operation, body: &Body, solver: &dyn Prover) -> (Vec<Diagnostic>, usize) {
    let mut found = obligations(op, body);
    found.extend(crate::atomic::obligations(op, body));
    found.extend(crate::observe::obligations(op, body));
    let count = found.len();
    let symbols: Vec<(String, Sort)> = consts(op).into_iter().chain(body.fresh.iter().cloned()).collect();
    let base: Vec<String> = assumptions(op).into_iter().chain(body.facts.iter().cloned()).chain(crate::observe::facts(op, body)).collect();
    let mut errors = crate::quota::unbounded(op, body);
    errors.extend(crate::atomic::unbounded(op, body));
    errors.extend(crate::observe::unbounded(op, body));
    errors.extend(solve(&symbols, &base, found, solver));
    let (ignored, asked) = crate::depends::check(op, body, &symbols, &base, solver);
    errors.extend(ignored);
    let count = count + asked;
    if !op.handles_secrets() {
        return (errors, count);
    }
    // A second run of the same body, to compare with the first.
    let (primed, facts, flows) = crate::flow::obligations(op, body, &base);
    let flow_count = flows.len();
    let symbols: Vec<(String, Sort)> = symbols.into_iter().chain(primed).collect();
    let base: Vec<String> = base.into_iter().chain(facts).collect();
    errors.extend(solve(&symbols, &base, flows, solver));
    (errors, count + flow_count)
}

/// Condition under which evaluating `term` does not divide by zero; `None` if it never divides.
fn defined(term: &Term) -> Option<String> {
    use crate::ast::BinOp::*;
    let Term::Bin { op, lhs, rhs } = term else {
        return match term {
            Term::Un { arg, .. } => defined(arg),
            Term::Round { num, den } => {
                let parts: Vec<String> = [defined(num), defined(den), Some(smt::nonzero(den))].into_iter().flatten().collect();
                Some(smt::and(&parts))
            }
            Term::Len(_) | Term::At { .. } | Term::Fold { .. } => defined(&crate::ir::expand(term)),
            Term::Select { index, .. } => defined(index),
            Term::Quant { var, body, .. } => defined(body).map(|inside| smt::quantified(true, var, &inside, &[])),
            Term::Total { var, from, to, body } => {
                let inside = defined(body).map(|inside| smt::quantified(true, var, &inside, &[]));
                let parts: Vec<String> = [defined(from), defined(to), inside].into_iter().flatten().collect();
                (!parts.is_empty()).then(|| smt::and(&parts))
            }
            Term::Ite { cond, then, other } => {
                let chosen = [(smt::term(cond), defined(then)), (smt::not(&smt::term(cond)), defined(other))];
                let sides = chosen.into_iter().filter_map(|(when, side)| side.map(|side| format!("(=> {when} {side})")));
                let parts: Vec<String> = defined(cond).into_iter().chain(sides).collect();
                (!parts.is_empty()).then(|| smt::and(&parts))
            }
            _ => None,
        };
    };
    let (left, right) = (defined(lhs), defined(rhs));
    // Logical operators short-circuit: the right side is evaluated only when needed.
    let guard = match op {
        And | Implies => Some(smt::term(lhs)),
        Or => Some(smt::not(&smt::term(lhs))),
        _ => None,
    };
    let right = match (guard, right) {
        (Some(guard), Some(right)) => Some(format!("(=> {guard} {right})")),
        (_, right) => right,
    };
    let divisor = matches!(op, Div | Rem).then(|| smt::nonzero(rhs));
    let parts: Vec<String> = [left, right, divisor].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| smt::and(&parts))
}

/// Walks the clauses in order; each may rely on the earlier ones that accumulate.
struct Wellformed<'a> {
    op: &'a Operation,
    known: Vec<String>,
    found: Vec<Obligation>,
}

impl Wellformed<'_> {
    fn visit(&mut self, clauses: &[Clause], accumulate: bool) {
        for clause in clauses {
            if let Some(goal) = defined(&clause.term) {
                let detail = format!("`{}` may divide by zero", clause.text);
                let (labels, show) = inputs_shown(self.op);
                let query = Query { assumptions: self.known.clone(), goal, show };
                self.found.push(Obligation { code: "E0502", node: clause.id.clone(), detail, query, labels });
            }
            if accumulate {
                self.known.push(smt::term(&clause.term));
            }
        }
    }
}

/// Checks the specification alone: contracts well defined and not contradictory.
pub fn check_spec(op: &Operation, solver: &dyn Prover) -> Vec<Diagnostic> {
    let mut pass = Wellformed { op, known: op.inputs.iter().filter_map(range).collect(), found: Vec::new() };
    for var in &op.inputs {
        pass.visit(&var.refinements, true);
    }
    pass.visit(&op.requires, true);
    let errors: Vec<Clause> = op.errors.iter().map(|case| case.when.clone()).collect();
    pass.visit(&errors, false);
    pass.known.push(no_error(op));
    pass.known.extend(op.outputs.iter().filter_map(range));
    for var in &op.outputs {
        pass.visit(&var.refinements, true);
    }
    pass.visit(&op.ensures, true);
    pass.visit(&op.never, false);
    let mut errors = solve(&consts(op), &[], pass.found, solver);
    if errors.is_empty() {
        errors.extend(contradiction(op, solver));
    }
    errors
}

/// If the assumptions prove `false`, no input satisfies them.
fn contradiction(op: &Operation, solver: &dyn Prover) -> Option<Diagnostic> {
    let query = Query { assumptions: assumptions(op), goal: "false".to_string(), show: Vec::new() };
    match solver.prove(&consts(op), &[], &[query]) {
        Ok(answers) if answers == [Answer::Proved] => {
            let detail = "no input satisfies both the refined types and the `requires` clauses";
            Some(Diagnostic::new("E0501", detail).on(&op.id))
        }
        Ok(_) => None,
        Err(error) => Some(error),
    }
}

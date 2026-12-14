//! Secrets: a proof that nothing public depends on them, beyond what the contract says may be revealed.
//!
//! The body is run twice in one formula. The second run has other values for the secret inputs and
//! the same values for everything else. If some public output, or which error is returned, or what
//! is handed to an external operation could differ between the two runs, a secret has leaked.

use crate::ir::{Operation, Var};
use crate::smt::{self, Query, Sort};
use crate::verify::{self, Body, Call, Obligation, Outcome, Path};

/// The same expression in the second run: every symbol that may differ gets a prime.
pub(crate) struct Second {
    pub(crate) symbols: Vec<String>,
}

impl Second {
    fn new(op: &Operation, body: &Body) -> Second {
        let secrets = op.inputs.iter().filter(|var| var.secret).map(|var| var.name.clone());
        // What the contract observed is an answer of the outside too: it may differ between the runs.
        let answers = body.fresh.iter().map(|(name, _)| name.clone()).chain(crate::observe::vars(op).map(|var| var.name.clone()));
        Second { symbols: secrets.chain(answers).collect() }
    }

    pub(crate) fn of(&self, text: &str) -> String {
        self.symbols.iter().fold(text.to_string(), |text, symbol| text.replace(&smt::name(symbol), &smt::name(&format!("{symbol}'"))))
    }

    pub(crate) fn all(&self, texts: &[String]) -> Vec<String> {
        texts.iter().map(|text| self.of(text)).collect()
    }

    /// `value` is the same in both runs.
    pub(crate) fn same(&self, value: &str) -> String {
        format!("(= {value} {})", self.of(value))
    }
}

fn public<'v>(vars: &'v [Var], values: &'v [String]) -> impl Iterator<Item = &'v String> {
    vars.iter().zip(values).filter(|(var, _)| !var.secret).map(|(_, value)| value)
}

/// What a callee does not let out: with the same public arguments, and the same value for what it
/// may reveal, its public results are the same. It was proved for the callee, or declared for a host.
fn relation(second: &Second, call: &Call) -> Vec<String> {
    let callee = &call.callee;
    let mut agree: Vec<String> = public(&callee.inputs, &call.args).map(|arg| second.same(arg)).collect();
    agree.extend(callee.reveals.iter().map(|clause| second.same(&verify::bind(&callee.inputs, &call.args, &smt::term(&clause.term)))));
    let results: Vec<String> = public(&callee.outputs, &call.results).map(|result| second.same(result)).collect();
    let mut facts = vec![format!("(=> {} {})", smt::and(&agree), smt::and(&results))];
    if !callee.external {
        // Proved code is a function: the same arguments give the same results, secret or not.
        let all: Vec<String> = call.args.iter().map(|arg| second.same(arg)).collect();
        let every: Vec<String> = call.results.iter().map(|result| second.same(result)).collect();
        facts.push(format!("(=> {} {})", smt::and(&all), smt::and(&every)));
    }
    facts
}

fn same_outcome(second: &Second, op: &Operation, first: &Path, other: &Path) -> Vec<(Option<String>, String)> {
    match (&first.outcome, &other.outcome) {
        (Outcome::Error(a), Outcome::Error(b)) => vec![(None, (a == b).to_string())],
        (Outcome::Values(a), Outcome::Values(b)) => {
            let public = op.outputs.iter().zip(a.iter().zip(b)).filter(|(var, _)| !var.secret);
            public.map(|(var, (a, b))| (Some(var.name.clone()), format!("(= {a} {})", second.of(b)))).collect()
        }
        _ => vec![(None, "false".to_string())],
    }
}

struct Flow<'a> {
    op: &'a Operation,
    second: Second,
    show: Vec<String>,
    labels: Vec<String>,
    found: Vec<Obligation>,
}

impl Flow<'_> {
    fn push(&mut self, detail: String, goal: String) {
        let query = Query { assumptions: Vec::new(), goal, show: self.show.clone() };
        self.found.push(Obligation { code: "E0550", node: self.op.id.clone(), detail, query, labels: self.labels.clone() });
    }

    /// Every pair of ways out, one per run: the same kind of result, and the same public outputs.
    fn results(&mut self, body: &Body) {
        let mut kind = Vec::new();
        let mut outputs: Vec<(String, Vec<String>)> = Vec::new();
        for (first, other) in body.paths.iter().flat_map(|first| body.paths.iter().map(move |other| (first, other))) {
            let together = smt::and(&[smt::and(&first.when), self.second.of(&smt::and(&other.when))]);
            for (output, same) in same_outcome(&self.second, self.op, first, other) {
                let implied = format!("(=> {together} {same})");
                match output {
                    None => kind.push(implied),
                    Some(name) => match outputs.iter_mut().find(|(known, _)| *known == name) {
                        Some((_, goals)) => goals.push(implied),
                        None => outputs.push((name, vec![implied])),
                    },
                }
            }
        }
        if !kind.is_empty() {
            self.push("whether it returns outputs, or which error, depends on a secret".to_string(), smt::and(&kind));
        }
        for (name, goals) in outputs {
            self.push(format!("`{name}` depends on a secret"), smt::and(&goals));
        }
    }

    /// What reaches the outside is public: that a call with effects is made, and every argument of it
    /// not marked secret. An operation with effects that is not external reaches the host on its own,
    /// and its proof only covers the arguments it was told are secret.
    fn sinks(&mut self, body: &Body) {
        for call in body.calls.iter().filter(|call| !call.callee.effects.is_empty()) {
            let (when, name) = (smt::and(&call.when), &call.callee.id);
            self.push(format!("whether `{name}` is called depends on a secret"), self.second.same(&when));
            for (var, arg) in call.callee.inputs.iter().zip(&call.args).filter(|(var, _)| !var.secret) {
                let goal = format!("(=> {when} {})", self.second.same(arg));
                self.push(format!("a secret may reach `{name}` through its argument `{}`", var.name), goal);
            }
        }
    }
}

/// The proof obligations of an operation that handles secrets, with the symbols and facts of the second run.
pub(crate) fn obligations(op: &Operation, body: &Body, base: &[String]) -> (Vec<(String, Sort)>, Vec<String>, Vec<Obligation>) {
    let second = Second::new(op, body);
    let named = op.inputs.iter().chain(crate::observe::vars(op)).map(|var| (var.name.clone(), verify::sort(var)));
    let sorts = named.chain(body.fresh.iter().cloned());
    let primed = |(name, sort): (String, Sort)| second.symbols.contains(&name).then(|| (format!("{name}'"), sort));
    let consts: Vec<(String, Sort)> = sorts.filter_map(primed).collect();
    let mut facts = second.all(base);
    facts.extend(op.reveals.iter().map(|clause| second.same(&smt::term(&clause.term))));
    facts.extend(body.calls.iter().flat_map(|call| relation(&second, call)));
    let inputs = op.inputs.iter().map(|var| var.name.clone());
    let other = op.inputs.iter().filter(|var| var.secret).map(|var| format!("{}'", var.name));
    let labels: Vec<String> = inputs.chain(other).collect();
    let show = labels.iter().map(|label| smt::name(label)).collect();
    let mut flow = Flow { op, second, show, labels, found: Vec::new() };
    flow.results(body);
    flow.sinks(body);
    (consts, facts, flow.found)
}

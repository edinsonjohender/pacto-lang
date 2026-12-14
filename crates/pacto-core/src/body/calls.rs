//! Calls to other operations, known only by their contracts.

use super::*;

/// A call to another operation, as far as its contract tells.
pub(super) struct Called<'a> {
    pub(super) op: &'a Operation,
    /// How the caller names the error enum of the callee.
    pub(super) error_enum: String,
    /// Condition under which the callee returns outputs.
    pub(super) ok: String,
    /// Condition under which the callee returns each of its errors.
    pub(super) errors: Vec<(String, String)>,
    /// What the callee returns, one record per declared output.
    pub(super) outputs: Vec<Fields>,
}

/// One arm of a `match` on a call.
pub(super) struct Arm<'e> {
    pub(super) cond: String,
    pub(super) bindings: Vec<(String, Value)>,
    pub(super) body: &'e Expr,
}

/// Names the outputs of a call the way a pattern such as `x`, `(a, b)` or `_` asks.
pub(super) fn bind_pattern(pattern: &syn::Pat, outputs: &[Fields]) -> Res<Vec<(String, Value)>> {
    let unsupported = || outside(format!("pattern `{}` for {} outputs", show(pattern), outputs.len()));
    let elems: Vec<&syn::Pat> = match pattern {
        syn::Pat::Wild(_) => return Ok(Vec::new()),
        syn::Pat::Tuple(tuple) => tuple.elems.iter().collect(),
        single => vec![single],
    };
    if elems.len() != outputs.len() {
        return Err(unsupported());
    }
    let mut bound = State { env: Vec::new(), alive: Vec::new() };
    for (elem, fields) in elems.into_iter().zip(outputs) {
        match elem {
            syn::Pat::Ident(ident) => bind_record(&ident.ident.to_string(), fields.clone(), &mut bound),
            syn::Pat::Wild(_) => {}
            _ => return Err(unsupported()),
        }
    }
    Ok(bound.env)
}

impl Called<'_> {
    /// The value of a call used as an expression: only for operations that cannot fail.
    pub(super) fn plain(&self) -> Res<&[Fields]> {
        if self.op.errors.is_empty() {
            return Ok(&self.outputs);
        }
        Err(outside(format!("`{}` can fail; handle its result with `match`", self.op.name)))
    }

    pub(super) fn arm<'e>(&self, arm: &'e syn::Arm) -> Res<Arm<'e>> {
        let unsupported = || outside(format!("`match` arm `{}`", show(&arm.pat)));
        let syn::Pat::TupleStruct(pattern) = &arm.pat else { return Err(unsupported()) };
        let inner = pattern.elems.first().filter(|_| pattern.elems.len() == 1 && arm.guard.is_none()).ok_or_else(unsupported)?;
        let (cond, bindings) = match show(&pattern.path).as_str() {
            "Ok" => (self.ok.clone(), bind_pattern(inner, &self.outputs)?),
            "Err" if matches!(inner, syn::Pat::Wild(_)) => (smt::not(&self.ok), Vec::new()),
            "Err" => {
                let path = show(inner).replace(' ', "");
                let name = path.strip_prefix(&format!("{}::", self.error_enum));
                let found = name.and_then(|name| self.errors.iter().find(|(known, _)| known == name));
                (found.ok_or_else(unsupported)?.1.clone(), Vec::new())
            }
            _ => return Err(unsupported()),
        };
        Ok(Arm { cond, bindings, body: &arm.body })
    }
}

impl<'a> Exec<'a> {
    /// The declared dependency a call names, if it names one.
    pub(super) fn callee(&self, call: &syn::ExprCall) -> Option<&'a Operation> {
        let name = show(&call.func).replace(' ', "");
        self.op.uses.iter().find(|used| rustgen::call_path(self.op, used) == name)
    }

    /// A call to a declared dependency: prove its precondition, then know only its contract.
    pub(super) fn call(&mut self, call: &syn::ExprCall, state: &mut State) -> Res<Called<'a>> {
        let name = show(&call.func).replace(' ', "");
        if ["Ok", "Err", "Some"].contains(&name.as_str()) {
            return Err(outside(format!("`{}` outside return position", show(call))));
        }
        let op = self.callee(call).ok_or_else(|| Diagnostic::new("E0412", format!("`{name}` is not listed under `uses`")))?;
        let mut given: Vec<&Expr> = call.args.iter().collect();
        if !op.hosts().is_empty() {
            // An operation with effects takes the host first. It is not a value: nothing is proved about it.
            if given.first().map(show) != Some("host".to_string()) {
                return Err(outside(format!("`{name}` has effects: pass `host` as its first argument")));
            }
            given.remove(0);
        }
        let params = ir::slots(&op.inputs).len();
        if given.len() != params {
            return Err(outside(format!("`{}` passes {} arguments; `{name}` takes {params}", show(call), given.len())));
        }
        let args = self.flatten(&given, &op.inputs, state)?;
        let (known, values) = self.observed(op, &args);
        let bind = |goal: &str| verify::bind(&known, &values, goal);
        let pre = verify::precondition(op);
        if pre != "true" {
            let detail = format!("`{}` may break the `requires` of `{name}`", show(call));
            self.body.checks.push(Check { code: "E0524", show: Vec::new(), when: state.alive.clone(), goal: bind(&pre), detail });
        }
        let errors = op.errors.iter().enumerate().map(|(index, case)| (case.name.clone(), bind(&verify::error_condition(op, index))));
        let (ok, errors) = (bind(&verify::no_error(op)), errors.collect());
        let outputs = self.results(op, &known, &values);
        let results = outputs.iter().flatten().map(|(_, value)| value.smt.clone()).collect();
        let seen = values[args.len()..].to_vec();
        self.body.calls.push(verify::Call { callee: op.clone(), when: state.alive.clone(), args, results, seen, in_loop: self.loops > 0 });
        Ok(Called { op, error_enum: rustgen::error_enum_path(self.op, op), ok, errors, outputs })
    }

    /// Fresh symbols for the outputs of a call, constrained by the callee's contract.
    /// What a callee's contract speaks of besides its outputs: its inputs, and what it observed of
    /// the outside. The caller knows of each observation only what the host's contract promises.
    fn observed(&mut self, op: &Operation, args: &[String]) -> (Vec<ir::Var>, Vec<String>) {
        let (mut known, mut values) = (op.inputs.clone(), args.to_vec());
        for seen in &op.observes {
            self.calls += 1;
            let mut symbols = Vec::new();
            for var in &seen.vars {
                let symbol = format!("{}#{}.{}", op.name, self.calls, var.name);
                symbols.push(smt::name(&symbol));
                if let Ty::Int(int) = ty_of(var.ty) {
                    self.body.facts.push(in_range(&smt::name(&symbol), int));
                }
                self.body.fresh.push((symbol, verify::sort(var)));
            }
            if let Some(host) = op.uses.iter().find(|used| used.id == seen.op && used.errors.is_empty()) {
                let given: Vec<String> = seen.args.iter().map(|clause| smt::term(&clause.term)).collect();
                let promised = verify::bind(&host.outputs, &symbols, &verify::postcondition(host));
                // The arguments may speak of what was observed before: bind everything known so far.
                self.body.facts.push(verify::bind(&known, &values, &verify::bind(&host.inputs, &given, &promised)));
            }
            known.extend(seen.vars.iter().cloned());
            values.extend(symbols);
        }
        (known, values)
    }

    pub(super) fn results(&mut self, op: &Operation, known: &[ir::Var], args: &[String]) -> Vec<Fields> {
        self.calls += 1;
        let mut outputs: Vec<Fields> = Vec::new();
        for slot in ir::slots(&op.outputs) {
            let mut fields = Fields::new();
            for var in slot.vars {
                let symbol = format!("{}#{}.{}", op.name, self.calls, var.name);
                let value = Value { smt: smt::name(&symbol), ty: ty_of(var.ty) };
                if let Ty::Int(int) = value.ty {
                    self.body.facts.push(in_range(&value.smt, int));
                }
                self.body.fresh.push((symbol, verify::sort(var)));
                fields.push((var.part.as_ref().map(|part| part.field.clone()).unwrap_or_default(), value));
            }
            outputs.push(fields);
        }
        let values: Vec<String> = outputs.iter().flatten().map(|(_, value)| value.smt.clone()).collect();
        let post = verify::bind(&op.outputs, &values, &verify::postcondition(op));
        let promise = format!("(=> (and {} {}) {post})", verify::precondition(op), verify::no_error(op));
        self.body.facts.push(verify::bind(known, args, &promise));
        outputs
    }

    pub(super) fn matching(&mut self, matched: &syn::ExprMatch, state: &mut State, tail: bool) -> Res<Option<Fields>> {
        let Expr::Call(call) = &*matched.expr else {
            return Err(outside("`match` on anything but a call to an operation"));
        };
        let called = self.call(call, state)?;
        let arms = matched.arms.iter().map(|arm| called.arm(arm)).collect::<Res<Vec<Arm>>>()?;
        self.chain(&arms, state, tail)
    }

    /// Runs the arms as an if / else-if chain. rustc guarantees they are exhaustive.
    pub(super) fn chain(&mut self, arms: &[Arm], state: &mut State, tail: bool) -> Res<Option<Fields>> {
        let Some((first, rest)) = arms.split_first() else {
            state.alive.push("false".to_string());
            return Ok(None);
        };
        let mut then_state = state.clone();
        then_state.alive.push(first.cond.clone());
        then_state.env.extend(first.bindings.iter().cloned());
        let then_value = match first.body {
            body if tail => self.tail(body, &mut then_state).map(|_| None)?,
            Expr::Block(inner) => self.block(&inner.block, &mut then_state, false)?,
            body @ Expr::Return(_) => self.statement(body, &mut then_state).map(|_| None)?,
            body => Some(self.any(body, &mut then_state)?),
        };
        let mut else_state = state.clone();
        else_state.alive.push(smt::not(&first.cond));
        let else_value = self.chain(rest, &mut else_state, tail)?;
        if tail {
            return Ok(None);
        }
        merge(state, &first.cond, &then_state, &else_state);
        join(&first.cond, then_value, else_value)
    }
}

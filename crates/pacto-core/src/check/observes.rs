//! `observes`: the contract gives a name to what the outside answered, to speak of it afterwards.

use super::*;

/// The base type of a parameter that is a plain value; `None` for an entity or an unknown type.
fn plain(world: &World, home: &File, param: &Param) -> Option<Base> {
    match &param.ty.name {
        TypeName::Base(base) => Some(*base),
        TypeName::Alias(alias) => world.type_def(home, alias).map(|(_, def)| def.base),
    }
}

impl Checker<'_> {
    fn unobservable(&self, op: &Op, index: usize, host: &Op) -> Option<String> {
        let observe = &op.observes[index];
        let name = &observe.op.text;
        if op.external {
            return Some(format!("`{}` is external: it has no body that could observe anything", op.name.text));
        }
        if !host.external {
            return Some(format!("`{name}` has a body: only what the outside answers is observed"));
        }
        if op.observes[..index].iter().any(|earlier| earlier.op.text == *name) {
            return Some(format!("`{name}` is observed twice: one call to it can be named, not two"));
        }
        if observe.names.len() != host.outputs.len() || observe.args.len() != host.inputs.len() {
            return Some(format!("`{name}` takes {} argument(s) and returns {} result(s)", host.inputs.len(), host.outputs.len()));
        }
        None
    }

    /// Gives each result its name, if it is a value a contract can speak of and the name is free.
    fn named(&mut self, op: &Op, observe: &Observe, (home, host): (&File, &Op), seen: &mut BTreeMap<String, Option<Ty>>) {
        for (name, param) in observe.names.iter().zip(&host.outputs) {
            let base = plain(self.world, home, param).filter(|_| !param.secret);
            if base.is_none() {
                let detail =
                    format!("`{}` would name a result that is secret or an entity: only plain public results are observed", name.text);
                self.errors.push(Diagnostic::new("E0470", detail).at(name.span));
            }
            let taken = op.outputs.iter().any(|output| output.name.text == name.text);
            if seen.insert(name.text.clone(), base.map(Ty::of)).is_some() || taken {
                self.errors.push(Diagnostic::new("E0202", format!("`{}` is already a name here", name.text)).at(name.span));
            }
        }
    }

    /// Checks every `observes` and returns the names clauses may use once the body has run:
    /// the inputs, and what was observed.
    pub(super) fn observed(&mut self, op: &Op, inputs: &BTreeMap<String, Option<Ty>>) -> BTreeMap<String, Option<Ty>> {
        let mut seen = inputs.clone();
        let nothing = BTreeMap::new();
        for (index, observe) in op.observes.iter().enumerate() {
            let wrong = |errors: &mut Vec<Diagnostic>, at: &Name, detail: String| errors.push(Diagnostic::new("E0470", detail).at(at.span));
            let listed = op.uses.iter().any(|used| used.text == observe.op.text);
            let Some((home, host)) = self.world.op(self.file, &observe.op.text).filter(|_| listed) else {
                wrong(&mut self.errors, &observe.op, format!("`{}` is not listed under `uses`", observe.op.text));
                continue;
            };
            if let Some(detail) = self.unobservable(op, index, host) {
                wrong(&mut self.errors, &observe.op, detail);
                continue;
            }
            // An argument is written over the inputs and what was observed before it.
            let so_far = seen.clone();
            let before = Scope { inputs: &so_far, outputs: &nothing, outputs_visible: false, value: None };
            for (arg, param) in observe.args.iter().zip(&host.inputs) {
                match plain(self.world, home, param) {
                    Some(base) => self.expect(arg, Ty::of(base), &before),
                    None => wrong(
                        &mut self.errors,
                        &observe.op,
                        format!("`{}` takes an entity: its call cannot be named in a contract", observe.op.text),
                    ),
                }
            }
            self.named(op, observe, (home, host), &mut seen);
        }
        seen
    }
}

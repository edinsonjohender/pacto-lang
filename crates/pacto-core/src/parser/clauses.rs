//! The clauses of an operation, one by one.

use super::*;

impl Parser {
    /// `storage`, or `storage(read)`: an effect and, for some, how it is used.
    fn effect(&mut self, modes: &mut Vec<(Name, Name)>) -> Res<Name> {
        let effect = self.ident("an effect")?;
        if self.eat(&Tok::Sym("(")) {
            modes.push((effect.clone(), self.ident("`read` or `write`")?));
            self.expect_sym(")")?;
        }
        Ok(effect)
    }

    /// `several_writes "why this may stop halfway"`: the rule left aside, and the reason.
    fn excuse(&mut self) -> Res<Excuse> {
        let risk = self.ident("`several_writes` or `write_before_error`")?;
        let span = self.span();
        let Tok::Str(text) = self.peek().clone() else { return Err(self.unexpected("a reason in quotes")) };
        self.bump();
        Ok(Excuse { risk, reason: Name { text, span } })
    }

    /// `effect <= N` or `effect >= N`
    fn quota(&mut self) -> Res<QuotaDef> {
        let effect = self.ident("an effect")?;
        let at_least = self.eat(&Tok::Sym(">="));
        if !at_least {
            self.expect_sym("<=")?;
        }
        let Tok::Int(bound) = *self.peek() else { return Err(self.unexpected("a number")) };
        self.bump();
        Ok(QuotaDef { effect, at_least, bound })
    }

    /// `at = now()`, `found, balance = read_balance(account)`
    fn observe(&mut self) -> Res<Observe> {
        let names = self.list(|parser| parser.ident("a name for what is observed"))?;
        self.expect_sym("=")?;
        let op = self.path("an external operation")?;
        self.expect_sym("(")?;
        let args = if self.peek() == &Tok::Sym(")") { Vec::new() } else { self.list(Self::expr)? };
        self.expect_sym(")")?;
        Ok(Observe { names, op, args })
    }

    pub(super) fn clause(&mut self, keyword: &str, op: &mut Op) -> Res<()> {
        match keyword {
            "uses" => op.uses.extend(self.list(|parser| parser.path("an operation name"))?),
            "effects" => op.effects.extend(self.list(|parser| parser.effect(&mut op.modes))?),
            "non_atomic" => op.non_atomic.extend(self.list(Self::excuse)?),
            "observes" => op.observes.push(self.observe()?),
            "needs" => op.needs.extend(self.list(|parser| parser.path("a capability"))?),
            "grants" => op.grants.extend(self.list(|parser| parser.path("a capability"))?),
            "quota" => op.quotas.extend(self.list(Self::quota)?),
            "reveals" => op.reveals.push(self.expr()?),
            "requires" => op.requires.push(self.expr()?),
            "ensures" => op.ensures.push(self.expr()?),
            "never" => op.never.push(self.expr()?),
            _ => {
                let name = self.ident("an error name")?;
                self.expect_kw("when")?;
                op.errors.push(ErrorCase { name, when: self.expr()? });
            }
        }
        Ok(())
    }
}

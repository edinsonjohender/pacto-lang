//! Stores and atomic operations: `store name(key) -> Entity` and `atomic op`.
//!
//! `store`, `atomic`, `loads`, `runs`, `saves` and `missing` are words only where they are expected:
//! elsewhere they stay ordinary names.

use super::*;

impl Parser {
    /// `extern op` or `wrapping op`: an operation with a word before it that says what kind it is.
    pub(super) fn marked(&mut self, external: bool) -> Res<Op> {
        self.bump();
        let op = self.op()?;
        Ok(Op { external, wrapping: !external, ..op })
    }

    pub(super) fn word(&self, text: &str) -> bool {
        matches!(self.peek(), Tok::Ident(word) if word == text)
    }

    fn expect_word(&mut self, text: &str) -> Res<()> {
        if !self.word(text) {
            return Err(self.unexpected(&format!("`{text}`")));
        }
        self.bump();
        Ok(())
    }

    /// `(a, b)`: names between parentheses.
    fn names(&mut self, what: &str) -> Res<Vec<Name>> {
        self.expect_sym("(")?;
        let names = self.list(|parser| parser.ident(what))?;
        self.expect_sym(")")?;
        Ok(names)
    }

    /// `store accounts(branch: u16, number: u32) -> Account`, then who may open a transaction on it.
    pub(super) fn store(&mut self) -> Res<StoreDef> {
        self.bump();
        let name = self.ident("a store name")?;
        self.expect_sym("(")?;
        let key = self.params()?;
        self.expect_sym(")")?;
        self.expect_sym("->")?;
        let entity = self.path("an entity")?;
        let mut needs = Vec::new();
        if self.eat(&Tok::Kw("needs")) {
            self.expect_sym(":")?;
            needs = self.list(|parser| parser.path("a capability"))?;
        }
        Ok(StoreDef { name, key, entity, needs })
    }

    /// `source = accounts(from)`
    fn load(&mut self) -> Res<LoadDef> {
        let name = self.ident("a name for what is loaded")?;
        self.expect_sym("=")?;
        let store = self.ident("a store")?;
        Ok(LoadDef { name, store, keys: self.names("a key")? })
    }

    /// `transfer(source, target, amount) -> (debited, credited)`
    fn run(&mut self) -> Res<RunDef> {
        let op = self.path("an operation name")?;
        let args = self.names("an argument")?;
        self.expect_sym("->")?;
        Ok(RunDef { op, args, results: self.names("a name for a result")? })
    }

    /// `source = debited`
    fn save(&mut self) -> Res<SaveDef> {
        let target = self.ident("what was loaded")?;
        self.expect_sym("=")?;
        Ok(SaveDef { target, value: self.ident("a result")? })
    }

    /// One clause of an atomic operation. `false` when what follows is not one.
    fn atomic_clause(&mut self, def: &mut AtomicDef) -> Res<bool> {
        let declared_error =
            self.peek() == &Tok::Kw("error") && self.tokens.get(self.pos + 1).is_some_and(|next| next.tok == Tok::Sym(":"));
        let words = ["loads", "runs", "saves"];
        let Some(clause) = ["needs", "requires"].into_iter().chain(words).find(|text| self.peek() == &Tok::Kw(text) || self.word(text))
        else {
            if !declared_error {
                return Ok(false);
            }
            self.bump();
            self.expect_sym(":")?;
            let error = self.ident("an error name")?;
            self.expect_kw("when")?;
            self.expect_word("missing")?;
            def.missing.push((error, self.ident("what was loaded")?));
            return Ok(true);
        };
        self.bump();
        self.expect_sym(":")?;
        match clause {
            "needs" => def.needs.extend(self.list(|parser| parser.path("a capability"))?),
            "requires" => def.requires.push(self.expr()?),
            "loads" => def.loads.extend(self.list(Self::load)?),
            "saves" => def.saves.extend(self.list(Self::save)?),
            _ => def.runs.push(self.run()?),
        }
        Ok(true)
    }

    /// `atomic op name(inputs) -> (outputs)`, then what it loads, runs and saves.
    pub(super) fn atomic(&mut self) -> Res<AtomicDef> {
        self.bump();
        self.expect_kw("op")?;
        let name = self.ident("an operation name")?;
        self.expect_sym("(")?;
        let inputs = if self.peek() == &Tok::Sym(")") { Vec::new() } else { self.params()? };
        self.expect_sym(")")?;
        self.expect_sym("->")?;
        self.expect_sym("(")?;
        let outputs = if self.peek() == &Tok::Sym(")") { Vec::new() } else { self.params()? };
        self.expect_sym(")")?;
        let empty = Vec::new;
        let mut def = AtomicDef {
            name,
            inputs,
            outputs,
            needs: empty(),
            requires: Vec::new(),
            loads: Vec::new(),
            runs: Vec::new(),
            saves: Vec::new(),
            missing: Vec::new(),
        };
        while self.atomic_clause(&mut def)? {}
        Ok(def)
    }
}

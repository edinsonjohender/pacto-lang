//! Tokens → syntax tree. Stops at the first error.

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::lexer::{lex, Tok, Token};

mod units;

type Res<T> = Result<T, Diagnostic>;

/// Binary precedence levels, loosest first.
const LEVELS: &[&[BinOp]] = &[
    &[BinOp::Or],
    &[BinOp::And],
    &[BinOp::Eq, BinOp::Ne, BinOp::Le, BinOp::Ge, BinOp::Lt, BinOp::Gt],
    &[BinOp::Add, BinOp::Sub],
    &[BinOp::Mul, BinOp::Div, BinOp::Rem],
];
const COMPARISON_LEVEL: usize = 2;
const CLAUSE_ORDER: &[&str] =
    &["uses", "effects", "quota", "non_atomic", "needs", "grants", "requires", "reveals", "ensures", "never", "error"];

pub fn parse(src: &str) -> Res<File> {
    let mut parser = Parser { tokens: lex(src)?, pos: 0 };
    parser.file()
}

/// A lone expression, as written in a loop annotation.
pub fn parse_expr(src: &str) -> Res<Expr> {
    let mut parser = Parser { tokens: lex(src)?, pos: 0 };
    let expr = parser.expr()?;
    if parser.peek() == &Tok::Eof {
        Ok(expr)
    } else {
        Err(parser.unexpected("the end of the expression"))
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.tokens[self.pos].tok
    }

    fn span(&self) -> Span {
        self.tokens[self.pos].span
    }

    fn bump(&mut self) -> Tok {
        let tok = self.tokens[self.pos].tok.clone();
        if tok != Tok::Eof {
            self.pos += 1;
        }
        tok
    }

    fn unexpected(&self, expected: &str) -> Diagnostic {
        let found = match self.peek() {
            Tok::Ident(name) => format!("`{name}`"),
            Tok::Int(value) => format!("`{value}`"),
            Tok::Str(text) => format!("\"{text}\""),
            Tok::Kw(text) | Tok::Sym(text) => format!("`{text}`"),
            Tok::Eof => "end of file".to_string(),
        };
        Diagnostic::new("E0102", format!("expected {expected}, found {found}")).at(self.span())
    }

    fn eat(&mut self, tok: &Tok) -> bool {
        let found = self.peek() == tok;
        if found {
            self.bump();
        }
        found
    }

    fn expect_sym(&mut self, symbol: &'static str) -> Res<()> {
        if self.eat(&Tok::Sym(symbol)) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("`{symbol}`")))
        }
    }

    fn expect_kw(&mut self, keyword: &'static str) -> Res<()> {
        if self.eat(&Tok::Kw(keyword)) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("`{keyword}`")))
        }
    }

    fn ident(&mut self, what: &str) -> Res<Name> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Ident(text) => {
                self.bump();
                Ok(Name { text, span })
            }
            _ => Err(self.unexpected(what)),
        }
    }

    fn file(&mut self) -> Res<File> {
        self.expect_kw("module")?;
        let module = self.ident("a module name")?;
        let mut file = File {
            module,
            errors: Vec::new(),
            types: Vec::new(),
            entities: Vec::new(),
            capabilities: Vec::new(),
            ops: Vec::new(),
            stores: Vec::new(),
            atomics: Vec::new(),
        };
        loop {
            match self.peek() {
                Tok::Kw("type") => file.types.push(self.type_def()?),
                Tok::Kw("entity") => file.entities.push(self.entity()?),
                Tok::Kw("op") => file.ops.push(self.op()?),
                Tok::Kw("extern") => {
                    self.bump();
                    let op = self.op()?;
                    file.ops.push(Op { external: true, ..op });
                }
                Tok::Kw("error") => {
                    self.bump();
                    file.errors.push(self.ident("an error name")?);
                }
                Tok::Kw("capability") => {
                    self.bump();
                    file.capabilities.push(self.ident("a capability name")?);
                }
                Tok::Ident(word) if word == "store" => file.stores.push(self.store()?),
                Tok::Ident(word) if word == "atomic" => file.atomics.push(self.atomic()?),
                Tok::Eof => return Ok(file),
                _ => return Err(self.unexpected("`type`, `entity`, `capability`, `store`, `op`, `extern op`, `atomic op` or `error`")),
            }
        }
    }

    /// A name, possibly qualified by its module: `clamp` or `money.clamp`.
    fn path(&mut self, what: &str) -> Res<Name> {
        let mut name = self.ident(what)?;
        if self.eat(&Tok::Sym(".")) {
            let member = self.ident(what)?;
            name.text = format!("{}.{}", name.text, member.text);
        }
        Ok(name)
    }

    fn refinement(&mut self) -> Res<Option<Expr>> {
        if self.eat(&Tok::Kw("where")) {
            self.expr().map(Some)
        } else {
            Ok(None)
        }
    }

    fn type_def(&mut self) -> Res<TypeDef> {
        self.expect_kw("type")?;
        let name = self.ident("a type name")?;
        self.expect_sym("=")?;
        let base_name = self.ident("a base type")?;
        let Some(base) = Base::parse(&base_name.text) else {
            let detail = format!("`{}` is not a base type", base_name.text);
            return Err(Diagnostic::new("E0206", detail).at(base_name.span));
        };
        Ok(TypeDef { name, base, refinement: self.refinement()? })
    }

    /// `entity Name`, its fields, then its invariants.
    fn entity(&mut self) -> Res<EntityDef> {
        self.expect_kw("entity")?;
        let name = self.ident("an entity name")?;
        let mut fields = vec![self.field()?];
        while matches!(self.peek(), Tok::Ident(_)) {
            fields.push(self.field()?);
        }
        let mut invariants = Vec::new();
        while self.eat(&Tok::Kw("invariant")) {
            self.expect_sym(":")?;
            invariants.push(self.expr()?);
        }
        Ok(EntityDef { name, fields, invariants })
    }

    fn field(&mut self) -> Res<Param> {
        self.typed("a field name")
    }

    /// `name: type`, or `name: secret type`.
    fn typed(&mut self, what: &str) -> Res<Param> {
        let name = self.ident(what)?;
        self.expect_sym(":")?;
        let secret = self.eat(&Tok::Kw("secret"));
        Ok(Param { name, secret, ty: self.type_ref()? })
    }

    fn type_ref(&mut self) -> Res<TypeRef> {
        let name = self.path("a type")?;
        let type_name = match Base::parse(&name.text) {
            Some(base) => TypeName::Base(base),
            None => TypeName::Alias(name.text),
        };
        Ok(TypeRef { name: type_name, refinement: self.refinement()?, span: name.span })
    }

    fn params(&mut self) -> Res<Vec<Param>> {
        let mut params = Vec::new();
        loop {
            params.push(self.typed("a parameter name")?);
            if !self.eat(&Tok::Sym(",")) {
                return Ok(params);
            }
        }
    }

    fn op(&mut self) -> Res<Op> {
        self.expect_kw("op")?;
        let name = self.ident("an operation name")?;
        self.expect_sym("(")?;
        let inputs = if self.peek() == &Tok::Sym(")") { Vec::new() } else { self.params()? };
        self.expect_sym(")")?;
        self.expect_sym("->")?;
        self.expect_sym("(")?;
        let outputs = self.params()?;
        self.expect_sym(")")?;
        let mut op = Op {
            name,
            external: false,
            effects: Vec::new(),
            reveals: Vec::new(),
            needs: Vec::new(),
            grants: Vec::new(),
            quotas: Vec::new(),
            modes: Vec::new(),
            non_atomic: None,
            inputs,
            outputs,
            uses: Vec::new(),
            requires: Vec::new(),
            ensures: Vec::new(),
            never: Vec::new(),
            errors: Vec::new(),
        };
        self.clauses(&mut op)?;
        Ok(op)
    }

    fn clauses(&mut self, op: &mut Op) -> Res<()> {
        let mut last_rank = 0;
        while let Tok::Kw(keyword) = *self.peek() {
            let Some(rank) = CLAUSE_ORDER.iter().position(|k| *k == keyword) else { break };
            // `error Name` on its own declares a catalog entry: it belongs to the file, not to this operation.
            if keyword == "error" && self.tokens.get(self.pos + 1).is_some_and(|next| next.tok != Tok::Sym(":")) {
                break;
            }
            if rank < last_rank {
                let detail = format!("`{keyword}` must come before `{}`", CLAUSE_ORDER[last_rank]);
                return Err(Diagnostic::new("E0103", detail).at(self.span()));
            }
            last_rank = rank;
            self.bump();
            self.expect_sym(":")?;
            self.clause(keyword, op)?;
        }
        Ok(())
    }

    /// One or more items separated by commas.
    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Res<T>) -> Res<Vec<T>> {
        let mut items = vec![item(self)?];
        while self.eat(&Tok::Sym(",")) {
            items.push(item(self)?);
        }
        Ok(items)
    }

    /// `storage`, or `storage(read)`: an effect and, for some, how it is used.
    fn effect(&mut self, modes: &mut Vec<(Name, Name)>) -> Res<Name> {
        let effect = self.ident("an effect")?;
        if self.eat(&Tok::Sym("(")) {
            modes.push((effect.clone(), self.ident("`read` or `write`")?));
            self.expect_sym(")")?;
        }
        Ok(effect)
    }

    /// `"why this may stop halfway"`
    fn reason(&mut self) -> Res<Name> {
        let span = self.span();
        let Tok::Str(text) = self.peek().clone() else { return Err(self.unexpected("a reason in quotes")) };
        self.bump();
        Ok(Name { text, span })
    }

    /// `effect <= N`
    fn quota(&mut self) -> Res<(Name, u64)> {
        let effect = self.ident("an effect")?;
        self.expect_sym("<=")?;
        let Tok::Int(max) = *self.peek() else { return Err(self.unexpected("a number")) };
        self.bump();
        Ok((effect, max))
    }

    fn clause(&mut self, keyword: &str, op: &mut Op) -> Res<()> {
        match keyword {
            "uses" => op.uses.extend(self.list(|parser| parser.path("an operation name"))?),
            "effects" => op.effects.extend(self.list(|parser| parser.effect(&mut op.modes))?),
            "non_atomic" => op.non_atomic = Some(self.reason()?),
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

    fn expr(&mut self) -> Res<Expr> {
        let lhs = self.binary(0)?;
        if !self.eat(&Tok::Sym("==>")) {
            return Ok(lhs);
        }
        let rhs = self.expr()?;
        Ok(binary(BinOp::Implies, lhs, rhs))
    }

    fn operator_at(&self, level: usize) -> Option<BinOp> {
        let Tok::Sym(symbol) = self.peek() else { return None };
        LEVELS[level].iter().copied().find(|op| op.symbol() == *symbol)
    }

    fn binary(&mut self, level: usize) -> Res<Expr> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut lhs = self.binary(level + 1)?;
        while let Some(op) = self.operator_at(level) {
            self.bump();
            let rhs = self.binary(level + 1)?;
            lhs = binary(op, lhs, rhs);
            if level == COMPARISON_LEVEL {
                break;
            }
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Res<Expr> {
        let span = self.span();
        let op = match self.peek() {
            Tok::Sym("!") => UnOp::Not,
            Tok::Sym("-") => UnOp::Neg,
            _ => return self.atom(),
        };
        self.bump();
        let operand = self.unary()?;
        Ok(Expr { kind: ExprKind::Unary(op, Box::new(operand)), span })
    }

    fn atom(&mut self) -> Res<Expr> {
        let span = self.span();
        let kind = match self.peek().clone() {
            Tok::Int(value) => ExprKind::Int(value),
            Tok::Kw("true") => ExprKind::Bool(true),
            Tok::Kw("false") => ExprKind::Bool(false),
            Tok::Kw("value") => ExprKind::Value,
            // `account.balance`: a field of an entity is a variable with a dotted name.
            Tok::Ident(_) => return self.path("a name").map(|name| Expr { kind: ExprKind::Var(name.text), span }),
            Tok::Sym("(") => {
                self.bump();
                let inner = self.expr()?;
                self.expect_sym(")")?;
                return Ok(inner);
            }
            _ => return Err(self.unexpected("an expression")),
        };
        self.bump();
        Ok(Expr { kind, span })
    }
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span;
    Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span }
}

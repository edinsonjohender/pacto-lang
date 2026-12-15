//! The syntax of lists: `type X = list of T max N`, `len(x)`, `x[i].field` and the bounded forms
//! `all`, `any`, `sum` and `count`. All of these words are words only where they are expected.

use super::*;

impl Parser {
    fn opens(&self, word: &str) -> bool {
        self.word(word) && self.tokens[self.pos + 1].tok == Tok::Sym("(")
    }

    /// `type Name = ...`: a refined base type, or a list.
    pub(super) fn type_item(&mut self, file: &mut File) -> Res<()> {
        self.expect_kw("type")?;
        let name = self.ident("a type name")?;
        self.expect_sym("=")?;
        if !(self.word("list") && self.tokens[self.pos + 1].tok == Tok::Ident("of".to_string())) {
            file.types.push(self.scalar_type(name)?);
            return Ok(());
        }
        self.bump();
        self.bump();
        let ty = self.type_ref()?;
        if !self.word("max") {
            return Err(self.unexpected("`max` and the most values the list holds"));
        }
        self.bump();
        let Tok::Int(max) = self.peek().clone() else { return Err(self.unexpected("the most values the list holds")) };
        self.bump();
        let element = Param { name: Name { text: String::new(), span: ty.span }, secret: false, ty };
        file.lists.push(ListDef { name, element, max: u32::try_from(max).unwrap_or(u32::MAX) });
        Ok(())
    }

    /// What starts with a name: a variable, `len(x)`, `x[i].field` or a bounded form.
    pub(super) fn named(&mut self) -> Res<Expr> {
        let span = self.span();
        if let Some(kind) = Fold::EVERY.into_iter().find(|kind| self.opens(kind.word())) {
            return self.fold(kind);
        }
        if self.opens("len") {
            self.bump();
            self.bump();
            let list = self.path("a list")?.text;
            self.expect_sym(")")?;
            return Ok(Expr { kind: ExprKind::Len(list), span });
        }
        let name = self.path("a name")?;
        if !self.eat(&Tok::Sym("[")) {
            return Ok(Expr { kind: ExprKind::Var(name.text), span });
        }
        let index = Box::new(self.expr()?);
        self.expect_sym("]")?;
        let field = if self.eat(&Tok::Sym(".")) { self.path("a field")?.text } else { String::new() };
        Ok(Expr { kind: ExprKind::At { list: name.text, index, field }, span })
    }

    /// `all(i in a .. b where c: e)`
    fn fold(&mut self, kind: Fold) -> Res<Expr> {
        let span = self.span();
        self.bump();
        self.bump();
        let var = self.ident("a name for the position")?.text;
        if !self.word("in") {
            return Err(self.unexpected("`in` and the positions the form ranges over"));
        }
        self.bump();
        let from = Box::new(self.binary(COMPARISON_LEVEL + 1)?);
        self.expect_sym("..")?;
        let to = Box::new(self.binary(COMPARISON_LEVEL + 1)?);
        let filter = if self.eat(&Tok::Kw("where")) { Some(Box::new(self.expr()?)) } else { None };
        self.expect_sym(":")?;
        let body = Box::new(self.expr()?);
        self.expect_sym(")")?;
        Ok(Expr { kind: ExprKind::Fold { kind, var, from, to, filter, body }, span })
    }
}

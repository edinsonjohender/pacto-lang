//! The syntax of fixed-scale decimals: `scale N` on a type and `truncate(x, N)`.

use super::*;

impl Parser {
    fn decimals(&mut self) -> Res<u32> {
        let Tok::Int(count) = self.peek().clone() else { return Err(self.unexpected("a number of decimals")) };
        if count > 18 {
            return Err(Diagnostic::new("E0215", format!("{count} decimals; a 64-bit value has room for 18")).at(self.span()));
        }
        self.bump();
        Ok(count as u32)
    }

    /// `scale 3` after the base type of a `type`, or nothing.
    pub(super) fn scale(&mut self) -> Res<u32> {
        if self.peek() != &Tok::Ident("scale".to_string()) {
            return Ok(0);
        }
        self.bump();
        self.decimals()
    }

    /// `truncate(x, 3)`
    pub(super) fn truncate(&mut self) -> Res<Expr> {
        let span = self.span();
        self.bump();
        self.expect_sym("(")?;
        let inner = self.expr()?;
        self.expect_sym(",")?;
        let to = self.decimals()?;
        self.expect_sym(")")?;
        Ok(Expr { kind: ExprKind::Truncate(Box::new(inner), to), span })
    }

    /// `round(x, 3)`, or `round(a / b)`
    pub(super) fn round(&mut self) -> Res<Expr> {
        let span = self.span();
        self.bump();
        self.expect_sym("(")?;
        let inner = self.expr()?;
        if self.eat(&Tok::Sym(",")) {
            let to = self.decimals()?;
            self.expect_sym(")")?;
            return Ok(Expr { kind: ExprKind::RoundTo(Box::new(inner), to), span });
        }
        self.expect_sym(")")?;
        match inner.kind {
            ExprKind::Binary(BinOp::Div, num, den) => Ok(Expr { kind: ExprKind::Round(num, den), span }),
            _ => {
                Err(Diagnostic::new("E0215", "`round` takes a division, `round(a / b)`, or a value and its decimals, `round(x, 3)`")
                    .at(span))
            }
        }
    }
}

//! Expressions: values, machine arithmetic and the checks it needs.

use super::*;

pub(super) fn binop(op: &syn::BinOp) -> Option<BinOp> {
    use syn::BinOp as B;
    Some(match op {
        B::Add(_) | B::AddAssign(_) => BinOp::Add,
        B::Sub(_) | B::SubAssign(_) => BinOp::Sub,
        B::Mul(_) | B::MulAssign(_) => BinOp::Mul,
        B::Div(_) | B::DivAssign(_) => BinOp::Div,
        B::Rem(_) | B::RemAssign(_) => BinOp::Rem,
        B::BitOr(_) | B::BitOrAssign(_) => BinOp::BitOr,
        B::BitXor(_) | B::BitXorAssign(_) => BinOp::BitXor,
        B::BitAnd(_) | B::BitAndAssign(_) => BinOp::BitAnd,
        B::Shl(_) | B::ShlAssign(_) => BinOp::Shl,
        B::Shr(_) | B::ShrAssign(_) => BinOp::Shr,
        B::And(_) => BinOp::And,
        B::Or(_) => BinOp::Or,
        B::Eq(_) => BinOp::Eq,
        B::Ne(_) => BinOp::Ne,
        B::Lt(_) => BinOp::Lt,
        B::Le(_) => BinOp::Le,
        B::Gt(_) => BinOp::Gt,
        B::Ge(_) => BinOp::Ge,
        _ => return None,
    })
}

pub(super) fn is_compound(op: &syn::BinOp) -> bool {
    show(op).ends_with('=') && binop(op).is_some_and(|op| op.is_arithmetic() || op.is_bitwise())
}

/// Gives a literal the type the context demands, or checks that the types agree.
pub(super) fn fit(value: &Value, wanted: Ty, text: &str) -> Res<Value> {
    match (value.ty, wanted) {
        (Ty::Literal(number), Ty::Int(int)) if int.holds(number) => Ok(Value { smt: value.smt.clone(), ty: wanted }),
        (Ty::Literal(number), Ty::Word(int)) if number >= 0 && int.holds(number) => {
            Ok(Value { smt: smt::word(number, int.bits), ty: wanted })
        }
        (Ty::Literal(number), Ty::Int(_) | Ty::Word(_)) => Err(outside(format!("literal `{number}` does not fit in {}", ty_name(wanted)))),
        (found, wanted) if found == wanted => Ok(value.clone()),
        (found, wanted) => Err(outside(format!("`{text}` is {} where {} is expected", ty_name(found), ty_name(wanted)))),
    }
}

/// Common type of two operands; a literal adopts the type of the other side.
pub(super) fn unify(lhs: &Value, rhs: &Value, text: &str) -> Res<(Value, Value)> {
    match (lhs.ty, rhs.ty) {
        (Ty::Literal(_), Ty::Literal(_)) => {
            Err(outside(format!("`{text}` combines two untyped literals; write the result or add a type suffix")))
        }
        (Ty::Literal(_), other) => Ok((fit(lhs, other, text)?, rhs.clone())),
        (other, _) => Ok((lhs.clone(), fit(rhs, other, text)?)),
    }
}

pub(super) fn smt_op(op: BinOp) -> &'static str {
    match op {
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::Eq => "=",
        BinOp::Ne => "distinct",
        other => other.symbol(),
    }
}

pub(super) fn literal(lit: &syn::Lit, words: bool) -> Res<Value> {
    match lit {
        syn::Lit::Bool(value) => Ok(Value { smt: value.value.to_string(), ty: Ty::Bool }),
        syn::Lit::Int(int) => {
            // Only `u128` holds a constant above 2^127-1: it is that type or nothing.
            let Ok(number) = int.base10_parse::<i128>() else {
                let wide = int.base10_parse::<u128>().map_err(|_| outside(format!("literal `{int}` is too large")))?;
                return Ok(Value { smt: wide.to_string(), ty: parse_ty("u128", words)? });
            };
            let untyped = Value { smt: smt::int(number), ty: Ty::Literal(number) };
            if int.suffix().is_empty() {
                Ok(untyped)
            } else {
                fit(&untyped, parse_ty(int.suffix(), words)?, &int.to_string())
            }
        }
        other => Err(outside(format!("literal `{}`", show(other)))),
    }
}

/// A variable in scope, or a constant such as `u64::MAX`.
pub(super) fn variable(path: &str, state: &State, words: bool) -> Res<Value> {
    if let Some((_, value)) = state.env.iter().rev().find(|(name, _)| name == path) {
        return Ok(value.clone());
    }
    let limit = path.split_once("::").and_then(|(ty, which)| match (parse_ty(ty, false).ok().filter(|_| ty != "usize"), which) {
        // As a word the largest value is every bit set, which is what -1 is at any width.
        (Some(Ty::Int(int)), "MAX") => Some((int, int.max().to_string(), -1)),
        (Some(Ty::Int(int)), "MIN") => Some((int, smt::int(int.min()), 0)),
        _ => None,
    });
    match limit {
        Some((int, _, _)) if words && int.signed => Err(outside(format!("`{path}`: a wrapping operation works on unsigned words"))),
        Some((int, _, bits)) if words => Ok(Value { smt: smt::word(bits, int.bits), ty: Ty::Word(int) }),
        Some((int, number, _)) => Ok(Value { smt: number, ty: Ty::Int(int) }),
        None => Err(outside(format!("`{path}` is not a variable in scope"))),
    }
}

impl<'a> Exec<'a> {
    pub(super) fn eval(&mut self, expr: &Expr, state: &mut State) -> Res<Value> {
        if let Some((index, inner)) = lists::place(expr) {
            return scalar(self.read(index, &inner, state)?, &show(expr));
        }
        match expr {
            Expr::Lit(lit) => literal(&lit.lit, self.op.wrapping),
            Expr::Path(_) | Expr::Field(_) => variable(&show(expr).replace(' ', ""), state, self.op.wrapping),
            Expr::Paren(inner) => self.eval(&inner.expr, state),
            Expr::Group(inner) => self.eval(&inner.expr, state),
            Expr::Unary(unary) => self.unary(unary, state),
            Expr::Binary(binary) => self.binary(binary, state),
            Expr::Cast(cast) => self.cast(cast, state),
            Expr::MethodCall(call) => match self.list_len(call, state) {
                Some(length) => Ok(length),
                None => self.method(call, state),
            },
            Expr::If(_) | Expr::Block(_) | Expr::Match(_) => scalar(self.any(expr, state)?, &show(expr)),
            Expr::Macro(mac) => Err(forbidden(format!("macro `{}!`", show(&mac.mac.path)))),
            Expr::Unsafe(_) => Err(forbidden("`unsafe` block")),
            Expr::While(_) | Expr::Loop(_) | Expr::ForLoop(_) | Expr::Break(_) | Expr::Continue(_) => {
                Err(outside("only `while` loops used as statements are supported, without `break` or `continue`"))
            }
            Expr::Call(call) => match self.call(call, state)?.plain()? {
                [one] if one.len() == 1 && one[0].0.is_empty() => Ok(one[0].1.clone()),
                many => Err(outside(format!("`{}` returns {} values; bind them with `let (a, b) = ..`", show(call), many.len()))),
            },
            other => Err(outside(format!("`{}`", show(other)))),
        }
    }

    pub(super) fn unary(&mut self, unary: &syn::ExprUnary, state: &mut State) -> Res<Value> {
        let operand = self.eval(&unary.expr, state)?;
        match (&unary.op, operand.ty) {
            (syn::UnOp::Not(_), Ty::Bool) => Ok(Value { smt: smt::not(&operand.smt), ty: Ty::Bool }),
            (syn::UnOp::Not(_), Ty::Word(_)) => Ok(Value { smt: format!("(bvnot {})", operand.smt), ty: operand.ty }),
            (syn::UnOp::Neg(_), Ty::Literal(number)) => Ok(Value { smt: smt::int(-number), ty: Ty::Literal(-number) }),
            (syn::UnOp::Neg(_), Ty::Int(int)) => {
                let negated = format!("(- {})", operand.smt);
                self.check(state, in_range(&negated, int), format!("`{}` may overflow {}", show(unary), ty_name(operand.ty)));
                Ok(Value { smt: negated, ty: operand.ty })
            }
            _ => Err(outside(format!("`{}`", show(unary)))),
        }
    }

    pub(super) fn binary(&mut self, binary: &syn::ExprBinary, state: &mut State) -> Res<Value> {
        let text = show(binary);
        let Some(op) = binop(&binary.op) else { return Err(outside(format!("operator in `{text}`"))) };
        let lhs = self.eval(&binary.left, state)?;
        if op.is_logical() {
            return self.short_circuit(op, lhs, &binary.right, state);
        }
        let rhs = self.eval(&binary.right, state)?;
        if let (Ty::Word(int), BinOp::Shl | BinOp::Shr) = (lhs.ty, op) {
            return self.shift(op, &lhs, &rhs, int, &text, state);
        }
        let (lhs, rhs) = unify(&lhs, &rhs, &text)?;
        match lhs.ty {
            Ty::Word(int) => Ok(self.over_words(op, &lhs.smt, &rhs.smt, int, &text, state)),
            Ty::Int(_) if op.is_bitwise() => Err(outside(format!("`{text}`: the bit operators exist only in a wrapping operation"))),
            Ty::Int(int) if op.is_arithmetic() => Ok(self.arithmetic(op, &lhs.smt, &rhs.smt, int, &text, state)),
            Ty::Int(_) => Ok(Value { smt: format!("({} {} {})", smt_op(op), lhs.smt, rhs.smt), ty: Ty::Bool }),
            Ty::Bool if matches!(op, BinOp::Eq | BinOp::Ne) => {
                Ok(Value { smt: format!("({} {} {})", smt_op(op), lhs.smt, rhs.smt), ty: Ty::Bool })
            }
            _ => Err(outside(format!("`{text}`"))),
        }
    }

    /// `&&` and `||`: the right side runs, and is checked, only when the left side lets it.
    pub(super) fn short_circuit(&mut self, op: BinOp, lhs: Value, right: &Expr, state: &mut State) -> Res<Value> {
        let lhs = fit(&lhs, Ty::Bool, "left operand")?;
        let guard = if op == BinOp::And { lhs.smt.clone() } else { smt::not(&lhs.smt) };
        state.alive.push(guard);
        let rhs = self.condition(right, state);
        state.alive.pop();
        Ok(Value { smt: format!("({} {} {})", smt_op(op), lhs.smt, rhs?), ty: Ty::Bool })
    }

    pub(super) fn arithmetic(&mut self, op: BinOp, lhs: &str, rhs: &str, int: IntType, text: &str, state: &State) -> Value {
        let ty = Ty::Int(int);
        let overflow = format!("`{text}` may overflow {}", ty_name(ty));
        if !matches!(op, BinOp::Div | BinOp::Rem) {
            let result = format!("({} {lhs} {rhs})", smt_op(op));
            self.check(state, in_range(&result, int), overflow);
            return Value { smt: result, ty };
        }
        self.check(state, format!("(distinct {rhs} 0)"), format!("`{text}` may divide by zero"));
        let (div, rem) = if int.signed { ("tdiv", "trem") } else { ("div", "mod") };
        let quotient = format!("({div} {lhs} {rhs})");
        if int.signed {
            // Only `MIN / -1` overflows; in Rust `MIN % -1` panics too.
            self.check(state, in_range(&quotient, int), overflow);
        }
        let result = if op == BinOp::Div { quotient } else { format!("({rem} {lhs} {rhs})") };
        Value { smt: result, ty }
    }

    pub(super) fn cast(&mut self, cast: &syn::ExprCast, state: &mut State) -> Res<Value> {
        let value = self.eval(&cast.expr, state)?;
        let target = parse_ty(&show(&cast.ty), self.op.wrapping)?;
        match (value.ty, target) {
            (Ty::Literal(_), Ty::Int(_) | Ty::Word(_)) => fit(&value, target, &show(cast)),
            // Between words a conversion keeps the low bits or adds zeros: it cannot fail.
            (Ty::Word(from), Ty::Word(to)) if to.bits < from.bits => {
                Ok(Value { smt: format!("((_ extract {} 0) {})", to.bits - 1, value.smt), ty: target })
            }
            (Ty::Word(from), Ty::Word(to)) if to.bits > from.bits => {
                Ok(Value { smt: format!("((_ zero_extend {}) {})", to.bits - from.bits, value.smt), ty: target })
            }
            (Ty::Word(_), Ty::Word(_)) => Ok(Value { smt: value.smt, ty: target }),
            (Ty::Int(from), Ty::Int(to)) => {
                if from.min() < to.min() || from.max() > to.max() {
                    let detail = format!("`{}` may lose information", show(cast));
                    self.check(state, in_range(&value.smt, to), detail);
                }
                Ok(Value { smt: value.smt, ty: target })
            }
            _ => Err(outside(format!("conversion `{}`", show(cast)))),
        }
    }

    pub(super) fn method(&mut self, call: &syn::ExprMethodCall, state: &mut State) -> Res<Value> {
        let name = call.method.to_string();
        if ["unwrap", "expect", "unwrap_unchecked"].contains(&name.as_str()) {
            return Err(forbidden(format!("`.{name}()`")));
        }
        let unsupported = || outside(format!("method call `{}`", show(call)));
        let [argument] = call.args.iter().collect::<Vec<_>>()[..] else { return Err(unsupported()) };
        let receiver = self.eval(&call.receiver, state)?;
        let argument = self.eval(argument, state)?;
        let (receiver, argument) = unify(&receiver, &argument, &show(call))?;
        if let Ty::Word(_) = receiver.ty {
            return words::method(&name, &receiver, &argument).ok_or_else(unsupported);
        }
        let Ty::Int(int) = receiver.ty else { return Err(unsupported()) };
        let (a, b) = (&receiver.smt, &argument.smt);
        let clamp = |e: String| {
            let (min, max) = (smt::int(int.min()), int.max());
            format!("(ite (< {e} {min}) {min} (ite (> {e} {max}) {max} {e}))")
        };
        let smt = match name.as_str() {
            "min" => ite(&format!("(<= {a} {b})"), a, b),
            "max" => ite(&format!("(>= {a} {b})"), a, b),
            "abs_diff" => ite(&format!("(>= {a} {b})"), &format!("(- {a} {b})"), &format!("(- {b} {a})")),
            "saturating_add" => clamp(format!("(+ {a} {b})")),
            "saturating_sub" => clamp(format!("(- {a} {b})")),
            "saturating_mul" => clamp(format!("(* {a} {b})")),
            _ => return Err(unsupported()),
        };
        // `abs_diff` of signed integers is unsigned and always fits.
        let ty = if name == "abs_diff" { Ty::Int(IntType { signed: false, ..int }) } else { receiver.ty };
        Ok(Value { smt, ty })
    }
}

//! Machine words in a body: the operations of a wrapping operation, over bit-vectors.
//!
//! `+ - *` written plainly still must not overflow, as anywhere in Rust; `wrapping_add` and its
//! like are how a body says that wrapping is meant.

use super::*;

/// `a.wrapping_mul(b)` and the other methods a word has here.
pub(super) fn method(name: &str, receiver: &Value, argument: &Value) -> Option<Value> {
    let (a, b) = (&receiver.smt, &argument.smt);
    let smt = match name {
        "wrapping_add" => format!("(bvadd {a} {b})"),
        "wrapping_sub" => format!("(bvsub {a} {b})"),
        "wrapping_mul" => format!("(bvmul {a} {b})"),
        "min" => ite(&format!("(bvule {a} {b})"), a, b),
        "max" => ite(&format!("(bvuge {a} {b})"), a, b),
        _ => return None,
    };
    Some(Value { smt, ty: receiver.ty })
}

fn compared(op: BinOp) -> Option<&'static str> {
    Some(match op {
        BinOp::Eq => "=",
        BinOp::Ne => "distinct",
        BinOp::Lt => "bvult",
        BinOp::Le => "bvule",
        BinOp::Gt => "bvugt",
        BinOp::Ge => "bvuge",
        _ => return None,
    })
}

impl<'a> Exec<'a> {
    /// Two words of the same type under an operator.
    pub(super) fn over_words(&mut self, op: BinOp, a: &str, b: &str, int: IntType, text: &str, state: &State) -> Value {
        if let Some(symbol) = compared(op) {
            return Value { smt: format!("({symbol} {a} {b})"), ty: Ty::Bool };
        }
        let ty = Ty::Word(int);
        let overflow = format!("`{text}` may overflow {}; if wrapping is meant, say it with `wrapping_*`", ty_name(ty));
        let symbol = match op {
            BinOp::Add => {
                self.check(state, format!("(bvuge (bvadd {a} {b}) {a})"), overflow);
                "bvadd"
            }
            BinOp::Sub => {
                self.check(state, format!("(bvuge {a} {b})"), overflow);
                "bvsub"
            }
            BinOp::Mul => {
                self.check(state, format!("(bvumul_noovfl {a} {b})"), overflow);
                "bvmul"
            }
            BinOp::Div | BinOp::Rem => {
                self.check(state, format!("(distinct {b} {})", smt::word(0, int.bits)), format!("`{text}` may divide by zero"));
                if op == BinOp::Div {
                    "bvudiv"
                } else {
                    "bvurem"
                }
            }
            other => smt::operator(other),
        };
        Value { smt: format!("({symbol} {a} {b})"), ty }
    }

    /// `x << n`: the amount may be of another type, and must be less than the width of `x`.
    pub(super) fn shift(&mut self, op: BinOp, lhs: &Value, rhs: &Value, int: IntType, text: &str, state: &State) -> Res<Value> {
        let detail = format!("`{text}` may shift by {} bits or more", int.bits);
        let amount = match rhs.ty {
            Ty::Literal(by) if by >= 0 && by < i128::from(int.bits) => smt::word(by, int.bits),
            Ty::Literal(_) => return Err(outside(format!("`{text}` shifts by {} bits or more", int.bits))),
            Ty::Word(other) => {
                self.check(state, format!("(bvult {} {})", rhs.smt, smt::word(i128::from(int.bits), other.bits)), detail);
                match other.bits.cmp(&int.bits) {
                    std::cmp::Ordering::Less => format!("((_ zero_extend {}) {})", int.bits - other.bits, rhs.smt),
                    std::cmp::Ordering::Greater => format!("((_ extract {} 0) {})", int.bits - 1, rhs.smt),
                    std::cmp::Ordering::Equal => rhs.smt.clone(),
                }
            }
            _ => return Err(outside(format!("`{text}`"))),
        };
        Ok(Value { smt: format!("({} {} {amount})", smt::operator(op), lhs.smt), ty: lhs.ty })
    }
}

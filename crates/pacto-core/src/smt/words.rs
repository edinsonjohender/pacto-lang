//! Terms over machine words, as bit-vectors.
//!
//! A term says by itself what it is made of: a `Term::Word` leaf is a bit-vector of a known width.
//! Where a word meets a literal, the literal takes the width of the word; where two words of
//! different widths meet, the narrower is extended with zeros. Arithmetic wraps at that width.

use super::*;
use crate::ast::UnOp;

pub(super) enum Kind {
    /// An integer or a boolean: nothing to do with words.
    Other,
    /// A constant whose width is not fixed yet, with its value.
    Lit(i128),
    Word(u32),
}

pub(super) fn literal(value: i128, bits: u32) -> String {
    let mask = if bits >= 128 { u128::MAX } else { (1u128 << bits) - 1 };
    format!("(_ bv{} {bits})", (value as u128) & mask)
}

/// The narrowest machine width that holds a constant. A negative one takes the width it meets.
fn needed(value: i128) -> u32 {
    let fits = [8, 16, 32, 64].into_iter().find(|bits| value >= 0 && value < (1i128 << bits));
    fits.unwrap_or(if value < 0 { 0 } else { 128 })
}

fn width(kind: &Kind) -> u32 {
    match kind {
        Kind::Word(bits) => *bits,
        Kind::Lit(value) => needed(*value),
        Kind::Other => 0,
    }
}

fn sized((text, kind): &(String, Kind), bits: u32) -> String {
    match kind {
        Kind::Word(own) if *own < bits => format!("((_ zero_extend {}) {text})", bits - own),
        Kind::Lit(value) => literal(*value, bits),
        _ => text.clone(),
    }
}

/// What two constants give, where it is defined.
fn fold(op: BinOp, a: i128, b: i128) -> Option<i128> {
    let shift = u32::try_from(b).ok().filter(|by| *by < 127);
    match op {
        BinOp::Add => Some(a.wrapping_add(b)),
        BinOp::Sub => Some(a.wrapping_sub(b)),
        BinOp::Mul => Some(a.wrapping_mul(b)),
        BinOp::Div => a.checked_div(b),
        BinOp::Rem => a.checked_rem(b),
        BinOp::BitOr => Some(a | b),
        BinOp::BitXor => Some(a ^ b),
        BinOp::BitAnd => Some(a & b),
        BinOp::Shl => Some(shift.map_or(0, |by| a << by)),
        BinOp::Shr => Some(shift.map_or(0, |by| a >> by)),
        _ => None,
    }
}

fn over_words(op: BinOp, lhs: &(String, Kind), rhs: &(String, Kind)) -> (String, Kind) {
    let bits = width(&lhs.1).max(width(&rhs.1));
    let (a, b) = (sized(lhs, bits), sized(rhs, bits));
    let compared = |symbol: &str| (format!("({symbol} {a} {b})"), Kind::Other);
    match op {
        BinOp::Eq => compared("="),
        BinOp::Ne => compared("distinct"),
        BinOp::Lt => compared("bvult"),
        BinOp::Le => compared("bvule"),
        BinOp::Gt => compared("bvugt"),
        BinOp::Ge => compared("bvuge"),
        BinOp::Shl | BinOp::Shr => {
            // A shift keeps the width of what is shifted, however wide the amount is.
            let own = if let Kind::Word(own) = lhs.1 { own } else { bits };
            let shifted = format!("({} {a} {b})", operator(op));
            (if own < bits { format!("((_ extract {} 0) {shifted})", own - 1) } else { shifted }, Kind::Word(own))
        }
        BinOp::Add => (format!("(bvadd {a} {b})"), Kind::Word(bits)),
        BinOp::Sub => (format!("(bvsub {a} {b})"), Kind::Word(bits)),
        BinOp::Mul => (format!("(bvmul {a} {b})"), Kind::Word(bits)),
        BinOp::Div => (format!("(bvudiv {a} {b})"), Kind::Word(bits)),
        BinOp::Rem => (format!("(bvurem {a} {b})"), Kind::Word(bits)),
        _ => (format!("({} {a} {b})", operator(op)), Kind::Word(bits)),
    }
}

pub(super) fn typed(term: &Term) -> (String, Kind) {
    match term {
        Term::Len(_) | Term::At { .. } | Term::Fold { .. } => typed(&crate::ir::expand(term)),
        Term::Round { num, den } => (nearest(&typed(num).0, &typed(den).0), Kind::Other),
        Term::Select { array, index } => (select(&name(array), &typed(index).0), Kind::Other),
        Term::Quant { all, var, body, triggers } => {
            let triggers: Vec<String> = triggers.iter().map(|trigger| typed(trigger).0).collect();
            (quantified(*all, var, &typed(body).0, &triggers), Kind::Other)
        }
        Term::Total { var, from, to, body } => {
            let whole = match &**body {
                Term::Select { array, index } if **index == Term::Var(var.clone()) => Some(name(array)),
                _ => None,
            };
            (total(var, &typed(from).0, &typed(to).0, &typed(body).0, whole.as_deref()), Kind::Other)
        }
        // Lists hold integers: a wrapping operation has none.
        Term::Ite { cond, then, other } => (format!("(ite {} {} {})", typed(cond).0, typed(then).0, typed(other).0), Kind::Other),
        Term::Int(value) => (value.to_string(), Kind::Lit(i128::from(*value))),
        Term::Bool(value) => (value.to_string(), Kind::Other),
        Term::Var(text) => (name(text), Kind::Other),
        Term::Word { name: text, bits } => (name(text), Kind::Word(*bits)),
        Term::Un { op: UnOp::Not, arg } => (not(&typed(arg).0), Kind::Other),
        Term::Un { op: UnOp::Neg, arg } => match typed(arg) {
            (text, Kind::Word(bits)) => (format!("(bvneg {text})"), Kind::Word(bits)),
            (text, Kind::Lit(value)) => (format!("(- {text})"), Kind::Lit(value.wrapping_neg())),
            (text, Kind::Other) => (format!("(- {text})"), Kind::Other),
        },
        Term::Bin { op, lhs, rhs } => {
            let (left, right) = (typed(lhs), typed(rhs));
            let plain = || format!("({} {} {})", operator(*op), left.0, right.0);
            match (&left.1, &right.1) {
                (Kind::Word(_), _) | (_, Kind::Word(_)) => over_words(*op, &left, &right),
                (Kind::Lit(a), Kind::Lit(b)) => {
                    let folded = fold(*op, *a, *b);
                    // Over integers a constant expression stays as written; a bit operator exists only as its result.
                    let text = folded.filter(|_| op.is_bitwise()).map_or_else(plain, int);
                    (text, folded.map_or(Kind::Other, Kind::Lit))
                }
                _ => (plain(), Kind::Other),
            }
        }
    }
}

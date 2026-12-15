//! Terms: renaming, and the canonical text a clause is shown with.

use super::*;

impl Term {
    /// The same term with every variable renamed.
    pub fn rename(&self, to: &dyn Fn(&str) -> String) -> Term {
        match self {
            Term::Var(name) => Term::Var(to(name)),
            Term::Word { name, bits } => Term::Word { name: to(name), bits: *bits },
            Term::Un { op, arg } => Term::Un { op: *op, arg: Box::new(arg.rename(to)) },
            Term::Bin { op, lhs, rhs } => Term::bin(*op, lhs.rename(to), rhs.rename(to)),
            constant => constant.clone(),
        }
    }

    pub fn bin(op: BinOp, lhs: Term, rhs: Term) -> Term {
        Term::Bin { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }
    }

    /// Precedence level: the higher, the tighter.
    fn level(&self) -> u8 {
        match self {
            Term::Bin { op, .. } => match op {
                BinOp::Implies => 0,
                BinOp::Or => 1,
                BinOp::And => 2,
                BinOp::BitOr => 4,
                BinOp::BitXor => 5,
                BinOp::BitAnd => 6,
                BinOp::Shl | BinOp::Shr => 7,
                BinOp::Add | BinOp::Sub => 8,
                BinOp::Mul | BinOp::Div | BinOp::Rem => 9,
                _ => 3,
            },
            Term::Un { .. } => 10,
            _ => 11,
        }
    }

    fn text_at(&self, min_level: u8) -> String {
        let text = self.text();
        if self.level() < min_level {
            format!("({text})")
        } else {
            text
        }
    }

    /// Canonical text form, with minimal parentheses.
    pub fn text(&self) -> String {
        match self {
            Term::Int(value) => value.to_string(),
            Term::Bool(true) => "true".to_string(),
            Term::Bool(false) => "false".to_string(),
            Term::Var(name) | Term::Word { name, .. } => name.clone(),
            Term::Un { op, arg } => {
                let symbol = if *op == UnOp::Not { "!" } else { "-" };
                format!("{symbol}{}", arg.text_at(10))
            }
            Term::Bin { op, lhs, rhs } => {
                let level = self.level();
                // `==>` is right-associative; comparisons do not associate; the rest associate left.
                let (left, right) = match level {
                    0 => (1, 0),
                    3 => (4, 4),
                    _ => (level, level + 1),
                };
                format!("{} {} {}", lhs.text_at(left), op.symbol(), rhs.text_at(right))
            }
        }
    }
}

//! Terms: renaming, and the canonical text a clause is shown with.

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Term {
    Int(u64),
    Bool(bool),
    Var(String),
    /// A variable that is a machine word of so many bits.
    Word {
        name: String,
        bits: u32,
    },
    Un {
        op: UnOp,
        arg: Box<Term>,
    },
    Bin {
        op: BinOp,
        lhs: Box<Term>,
        rhs: Box<Term>,
    },
    /// `len(brood)`
    Len(String),
    /// `brood[index].field`. Zero, or false, at or past the length.
    At {
        list: String,
        index: Box<Term>,
        field: String,
        /// How many positions the list has, and whether what is read is a boolean.
        positions: u32,
        boolean: bool,
    },
    /// `sum(var in from .. to where filter: body)`, and `all`, `any`, `count`.
    Fold {
        kind: Fold,
        var: String,
        from: Box<Term>,
        to: Box<Term>,
        filter: Option<Box<Term>>,
        body: Box<Term>,
        /// The positions it ranges over at most: those of the longest list it reads.
        positions: u32,
    },
    /// `round(num / den)`: the quotient to the nearest whole number, a half away from zero.
    Round {
        num: Box<Term>,
        den: Box<Term>,
    },
    /// Never written: what lists unfold into.
    Ite {
        cond: Box<Term>,
        then: Box<Term>,
        other: Box<Term>,
    },
    /// Never written: what the variable `array` holds at a position. The variable is every position at once.
    Select {
        array: String,
        index: Box<Term>,
    },
    /// Never written: `body` at every position `var`, or at some. `triggers` are the reads at `var`
    /// that tell the solver which positions are worth looking at.
    Quant {
        all: bool,
        var: String,
        body: Box<Term>,
        triggers: Vec<Term>,
    },
    /// Never written: `body` added up for `var` from `from` up to, not including, `to`.
    Total {
        var: String,
        from: Box<Term>,
        to: Box<Term>,
        body: Box<Term>,
    },
}

impl Term {
    /// The same term with every variable renamed.
    pub fn rename(&self, to: &dyn Fn(&str) -> String) -> Term {
        match self {
            Term::Var(name) => Term::Var(to(name)),
            Term::Word { name, bits } => Term::Word { name: to(name), bits: *bits },
            Term::Un { op, arg } => Term::Un { op: *op, arg: Box::new(arg.rename(to)) },
            Term::Bin { op, lhs, rhs } => Term::bin(*op, lhs.rename(to), rhs.rename(to)),
            Term::Len(list) => Term::Len(to(list)),
            Term::At { list, index, field, positions, boolean } => Term::At {
                list: to(list),
                index: Box::new(index.rename(to)),
                field: field.clone(),
                positions: *positions,
                boolean: *boolean,
            },
            Term::Fold { kind, var, from, to: end, filter, body, positions } => {
                // The position is a name of the form itself: whatever is renamed, it stays.
                let inner = |name: &str| if name == var { name.to_string() } else { to(name) };
                Term::Fold {
                    kind: *kind,
                    var: var.clone(),
                    from: Box::new(from.rename(to)),
                    to: Box::new(end.rename(to)),
                    filter: filter.as_ref().map(|filter| Box::new(filter.rename(&inner))),
                    body: Box::new(body.rename(&inner)),
                    positions: *positions,
                }
            }
            Term::Ite { cond, then, other } => Term::ite(cond.rename(to), then.rename(to), other.rename(to)),
            Term::Round { num, den } => Term::Round { num: Box::new(num.rename(to)), den: Box::new(den.rename(to)) },
            Term::Select { .. } | Term::Quant { .. } | Term::Total { .. } => unreachable!("a term is unfolded last"),
            constant => constant.clone(),
        }
    }

    pub fn ite(cond: Term, then: Term, other: Term) -> Term {
        Term::Ite { cond: Box::new(cond), then: Box::new(then), other: Box::new(other) }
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
            Term::Len(list) => format!("len({list})"),
            Term::At { list, index, field, .. } if field.is_empty() => format!("{list}[{}]", index.text()),
            Term::At { list, index, field, .. } => format!("{list}[{}].{field}", index.text()),
            Term::Fold { kind, var, from, to, filter, body, .. } => {
                let filter = filter.as_ref().map(|filter| format!(" where {}", filter.text())).unwrap_or_default();
                format!("{}({var} in {} .. {}{filter}: {})", kind.word(), from.text_at(4), to.text_at(4), body.text())
            }
            Term::Ite { cond, then, other } => format!("(if {} then {} else {})", cond.text(), then.text(), other.text()),
            Term::Round { num, den } => format!("round({} / {})", num.text_at(9), den.text_at(10)),
            Term::Select { array, index } => format!("{array}[{}]", index.text()),
            Term::Quant { all, var, body, .. } => format!("{}({var}: {})", if *all { "all" } else { "any" }, body.text()),
            Term::Total { var, from, to, body } => format!("sum({var} in {} .. {}: {})", from.text_at(4), to.text_at(4), body.text()),
        }
    }
}

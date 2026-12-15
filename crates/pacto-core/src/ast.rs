//! Syntax tree of a specification.

use crate::diag::Span;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Bool,
    Int(IntType),
}

impl Serialize for Base {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntType {
    pub bits: u32,
    pub signed: bool,
}

impl Base {
    pub fn parse(name: &str) -> Option<Base> {
        if name == "bool" {
            return Some(Base::Bool);
        }
        let signed = name.starts_with('i');
        let bits: u32 = name.strip_prefix(['u', 'i'])?.parse().ok()?;
        [8, 16, 32, 64].contains(&bits).then_some(Base::Int(IntType { bits, signed }))
    }

    pub fn name(&self) -> String {
        match self {
            Base::Bool => "bool".to_string(),
            Base::Int(int) => format!("{}{}", if int.signed { 'i' } else { 'u' }, int.bits),
        }
    }
}

impl IntType {
    /// 128-bit types exist only inside generated bodies, as overflow-free intermediates.
    pub const WIDE: [IntType; 2] = [IntType { bits: 128, signed: false }, IntType { bits: 128, signed: true }];

    pub fn min(&self) -> i128 {
        match (self.signed, self.bits) {
            (false, _) => 0,
            (true, 128) => i128::MIN,
            (true, bits) => -(1i128 << (bits - 1)),
        }
    }

    /// For `u128` this is 2^127-1, not 2^128-1: stricter than Rust, so still sound.
    pub fn max(&self) -> i128 {
        match (self.signed, self.bits) {
            (_, 128) => i128::MAX,
            (true, bits) => (1i128 << (bits - 1)) - 1,
            (false, bits) => (1i128 << bits) - 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeName {
    Base(Base),
    Alias(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeRef {
    pub name: TypeName,
    pub refinement: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeDef {
    pub name: Name,
    pub base: Base,
    /// How many decimals a unit of this type is divided into: 3 counts thousandths. 0 for a whole number.
    pub scale: u32,
    pub refinement: Option<Expr>,
}

/// `type Brood = list of Batch max 64`: up to so many values of one type, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct ListDef {
    pub name: Name,
    /// What it holds, written as a field without a name: a plain type or an entity.
    pub element: Param,
    pub max: u32,
}

/// The bounded forms over the positions of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fold {
    All,
    Any,
    Sum,
    Count,
}

impl Fold {
    pub const EVERY: [Fold; 4] = [Fold::All, Fold::Any, Fold::Sum, Fold::Count];

    pub fn word(&self) -> &'static str {
        match self {
            Fold::All => "all",
            Fold::Any => "any",
            Fold::Sum => "sum",
            Fold::Count => "count",
        }
    }
}

/// A record with named fields and conditions that hold for every value of it.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityDef {
    pub name: Name,
    pub fields: Vec<Param>,
    pub invariants: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: Name,
    pub ty: TypeRef,
    /// A value that must not reach anything public.
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ErrorCase {
    pub name: Name,
    pub when: Expr,
}

/// A collection of entities, each found by its key. The shell keeps it; contracts say how it is used.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreDef {
    pub name: Name,
    pub key: Vec<Param>,
    pub entity: Name,
    /// Capabilities a caller must hold to open a transaction on it.
    pub needs: Vec<Name>,
}

/// `source = accounts(from)`
#[derive(Debug, Clone, PartialEq)]
pub struct LoadDef {
    pub name: Name,
    pub store: Name,
    pub keys: Vec<Name>,
}

/// `transfer(source, target, amount) -> (debited, credited)`
#[derive(Debug, Clone, PartialEq)]
pub struct RunDef {
    pub op: Name,
    pub args: Vec<Name>,
    pub results: Vec<Name>,
}

/// `source = debited`: what was loaded as `source` is replaced, under the key it was loaded from.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveDef {
    pub target: Name,
    pub value: Name,
}

/// An operation with no body: what it loads, the proved operation it runs, what it saves.
#[derive(Debug, Clone, PartialEq)]
pub struct AtomicDef {
    pub name: Name,
    pub inputs: Vec<Param>,
    pub outputs: Vec<Param>,
    pub needs: Vec<Name>,
    pub requires: Vec<Expr>,
    pub loads: Vec<LoadDef>,
    pub runs: Vec<RunDef>,
    pub saves: Vec<SaveDef>,
    /// `error: Name when missing source`: the error, and what was not there.
    pub missing: Vec<(Name, Name)>,
}

/// `several_writes "reason"`: one rule on writes, left aside on purpose.
#[derive(Debug, Clone, PartialEq)]
pub struct Excuse {
    pub risk: Name,
    pub reason: Name,
}

/// `at = now()`: the results of one call to an external operation, named.
#[derive(Debug, Clone, PartialEq)]
pub struct Observe {
    pub names: Vec<Name>,
    pub op: Name,
    pub args: Vec<Expr>,
}

/// `effect <= N`, or `effect >= N` when `at_least`.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaDef {
    pub effect: Name,
    pub at_least: bool,
    pub bound: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub name: Name,
    /// Implemented by hand outside the generated code; only its contract is known.
    pub external: bool,
    /// Arithmetic over machine words: `+ - *` wrap, and the bit operators exist.
    pub wrapping: bool,
    /// What the operation touches outside its own inputs and outputs.
    pub effects: Vec<Name>,
    /// `storage(read)`, `storage(write)`: the effect and what was written between the parentheses.
    pub modes: Vec<(Name, Name)>,
    /// The rules on writes this operation leaves aside on purpose, each with its reason.
    pub non_atomic: Vec<Excuse>,
    /// What the operation is allowed to let out about its secret inputs.
    pub reveals: Vec<Expr>,
    /// Capabilities a caller must hold, and capabilities handed out when outputs are returned.
    pub needs: Vec<Name>,
    pub grants: Vec<Name>,
    /// What the outside answered, given a name so the clauses that follow can speak of it.
    pub observes: Vec<Observe>,
    /// How many uses of an effect one call may, or must, make.
    pub quotas: Vec<QuotaDef>,
    pub inputs: Vec<Param>,
    pub outputs: Vec<Param>,
    /// Operations the implementation is allowed to call.
    pub uses: Vec<Name>,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub never: Vec<Expr>,
    pub errors: Vec<ErrorCase>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub module: Name,
    /// Errors this file adds to the project's catalog.
    pub errors: Vec<Name>,
    pub types: Vec<TypeDef>,
    pub lists: Vec<ListDef>,
    pub entities: Vec<EntityDef>,
    /// Things a caller has to hold to invoke some operations.
    pub capabilities: Vec<Name>,
    pub ops: Vec<Op>,
    pub stores: Vec<StoreDef>,
    pub atomics: Vec<AtomicDef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum UnOp {
    #[serde(rename = "!")]
    Not,
    #[serde(rename = "-")]
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BinOp {
    #[serde(rename = "==>")]
    Implies,
    #[serde(rename = "||")]
    Or,
    #[serde(rename = "&&")]
    And,
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = "+")]
    Add,
    #[serde(rename = "-")]
    Sub,
    #[serde(rename = "*")]
    Mul,
    #[serde(rename = "/")]
    Div,
    #[serde(rename = "%")]
    Rem,
    #[serde(rename = "|")]
    BitOr,
    #[serde(rename = "^")]
    BitXor,
    #[serde(rename = "&")]
    BitAnd,
    #[serde(rename = "<<")]
    Shl,
    #[serde(rename = ">>")]
    Shr,
}

impl BinOp {
    pub fn symbol(&self) -> &'static str {
        match self {
            BinOp::Implies => "==>",
            BinOp::Or => "||",
            BinOp::And => "&&",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::BitAnd => "&",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
        }
    }

    /// The operators over the bits of a word. They exist only in a `wrapping op`.
    pub fn is_bitwise(&self) -> bool {
        matches!(self, BinOp::BitOr | BinOp::BitXor | BinOp::BitAnd | BinOp::Shl | BinOp::Shr)
    }

    pub fn is_arithmetic(&self) -> bool {
        matches!(self, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem)
    }

    pub fn is_logical(&self) -> bool {
        matches!(self, BinOp::Implies | BinOp::Or | BinOp::And)
    }

    pub fn is_ordering(&self) -> bool {
        matches!(self, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int(u64),
    Bool(bool),
    /// `value`: the subject of a refinement.
    Value,
    Var(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `1.250`: 1250 units at scale 3. Gone after `scale::resolve`.
    Decimal {
        units: u64,
        scale: u32,
    },
    /// `truncate(x, 3)`: `x` brought to scale 3, toward zero. Gone after `scale::resolve`.
    Truncate(Box<Expr>, u32),
    /// `len(brood)`
    Len(String),
    /// `brood[i]`, or `brood[i].age`: `field` is empty or the path of field names after the index.
    At {
        list: String,
        index: Box<Expr>,
        field: String,
    },
    /// `sum(i in 0 .. len(brood) where brood[i].age > 3: brood[i].count)`
    Fold {
        kind: Fold,
        var: String,
        from: Box<Expr>,
        to: Box<Expr>,
        filter: Option<Box<Expr>>,
        body: Box<Expr>,
    },
}

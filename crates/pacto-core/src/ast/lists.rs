//! Lists in the syntax tree: the type, and the bounded forms over its positions.

use super::{Name, Param};
use serde::Serialize;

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

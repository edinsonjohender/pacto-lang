//! One handler per entry point: read the input, check it, call a verified operation.

use {name}::errors::Error;
use {name}::payments;

/// Why a request failed. Every variant has a stable code.
#[derive(Debug)]
pub enum Failure {
    /// The input does not meet what the contract requires of the caller.
    Rejected(&'static str),
    /// The operation ran and returned one of the project's errors.
    Operation(Error),
}

impl Failure {
    pub fn code(&self) -> &'static str {
        match self {
            Failure::Rejected(_) => "Rejected",
            Failure::Operation(error) => error.code(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Rejected(why) => f.write_str(why),
            Failure::Operation(error) => write!(f, "{error}"),
        }
    }
}

fn number(args: &[String], index: usize) -> Result<u64, Failure> {
    args.get(index).and_then(|text| text.parse().ok()).ok_or(Failure::Rejected("usage: <balance> <amount> <rate>"))
}

/// The contract of `payments::debit` is proved for inputs that meet its `where` clauses.
/// Nothing proves that the shell passes such inputs: this function is where that is checked.
pub fn debit(args: &[String]) -> Result<u64, Failure> {
    let (balance, amount, rate) = (number(args, 0)?, number(args, 1)?, number(args, 2)?);
    if balance > 1_000_000_000 || amount > 1_000_000_000 || amount == 0 {
        return Err(Failure::Rejected("amounts go from 1 to 1_000_000_000"));
    }
    if rate > 10_000 {
        return Err(Failure::Rejected("the rate is in basis points, up to 10_000"));
    }
    payments::debit(balance, amount, rate).map_err(|error| Failure::Operation(error.into()))
}

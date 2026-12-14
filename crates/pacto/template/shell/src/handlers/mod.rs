//! One handler per entry point: read the input, call an operation.

use {name}::errors::Error;
use {name}::payments;

/// Why a request failed. Every variant has a stable code.
#[derive(Debug)]
pub enum Failure {
    /// The request could not be read.
    Usage(&'static str),
    /// The operation refused the call or returned one of the project's errors.
    Operation(Error),
}

impl Failure {
    pub fn code(&self) -> &'static str {
        match self {
            Failure::Usage(_) => "Usage",
            Failure::Operation(error) => error.code(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Usage(why) => f.write_str(why),
            Failure::Operation(error) => write!(f, "{error}"),
        }
    }
}

fn number(args: &[String], index: usize) -> Result<u64, Failure> {
    args.get(index).and_then(|text| text.parse().ok()).ok_or(Failure::Usage("usage: <balance> <amount> <rate>"))
}

/// No range checks here. `payments::debit` evaluates its contract on the inputs and answers
/// `Error::Rejected` for a call outside it; the proved code only runs on inputs it was proved for.
pub fn debit(args: &[String]) -> Result<u64, Failure> {
    let (balance, amount, rate) = (number(args, 0)?, number(args, 1)?, number(args, 2)?);
    payments::debit(balance, amount, rate).map_err(Failure::Operation)
}

//! The one place that writes logs. A value wrapped in `Secret` never reaches them.

use std::fmt;

/// A value that must not be printed. `Debug` shows a placeholder; reading it takes an explicit call.
// The shell has no secret yet: keep the type so the first one has a place to go.
#[allow(dead_code)]
pub struct Secret<T>(T);

#[allow(dead_code)]
impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Secret(value)
    }

    /// The only way to the value. Search for this name to audit every use.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

pub struct Logger;

impl Logger {
    pub fn stderr() -> Self {
        Logger
    }

    /// One line per event: a stable code, then the details.
    pub fn error(&self, code: &str, details: &dyn fmt::Display) {
        eprintln!("error code={code} {details}");
    }
}

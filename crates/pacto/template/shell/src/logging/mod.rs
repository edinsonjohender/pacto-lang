//! The one place that writes logs.
//!
//! A value the contracts mark `secret` arrives here as `{name}::secret::Secret`: it has no `Display`
//! and its `Debug` prints a placeholder, so it cannot be logged by accident.

use std::fmt;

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

//! `pacto.lock`: what was accepted for each operation, and what the generated files must contain.
//!
//! It is committed. With it, a checkout can tell an untouched implementation from an edited or outdated one.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub const FILE: &str = "pacto.lock";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Hash of the operation's contract, with the contracts of everything it uses.
    pub contract: String,
    /// Hash of the accepted body.
    pub body: String,
    pub generator: String,
    pub attempts: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    pub version: u32,
    /// By operation id.
    pub operations: BTreeMap<String, Entry>,
    /// Hash of every generated file, by path from the project root.
    pub files: BTreeMap<String, String>,
}

/// Hash of a text, the same whatever line endings a checkout gave it.
pub fn hash(text: &str) -> String {
    Sha256::digest(text.replace("\r\n", "\n").as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Lock {
    /// The stored lock; an empty one if the project was never built.
    pub fn read(root: &Path) -> Lock {
        let text = std::fs::read_to_string(root.join(FILE)).ok();
        text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn write(&self, root: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).expect("locks serialize");
        std::fs::write(root.join(FILE), format!("{text}\n"))
    }
}

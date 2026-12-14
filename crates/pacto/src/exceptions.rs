//! The risks a project took on purpose: every `non_atomic`, with its reason, in one place to review.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use serde_json::{json, Value};

/// One line and one JSON entry per exception, then the notes the proofs left.
pub fn listed<'a>(ops: impl Iterator<Item = &'a Operation>, notes: &[Diagnostic]) -> (String, Value) {
    let taken: Vec<(&str, &str)> = ops.filter_map(|op| op.non_atomic.as_deref().map(|reason| (op.id.as_str(), reason))).collect();
    let mut text: String = taken.iter().map(|(id, reason)| format!("non_atomic: {id}: \"{reason}\"\n")).collect();
    for note in notes {
        text.push_str(&format!("note[{}]: {}: {}\n", note.code, note.node.as_deref().unwrap_or(""), note.detail));
    }
    let entries: Vec<Value> = taken.iter().map(|(id, reason)| json!({ "operation": id, "non_atomic": reason })).collect();
    (text, json!({ "exceptions": entries, "notes": notes }))
}

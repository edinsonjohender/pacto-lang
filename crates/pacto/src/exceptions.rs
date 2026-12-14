//! The risks a project took on purpose: every `non_atomic`, with its reason, in one place to review.

use crate::diag::Diagnostic;
use crate::ir::Operation;
use serde_json::{json, Value};

/// One line and one JSON entry per exception, then the notes the proofs left.
pub fn listed<'a>(ops: impl Iterator<Item = &'a Operation>, notes: &[Diagnostic]) -> (String, Value) {
    let taken: Vec<(&str, &str, &str)> =
        ops.flat_map(|op| op.non_atomic.iter().map(|excuse| (op.id.as_str(), excuse.risk.as_str(), excuse.reason.as_str()))).collect();
    let mut text: String = taken.iter().map(|(id, risk, reason)| format!("non_atomic: {id}: {risk}: \"{reason}\"\n")).collect();
    for note in notes {
        text.push_str(&format!("note[{}]: {}: {}\n", note.code, note.node.as_deref().unwrap_or(""), note.detail));
    }
    let entries: Vec<Value> =
        taken.iter().map(|(id, risk, reason)| json!({ "operation": id, "risk": risk, "non_atomic": reason })).collect();
    (text, json!({ "exceptions": entries, "notes": notes }))
}

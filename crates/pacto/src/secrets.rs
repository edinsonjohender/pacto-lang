//! A lint for credentials left in the project. It is the weak layer: it knows shapes, not meaning.

use pacto_core::diag::{Diagnostic, Span};
use std::path::Path;

/// (what it looks like, prefix, how many token characters must follow).
const SHAPES: &[(&str, &str, usize)] = &[
    ("an Anthropic API key", "sk-ant-", 20),
    ("an OpenAI-style API key", "sk-proj-", 20),
    ("a GitHub token", "ghp_", 30),
    ("a GitHub token", "github_pat_", 30),
    ("an AWS access key", "AKIA", 16),
    ("a Slack token", "xoxb-", 20),
    ("a Slack token", "xoxp-", 20),
    ("a Google API key", "AIza", 30),
];
const PRIVATE_KEY: &str = "PRIVATE KEY-----";
const SKIPPED: &[&str] = &[".git", "target", ".pacto", "node_modules"];
const MAX_BYTES: u64 = 1_000_000;

fn token_length(text: &str) -> usize {
    text.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count()
}

/// What a line holds that looks like a credential, with its column. The credential itself is never returned.
fn in_line(line: &str) -> Option<(usize, String)> {
    if line.contains("-----BEGIN") && line.contains(PRIVATE_KEY) {
        return Some((1, "a private key".to_string()));
    }
    SHAPES.iter().find_map(|(what, prefix, tail)| {
        let found = line.match_indices(prefix).find(|(at, _)| token_length(&line[at + prefix.len()..]) >= *tail)?;
        Some((found.0 + 1, format!("{what} (`{prefix}…`)")))
    })
}

fn scan_file(root: &Path, file: &Path, errors: &mut Vec<Diagnostic>) {
    if std::fs::metadata(file).map_or(true, |meta| meta.len() > MAX_BYTES) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(file) else { return };
    let name = file.strip_prefix(root).unwrap_or(file).to_string_lossy().replace('\\', "/");
    for (index, line) in text.lines().enumerate() {
        if let Some((col, what)) = in_line(line) {
            let span = Span { line: index as u32 + 1, col: col as u32 };
            errors.push(Diagnostic::new("E0810", format!("looks like {what}")).at(span).in_file(&name));
        }
    }
}

fn scan_dir(root: &Path, dir: &Path, errors: &mut Vec<Diagnostic>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for entry in entries {
        let name = entry.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        if entry.is_dir() && !SKIPPED.contains(&name.as_str()) {
            scan_dir(root, &entry, errors);
        } else if entry.is_file() && name != ".env" {
            scan_file(root, &entry, errors);
        }
    }
}

/// `.env.example` documents names; a value there is a secret on its way to the repository.
fn example_has_values(root: &Path) -> Vec<Diagnostic> {
    let text = std::fs::read_to_string(root.join(".env.example")).unwrap_or_default();
    let assigned =
        |line: &&str| !line.trim_start().starts_with('#') && line.split_once('=').is_some_and(|(_, value)| !value.trim().is_empty());
    let name = |line: &str| line.split_once('=').map_or("", |(name, _)| name).trim().to_string();
    let error = |line: &str| Diagnostic::new("E0811", format!("`{}` has a value; list the name only", name(line))).in_file(".env.example");
    text.lines().filter(assigned).map(error).collect()
}

fn env_is_ignored(root: &Path) -> Option<Diagnostic> {
    if !root.join(".env").exists() {
        return None;
    }
    let ignore = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
    let ignored = ignore.lines().any(|line| matches!(line.trim(), ".env" | "/.env" | ".env*" | "*.env"));
    (!ignored).then(|| Diagnostic::new("E0811", "`.env` exists and `.gitignore` does not list it").in_file(".gitignore"))
}

/// Every credential-shaped string in the project, and whether the secrets files are set up safely.
pub fn lint(root: &Path) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    scan_dir(root, root, &mut errors);
    errors.extend(example_has_values(root));
    errors.extend(env_is_ignored(root));
    errors
}

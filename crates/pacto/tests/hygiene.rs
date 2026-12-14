//! The limits Pacto puts on generated code, applied to its own sources.

use std::path::{Path, PathBuf};

const MAX_FILE_LINES: usize = 400;

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()) {
        if entry.is_dir() {
            sources(&entry, found);
        } else if entry.extension().is_some_and(|extension| extension == "rs") {
            found.push(entry);
        }
    }
}

/// Function length is enforced by clippy (`too-many-lines-threshold`); file length has no lint, so it is tested here.
#[test]
fn no_source_file_is_too_long() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for member in ["pacto-core/src", "pacto/src", "pacto-core/tests", "pacto/tests"] {
        sources(&crates.join(member), &mut found);
    }
    assert!(found.len() > 20, "sources not found");
    let long: Vec<String> = found
        .iter()
        .map(|file| (file, std::fs::read_to_string(file).unwrap().lines().count()))
        .filter(|(_, lines)| *lines > MAX_FILE_LINES)
        .map(|(file, lines)| format!("{} ({lines} lines)", file.display()))
        .collect();
    assert!(long.is_empty(), "files over {MAX_FILE_LINES} lines: {long:?}");
}

/// Every crate takes its version from the workspace: there is one version to bump.
#[test]
fn one_version_for_the_workspace() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for member in ["pacto-core", "pacto"] {
        let manifest = std::fs::read_to_string(crates.join(member).join("Cargo.toml")).unwrap();
        assert!(manifest.contains("version.workspace = true"), "{member} sets its own version");
        assert!(manifest.contains("[lints]\nworkspace = true"), "{member} does not use the workspace lints");
    }
}

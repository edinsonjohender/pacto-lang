//! `pacto init`: a project that already builds, with one owner per directory.

use crate::assemble::{self, Source};
use crate::commands::{failure, Options, Outcome};
use crate::generate::{Generator, Proposal, Request};
use pacto_core::diag::Diagnostic;
use std::path::Path;

/// (path in the new project, text). `{name}` stands for the project's name.
const FILES: &[(&str, &str)] = &[
    ("pacto.toml", include_str!("../template/pacto.toml")),
    (".gitignore", include_str!("../template/gitignore")),
    (".gitattributes", include_str!("../template/gitattributes")),
    (".env.example", include_str!("../template/env.example")),
    ("Cargo.toml", include_str!("../template/Cargo.toml.in")),
    ("README.md", include_str!("../template/README.md")),
    ("contracts/errors/errors.pacto", include_str!("../template/contracts/errors/errors.pacto")),
    ("contracts/shared/money.pacto", include_str!("../template/contracts/shared/money.pacto")),
    ("contracts/payments.pacto", include_str!("../template/contracts/payments.pacto")),
    ("shell/Cargo.toml", include_str!("../template/shell/Cargo.toml.in")),
    ("shell/src/main.rs", include_str!("../template/shell/src/main.rs")),
    ("shell/src/handlers/mod.rs", include_str!("../template/shell/src/handlers/mod.rs")),
    ("shell/src/logging/mod.rs", include_str!("../template/shell/src/logging/mod.rs")),
];

/// The bodies of the example operations. They go through the same proof as any other.
const BODIES: &[(&str, &str)] = &[
    ("money.fee", include_str!("../template/bodies/money.fee.rs")),
    ("payments.debit", include_str!("../template/bodies/payments.debit.rs")),
];

struct Template;

impl Generator for Template {
    fn name(&self) -> String {
        "template".to_string()
    }

    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic> {
        let found = BODIES.iter().find(|(id, _)| *id == request.op.id);
        let body = found.ok_or_else(|| Diagnostic::new("E0702", format!("the template has no body for `{}`", request.op.id)))?;
        Ok(Proposal { body: body.1.to_string(), spec_change: None })
    }
}

fn default_name(dir: &Path) -> String {
    let name = dir.canonicalize().ok().and_then(|path| path.file_name().map(|name| name.to_string_lossy().to_lowercase()));
    let cleaned: String = name.unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if cleaned.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        cleaned
    } else {
        format!("project_{cleaned}")
    }
}

fn write(dir: &Path, name: &str) -> std::io::Result<()> {
    for (path, text) in FILES {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(dir))?;
        std::fs::write(file, text.replace("{name}", name))?;
    }
    Ok(())
}

/// Creates the skeleton in `dir` and builds it. Never overwrites: any file in the way stops it.
pub fn init(dir: &Path, name: Option<&str>) -> Outcome {
    let failed = |detail: String| failure(dir, vec![Diagnostic::new("E0003", detail)]);
    if let Err(error) = std::fs::create_dir_all(dir) {
        return failed(format!("{}: {error}", dir.display()));
    }
    let name = name.map(str::to_string).unwrap_or_else(|| default_name(dir));
    if let Some((taken, _)) = FILES.iter().find(|(path, _)| dir.join(path).exists()) {
        return failed(format!("`{taken}` already exists in {}; nothing was written", dir.display()));
    }
    if let Err(error) = write(dir, &name) {
        return failed(format!("{}: {error}", dir.display()));
    }
    let built = assemble::build_with(dir, Source { options: &Options::default(), given: Some(&mut Template) });
    if !built.ok {
        return built;
    }
    let text = format!("created project `{name}` in {}\n{}", dir.display(), built.text);
    Outcome { ok: true, json: serde_json::json!({ "ok": true, "project": name, "build": built.json }), text }
}

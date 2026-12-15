//! `pacto doctor`: what Pacto would use to prove and to compile, and whether it is sound.
//!
//! A field install of 0.1.0 found that a machine can have Z3 and still fail, because `check` also
//! needs rustc. Both are reported here, since both are what a working install means.

use crate::commands::Outcome;
use crate::solver_install;
use crate::z3::{self, Origin};
use pacto_core::diag::Diagnostic;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// One thing Pacto needs, as the report sees it.
struct Finding {
    ok: bool,
    line: String,
    json: Value,
}

pub fn doctor() -> Result<Outcome, Diagnostic> {
    let solver = solver_finding();
    let rust = rustc_finding();
    let ok = solver.ok && rust.ok;
    let mut text = String::new();
    for finding in [&solver, &rust] {
        text.push_str(&finding.line);
        text.push('\n');
    }
    if !ok {
        text.push_str("\nsomething is missing; the lines above say what\n");
    }
    let json = json!({"ok": ok, "solver": solver.json, "rustc": rust.json});
    Ok(Outcome { ok, json, text })
}

fn solver_finding() -> Finding {
    let Ok((solver, origin)) = z3::Solver::find() else {
        return Finding {
            ok: false,
            line: format!("solver   not found\n  `pacto setup` installs Z3 {} and checks its hash", solver_install::PINNED),
            json: json!({"ok": false, "found": false}),
        };
    };
    let path = solver.path.clone();
    let shown = resolve(&path);
    let Some(version) = z3::version_of(&path) else {
        return Finding {
            ok: false,
            line: format!(
                "solver   {} ({})\n  it runs but does not answer a version; Pacto cannot tell what it is",
                shown.display(),
                origin.why()
            ),
            json: json!({"ok": false, "found": true, "path": shown.to_string_lossy(), "origin": origin.why()}),
        };
    };
    let below = z3::below_floor(&version);
    Finding {
        ok: !below,
        line: format!("solver   Z3 {version} at {} ({}){}", shown.display(), origin.why(), note(&version, below, origin)),
        json: json!({
            "ok": !below,
            "found": true,
            "path": shown.to_string_lossy(),
            "origin": origin.why(),
            "version": version,
            "pinned": solver_install::PINNED,
            "below_floor": below,
        }),
    }
}

/// What is worth saying about a version beyond the version itself.
fn note(version: &str, below: bool, origin: Origin) -> String {
    let pinned = solver_install::PINNED;
    match (below, version == pinned, origin) {
        (true, _, _) => {
            format!("\n  older than {pinned}, which is the oldest Pacto has been measured against; `pacto setup` installs {pinned}")
        }
        (false, false, _) => format!("\n  Pacto pins {pinned}; this is newer, which is fine -- 5.5.0 proves the same bodies, measured"),
        (false, true, Origin::Installed) => "\n  installed by Pacto, hash verified at the time".to_string(),
        (false, true, _) => String::new(),
    }
}

fn rustc_finding() -> Finding {
    let Some(version) = tool_version("rustc") else {
        return Finding {
            ok: false,
            line: "rustc    not found\n  `pacto check` compiles what it proved, and needs rustc on the PATH".to_string(),
            json: json!({"ok": false, "found": false}),
        };
    };
    Finding { ok: true, line: format!("rustc    {version}"), json: json!({"ok": true, "found": true, "version": version}) }
}

fn tool_version(program: &str) -> Option<String> {
    let output = Command::new(program).arg("--version").output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|text| !text.is_empty())
}

/// A bare `z3` says nothing about which one; ask the system where it is.
fn resolve(path: &Path) -> PathBuf {
    if path.components().count() > 1 {
        return path.to_path_buf();
    }
    let which = if cfg!(target_os = "windows") { "where" } else { "which" };
    let Ok(output) = Command::new(which).arg(path).output() else { return path.to_path_buf() };
    let found = String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or_default().trim().to_string();
    if output.status.success() && !found.is_empty() {
        PathBuf::from(found)
    } else {
        path.to_path_buf()
    }
}

//! Z3 as an external process: the prover the command line uses.

use pacto_core::diag::Diagnostic;
use pacto_core::smt::{self, Answer, Prover, Query, Sort};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub struct Solver {
    pub path: PathBuf,
    pub timeout_ms: u32,
}

impl Solver {
    /// Looks for Z3: the `PACTO_Z3` variable, then `PATH`, then the winget install.
    pub fn locate() -> Result<Solver, Diagnostic> {
        let candidates = std::env::var_os("PACTO_Z3").map(PathBuf::from).into_iter().chain([PathBuf::from("z3")]).chain(winget_z3());
        for path in candidates {
            let probe = Command::new(&path).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status();
            if probe.is_ok_and(|status| status.success()) {
                return Ok(Solver { path, timeout_ms: 10_000 });
            }
        }
        Err(Diagnostic::new("E0531", "`z3` was not found; install it or set PACTO_Z3 to its path"))
    }
}

impl Prover for Solver {
    /// Answers every query in a single solver process.
    fn prove(&self, consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> Result<Vec<Answer>, Diagnostic> {
        let failed = |why: String| Diagnostic::new("E0531", format!("could not run z3: {why}"));
        let mut child = Command::new(&self.path)
            .args(["-in", "-smt2", &format!("-t:{}", self.timeout_ms)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        let script = smt::script(consts, base, queries);
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
        let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
        let _ = writer.join();
        let stdout = String::from_utf8_lossy(&output.stdout);
        smt::answers(&stdout, queries.len()).ok_or_else(|| failed(format!("unexpected output: {}", stdout.trim())))
    }
}

fn winget_z3() -> Vec<PathBuf> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return Vec::new() };
    let packages = PathBuf::from(local).join("Microsoft/WinGet/Packages");
    let subdirs = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    subdirs(packages)
        .filter(|path| path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Microsoft.Z3")))
        .flat_map(subdirs)
        .map(|path| path.join("bin/z3.exe"))
        .collect()
}

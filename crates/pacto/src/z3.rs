//! Z3 as an external process: the prover the command line uses.

use pacto_core::diag::Diagnostic;
use pacto_core::smt::{self, Answer, Prover, Query, Sort, Told};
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

/// How long the first look at a question about totals may take: the one that can find a counterexample.
const FIRST_MS: u32 = 1_000;

impl Solver {
    /// Runs one script and reads the answer to each of its questions.
    pub fn run(&self, script: String, timeout_ms: u32, expected: usize) -> Result<Vec<Answer>, Diagnostic> {
        let failed = |why: String| Diagnostic::new("E0531", format!("could not run z3: {why}"));
        let mut child = Command::new(&self.path)
            .args(["-in", "-smt2", &format!("-t:{timeout_ms}")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        if let Some(path) = std::env::var_os("PACTO_SMT") {
            // For looking at what the solver is asked: the last script, as sent.
            let _ = std::fs::write(path, &script);
        }
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
        let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
        let _ = writer.join();
        let stdout = String::from_utf8_lossy(&output.stdout);
        smt::answers(&stdout, expected).ok_or_else(|| failed(format!("unexpected output: {}", stdout.trim())))
    }
}

impl Prover for Solver {
    /// Answers every query in a single solver process. Queries that add up what a list holds are
    /// asked in turns, each with more said about totals, and each only for what the turn before
    /// left open: the first, brief and with nothing said, settles most of them either way and is
    /// the only one that finds a counterexample.
    fn prove(&self, consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> Result<Vec<Answer>, Diagnostic> {
        if !smt::totals(base, queries) {
            return self.run(smt::script(consts, base, queries), self.timeout_ms, queries.len());
        }
        let mut answers = vec![Answer::Unknown; queries.len()];
        for told in Told::IN_TURN {
            let open: Vec<usize> = (0..answers.len()).filter(|index| answers[*index] == Answer::Unknown).collect();
            if open.is_empty() {
                break;
            }
            let asked: Vec<Query> = open.iter().map(|index| queries[*index].clone()).collect();
            let timeout = if told == Told::Nothing { FIRST_MS.min(self.timeout_ms) } else { self.timeout_ms };
            let found = self.run(smt::script_told(consts, base, &asked, told), timeout, asked.len())?;
            for (index, answer) in open.into_iter().zip(found) {
                answers[index] = answer;
            }
        }
        Ok(answers)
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

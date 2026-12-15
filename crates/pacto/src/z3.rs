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
            // For looking at what the solver is asked: every script of this run, as sent, one after another.
            static SENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let turn = SENT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let _ = std::fs::write(format!("{}.{turn}", path.to_string_lossy()), &script);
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

/// How many solver processes run at once when queries are asked each on its own.
const AT_ONCE: usize = 4;

impl Solver {
    /// Each query in a process of its own, a few at a time. A solver that has answered other
    /// queries answers the next one differently: measured, one that got no answer in ten seconds
    /// as the fourth of a script was proved in a tenth of a second alone.
    fn each_alone(&self, consts: &[(String, Sort)], base: &[String], asked: &[Query], told: Told) -> Result<Vec<Answer>, Diagnostic> {
        let one = |query: &Query| {
            let script = smt::script_told(consts, base, std::slice::from_ref(query), told);
            self.run(script, self.timeout_ms, 1).map(|mut answers| answers.remove(0))
        };
        let mut found = Vec::new();
        for some in asked.chunks(AT_ONCE) {
            let answers: Vec<Result<Answer, Diagnostic>> = std::thread::scope(|scope| {
                let running: Vec<_> = some.iter().map(|query| scope.spawn(|| one(query))).collect();
                running.into_iter().map(|thread| thread.join().expect("the solver thread ended")).collect()
            });
            for answer in answers {
                found.push(answer?);
            }
        }
        Ok(found)
    }
}

impl Prover for Solver {
    /// Answers every query in a single solver process. Queries that add up what a list holds are
    /// asked in turns, each with more said about totals, and each only for what the turn before
    /// left open: the first, brief, in one process and with nothing said, settles most of them
    /// either way and is the only one that finds a counterexample. The others ask each query alone.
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
            let found = match told {
                Told::Nothing => self.run(smt::script_told(consts, base, &asked, told), FIRST_MS.min(self.timeout_ms), asked.len())?,
                _ => self.each_alone(consts, base, &asked, told)?,
            };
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

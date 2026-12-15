//! Z3 as an external process: the prover the command line uses.

use pacto_core::diag::Diagnostic;
use pacto_core::smt::{self, Answer, Prover, Query, Sort, Told};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct Solver {
    pub path: PathBuf,
    pub timeout_ms: u32,
}

/// Where a solver was found, so `doctor` can say it and `setup` can be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The `PACTO_Z3` variable.
    Named,
    /// Installed by `pacto setup`, under Pacto's own directory.
    Installed,
    /// Found on the `PATH`.
    Path,
    /// The winget install on Windows.
    Winget,
}

impl Origin {
    pub fn why(self) -> &'static str {
        match self {
            Origin::Named => "the PACTO_Z3 variable",
            Origin::Installed => "installed by `pacto setup`",
            Origin::Path => "found on the PATH",
            Origin::Winget => "the winget install",
        }
    }
}

/// Every place Pacto looks, in order. A copy Pacto installed and hashed itself comes before
/// whatever else is on the machine, the way Dafny prefers its own over the PATH.
pub fn candidates() -> Vec<(PathBuf, Origin)> {
    let named = std::env::var_os("PACTO_Z3").map(|path| (PathBuf::from(path), Origin::Named));
    let installed = crate::solver_install::installed().ok().map(|path| (path, Origin::Installed));
    named
        .into_iter()
        .chain(installed)
        .chain([(PathBuf::from("z3"), Origin::Path)])
        .chain(winget_z3().into_iter().map(|path| (path, Origin::Winget)))
        .collect()
}

/// The version a solver answers, as `x.y.z`. Asked over SMT-LIB, which is what Verus reads:
/// `--version` prints a line to parse, `(get-info :version)` answers a value.
pub fn version_of(path: &Path) -> Option<String> {
    let mut child =
        Command::new(path).args(["-in", "-smt2"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let writer = std::thread::spawn(move || stdin.write_all(b"(get-info :version)\n"));
    let output = child.wait_with_output().ok()?;
    let _ = writer.join();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let quoted = stdout.split('"').nth(1)?;
    // Z3 can answer `4.16.0 - build hashcode ...`; the version is what comes first.
    let version = quoted.split_whitespace().next()?;
    version.chars().next().is_some_and(|c| c.is_ascii_digit()).then(|| version.to_string())
}

/// Older than this was never run against this suite, so Pacto cannot say what it would do.
/// A newer one is not objected to: 5.5.0 proves the same bodies as 5.1.0, measured, and faster.
pub fn below_floor(version: &str) -> bool {
    let parts = |text: &str| -> Vec<u32> { text.split('.').map(|part| part.parse().unwrap_or(0)).collect() };
    parts(version) < parts(crate::solver_install::PINNED)
}

impl Solver {
    /// Looks for Z3 in every place Pacto knows, and says where it came from.
    pub fn find() -> Result<(Solver, Origin), Diagnostic> {
        for (path, origin) in candidates() {
            let probe = Command::new(&path).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status();
            if probe.is_ok_and(|status| status.success()) {
                return Ok((Solver { path, timeout_ms: 10_000 }, origin));
            }
        }
        Err(Diagnostic::new("E0531", missing()))
    }

    /// Looks for Z3: the `PACTO_Z3` variable, Pacto's own directory, `PATH`, then winget.
    pub fn locate() -> Result<Solver, Diagnostic> {
        Solver::find().map(|(solver, _)| solver)
    }
}

/// What to say when there is no solver: what is missing, and the one command that fixes it.
fn missing() -> String {
    format!(
        "Pacto proves contracts with Z3, and found none.\n  `pacto setup` downloads Z3 {} into {} and checks it against the hash Pacto has for it\n  or install Z3 yourself and set PACTO_Z3 to the executable",
        crate::solver_install::PINNED,
        crate::solver_install::home().map(|home| home.display().to_string()).unwrap_or_else(|_| "Pacto's own directory".to_string()),
    )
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

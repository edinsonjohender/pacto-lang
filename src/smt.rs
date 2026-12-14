//! Translation to SMT-LIB and dialogue with the solver (Z3 as an external process).

use crate::ast::{BinOp, UnOp};
use crate::diag::Diagnostic;
use crate::ir::Term;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Division and remainder truncating toward zero, as in Rust. SMT-LIB `div` does not for negatives.
const PRELUDE: &str = "\
(define-fun tdiv ((a Int) (b Int)) Int
  (ite (>= a 0) (ite (> b 0) (div a b) (- (div a (- b))))
                (ite (> b 0) (- (div (- a) b)) (div (- a) (- b)))))
(define-fun trem ((a Int) (b Int)) Int (- a (* b (tdiv a b))))
";
const MARK: &str = "@@";

pub fn name(text: &str) -> String {
    format!("|{text}|")
}

pub fn int(value: i128) -> String {
    if value < 0 {
        format!("(- {})", value.unsigned_abs())
    } else {
        value.to_string()
    }
}

pub fn and(parts: &[String]) -> String {
    match parts {
        [] => "true".to_string(),
        [one] => one.clone(),
        many => format!("(and {})", many.join(" ")),
    }
}

pub fn not(part: &str) -> String {
    format!("(not {part})")
}

pub fn operator(op: BinOp) -> &'static str {
    match op {
        BinOp::Implies => "=>",
        BinOp::Or => "or",
        BinOp::And => "and",
        BinOp::Eq => "=",
        BinOp::Ne => "distinct",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "tdiv",
        BinOp::Rem => "trem",
    }
}

/// A contract term as an SMT expression over mathematical integers.
pub fn term(term: &Term) -> String {
    match term {
        Term::Int(value) => value.to_string(),
        Term::Bool(value) => value.to_string(),
        Term::Var(text) => name(text),
        Term::Un { op: UnOp::Not, arg } => not(&self::term(arg)),
        Term::Un { op: UnOp::Neg, arg } => format!("(- {})", self::term(arg)),
        Term::Bin { op, lhs, rhs } => {
            format!("({} {} {})", operator(*op), self::term(lhs), self::term(rhs))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Int,
    Bool,
}

/// "Under `assumptions`, does `goal` always hold?"
#[derive(Debug, Clone)]
pub struct Query {
    pub assumptions: Vec<String>,
    pub goal: String,
    /// Expressions whose value is requested if there is a counterexample.
    pub show: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Proved,
    /// Counterexample: one value per expression in `show`.
    Refuted(Vec<String>),
    Unknown,
}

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

    fn script(&self, consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> String {
        let mut script = PRELUDE.to_string();
        for (text, sort) in consts {
            script.push_str(&format!("(declare-const {} {sort:?})\n", name(text)));
        }
        for fact in base {
            script.push_str(&format!("(assert {fact})\n"));
        }
        for query in queries {
            script.push_str("(push)\n");
            for fact in &query.assumptions {
                script.push_str(&format!("(assert {fact})\n"));
            }
            script.push_str(&format!("(assert (not {}))\n(echo \"{MARK}\")\n(check-sat)\n", query.goal));
            if !query.show.is_empty() {
                script.push_str(&format!("(get-value ({}))\n", query.show.join(" ")));
            }
            script.push_str("(pop)\n");
        }
        script
    }

    /// Answers every query in a single solver process.
    pub fn prove(&self, consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> Result<Vec<Answer>, Diagnostic> {
        let failed = |why: String| Diagnostic::new("E0531", format!("could not run z3: {why}"));
        let mut child = Command::new(&self.path)
            .args(["-in", "-smt2", &format!("-t:{}", self.timeout_ms)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        let script = self.script(consts, base, queries);
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let writer = std::thread::spawn(move || stdin.write_all(script.as_bytes()));
        let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
        let _ = writer.join();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let answers: Vec<Answer> = stdout.split(MARK).skip(1).map(answer).collect();
        if answers.len() != queries.len() {
            return Err(failed(format!("unexpected output: {}", stdout.trim())));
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

/// Reads what the solver printed after a mark: verdict and, if any, model.
fn answer(chunk: &str) -> Answer {
    let chunk = chunk.trim_start_matches('"').trim();
    let (verdict, rest) = chunk.split_once('\n').unwrap_or((chunk, ""));
    match verdict.trim() {
        "unsat" => Answer::Proved,
        "sat" => Answer::Refuted(values(rest)),
        _ => Answer::Unknown,
    }
}

#[derive(Debug)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

fn parse_sexp(chars: &mut std::iter::Peekable<std::str::Chars>) -> Option<Sexp> {
    while chars.next_if(|c| c.is_whitespace()).is_some() {}
    if chars.next_if_eq(&'(').is_none() {
        let mut atom = String::new();
        while let Some(c) = chars.next_if(|c| !c.is_whitespace() && *c != '(' && *c != ')') {
            atom.push(c);
        }
        return (!atom.is_empty()).then_some(Sexp::Atom(atom));
    }
    let mut items = Vec::new();
    while let Some(item) = parse_sexp(chars) {
        items.push(item);
    }
    chars.next_if_eq(&')');
    Some(Sexp::List(items))
}

fn render(value: &Sexp) -> String {
    match value {
        Sexp::Atom(atom) => atom.clone(),
        Sexp::List(items) => items.iter().map(render).collect::<Vec<_>>().join(""),
    }
}

/// `((a 5) (b (- 3)))` → `["5", "-3"]`.
fn values(text: &str) -> Vec<String> {
    let Some(Sexp::List(pairs)) = parse_sexp(&mut text.chars().peekable()) else { return Vec::new() };
    pairs
        .iter()
        .filter_map(|pair| match pair {
            Sexp::List(items) => items.last().map(render),
            Sexp::Atom(_) => None,
        })
        .collect()
}

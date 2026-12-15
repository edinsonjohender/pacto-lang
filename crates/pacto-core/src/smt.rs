//! Translation to SMT-LIB: terms, the script for a batch of queries, and reading the answers back.

use crate::ast::BinOp;
use crate::diag::Diagnostic;
use crate::ir::Term;

mod words;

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
        BinOp::BitOr => "bvor",
        BinOp::BitXor => "bvxor",
        BinOp::BitAnd => "bvand",
        BinOp::Shl => "bvshl",
        BinOp::Shr => "bvlshr",
    }
}

/// A contract term as an SMT expression: over mathematical integers, or over bit-vectors where it
/// names machine words.
pub fn term(term: &Term) -> String {
    words::typed(term).0
}

/// `num / den` to the nearest whole number, a half away from zero: the sizes are divided, half the
/// divisor added first, and the sign put back.
pub fn nearest(num: &str, den: &str) -> String {
    let size = "(div (+ (abs n!) (div (abs d!) 2)) (abs d!))";
    format!("(let ((n! {num}) (d! {den})) (ite (= (>= n! 0) (> d! 0)) {size} (- {size})))")
}

/// A constant as a machine word of so many bits.
pub fn word(value: i128, bits: u32) -> String {
    words::literal(value, bits)
}

/// "`term` is not zero", whatever it is made of.
pub fn nonzero(term: &Term) -> String {
    match words::typed(term) {
        (text, words::Kind::Word(bits)) => format!("(distinct {text} {})", words::literal(0, bits)),
        (text, _) => format!("(distinct {text} 0)"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Int,
    Bool,
    /// A machine word of so many bits.
    Bits(u32),
}

impl Sort {
    fn declared(&self) -> String {
        match self {
            Sort::Int => "Int".to_string(),
            Sort::Bool => "Bool".to_string(),
            Sort::Bits(bits) => format!("(_ BitVec {bits})"),
        }
    }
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

/// Whatever answers proof queries. The language core never starts a process: the adapter does.
pub trait Prover {
    /// One answer per query, in order. `consts` and `base` hold for every query.
    fn prove(&self, consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> Result<Vec<Answer>, Diagnostic>;
}

/// One SMT-LIB script for every query: the solver answers them in order, each after a mark.
pub fn script(consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> String {
    let mut script = PRELUDE.to_string();
    for (text, sort) in consts {
        script.push_str(&format!("(declare-const {} {})\n", name(text), sort.declared()));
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

/// Reads the solver's output for a script built by `script`. `None` if it does not answer every query.
pub fn answers(stdout: &str, expected: usize) -> Option<Vec<Answer>> {
    let found: Vec<Answer> = stdout.split(MARK).skip(1).map(answer).collect();
    (found.len() == expected).then_some(found)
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
        Sexp::Atom(atom) => number(atom),
        Sexp::List(items) => items.iter().map(render).collect::<Vec<_>>().join(""),
    }
}

/// A bit-vector as the solver prints it, `#x0c` or `#b1100`, as a number.
fn number(atom: &str) -> String {
    let parsed = match (atom.strip_prefix("#x"), atom.strip_prefix("#b")) {
        (Some(hex), _) => u128::from_str_radix(hex, 16).ok(),
        (_, Some(bits)) => u128::from_str_radix(bits, 2).ok(),
        _ => None,
    };
    parsed.map_or_else(|| atom.to_string(), |value| value.to_string())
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

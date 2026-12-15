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
/// The total of an array between two positions, by its definition.
const TOTAL: &str = "\
(define-fun-rec sum! ((a (Array Int Int)) (lo Int) (hi Int)) Int
  (ite (>= lo hi) 0 (+ (sum! a lo (- hi 1)) (select a (- hi 1)))))
";
/// What is true of any total: a value written changes it by the difference, two stretches add up,
/// and arrays that agree on a stretch have the same total over it. Each follows from the definition
/// by induction; the solver does no induction, so it is told. The tests prove the two halves of
/// each induction, the empty stretch and one position more, from the definition alone.
pub const TOTALS: &str = "\
(assert (forall ((a (Array Int Int)) (j Int) (v Int) (lo Int) (hi Int))
  (! (= (sum! (store a j v) lo hi) (+ (sum! a lo hi) (ite (and (<= lo j) (< j hi)) (- v (select a j)) 0)))
     :pattern ((sum! (store a j v) lo hi)))))
(assert (forall ((a (Array Int Int)) (lo Int) (mid Int) (hi Int))
  (! (=> (and (<= lo mid) (<= mid hi)) (= (sum! a lo hi) (+ (sum! a lo mid) (sum! a mid hi))))
     :pattern ((sum! a lo mid) (sum! a mid hi)))))
(assert (forall ((a (Array Int Int)) (b (Array Int Int)) (lo Int) (hi Int))
  (! (=> (forall ((k Int)) (! (=> (and (<= lo k) (< k hi)) (= (select a k) (select b k))) :pattern ((select a k)) :pattern ((select b k))))
         (= (sum! a lo hi) (sum! b lo hi)))
     :pattern ((sum! a lo hi) (sum! b lo hi)))))
";
/// One thing more, which needs no proof: two totals of one array from the same start to the same end
/// are one total. It is said so that the solver, which does not go looking for ends that arithmetic
/// makes equal, asks itself whether they are. It is kept for last: it makes every other question slower.
const SAME_ENDS: &str = "\
(assert (forall ((a (Array Int Int)) (lo Int) (hi Int) (to Int))
  (! (=> (= hi to) (= (sum! a lo hi) (sum! a lo to)))
     :pattern ((sum! a lo hi) (sum! a lo to)))))
";
/// One more thing true of totals, said of each array of the proof: every value it holds is of its
/// type, so a total over a stretch is between so many times the smallest value of the type and so
/// many times the largest. It is what says that adding them up does not overflow.
fn total_within(array: &str, int: crate::ast::IntType) -> String {
    let (array, low, high) = (name(array), self::int(int.min()), int.max());
    format!(
        "(assert (forall ((lo Int) (hi Int))\n  \
         (! (=> (< lo hi) (and (>= (sum! {array} lo hi) (* {low} (- hi lo))) (<= (sum! {array} lo hi) (* {high} (- hi lo)))))\n     \
         :pattern ((sum! {array} lo hi)))))\n"
    )
}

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

/// What an array holds at a position.
pub fn select(array: &str, index: &str) -> String {
    format!("(select {array} {index})")
}

/// `body` at every position `var`, or at some. The triggers say which positions the solver looks at.
pub fn quantified(all: bool, var: &str, body: &str, triggers: &[String]) -> String {
    let patterns: String = triggers.iter().map(|trigger| format!(" :pattern ({trigger})")).collect();
    let body = if patterns.is_empty() { body.to_string() } else { format!("(! {body}{patterns})") };
    format!("({} (({} Int)) {body})", if all { "forall" } else { "exists" }, name(var))
}

/// The total of `body` for `var` between two positions. `whole` is the array `body` reads at `var`,
/// if that is all it does: then it is the total of that array.
pub fn total(var: &str, from: &str, to: &str, body: &str, whole: Option<&str>) -> String {
    match whole {
        Some(array) => format!("(sum! {array} {from} {to})"),
        None => format!("(sum! (lambda (({} Int)) {body}) {from} {to})", name(var)),
    }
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
    /// What a list holds, at every position: numbers of a type, or booleans.
    Ints(crate::ast::IntType),
    Bools,
}

impl Sort {
    fn declared(&self) -> String {
        match self {
            Sort::Int => "Int".to_string(),
            Sort::Bool => "Bool".to_string(),
            Sort::Bits(bits) => format!("(_ BitVec {bits})"),
            Sort::Ints(_) => "(Array Int Int)".to_string(),
            Sort::Bools => "(Array Int Bool)".to_string(),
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

/// Whether a batch of queries adds up what a list holds: then the solver is told what is true of
/// totals, and that keeps it from finding counterexamples.
pub fn totals(base: &[String], queries: &[Query]) -> bool {
    let mut texts = base.iter().chain(queries.iter().flat_map(|query| query.assumptions.iter().chain([&query.goal])));
    texts.any(|text| text.contains("(sum! "))
}

/// How much the solver is told about totals, besides their definition. Less is faster and is the
/// only way to a counterexample; more settles what is otherwise left open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Told {
    Nothing,
    Totals,
    SameEnds,
}

impl Told {
    /// From least to most: what a prover tries in turn on what is still open.
    pub const IN_TURN: [Told; 3] = [Told::Nothing, Told::Totals, Told::SameEnds];
}

/// One SMT-LIB script for every query: the solver answers them in order, each after a mark.
pub fn script(consts: &[(String, Sort)], base: &[String], queries: &[Query]) -> String {
    script_told(consts, base, queries, Told::Totals)
}

/// The expressions directly inside a parenthesised one, after its head. Names are between bars.
fn inside(text: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut quoted, mut start) = (Vec::new(), 0usize, false, None);
    for (at, c) in text.char_indices() {
        match c {
            '|' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            _ => {}
        }
        let apart = !quoted && depth == 1 && (c.is_whitespace() || c == ')');
        match (start, apart) {
            (None, false) if depth >= 1 && at > 0 => start = Some(at),
            (Some(from), true) => {
                parts.push(&text[from..at + usize::from(c == ')' && depth == 1 && text[from..].starts_with('('))]);
                start = None;
            }
            _ => {}
        }
    }
    parts
}

/// The conditions a goal is the conjunction of, if it says something of every position of a list:
/// the solver settles each alone where it leaves them open together. Any other goal is one condition.
pub fn conjuncts(goal: &str) -> Vec<String> {
    let about_lists = ["(forall ", "(exists ", "(sum! "].iter().any(|form| goal.contains(form));
    match goal.strip_prefix("(and ").filter(|_| about_lists) {
        Some(_) => inside(goal).into_iter().skip(1).flat_map(conjuncts_of).collect(),
        None => vec![goal.to_string()],
    }
}

fn conjuncts_of(part: &str) -> Vec<String> {
    match part.starts_with("(and ") {
        true => inside(part).into_iter().skip(1).flat_map(conjuncts_of).collect(),
        false => vec![part.to_string()],
    }
}

/// The definition of a total and nothing else: for proving what the solver is otherwise told.
pub fn total_alone() -> &'static str {
    TOTAL
}

/// The script with so much said about totals. A proof found with less is a proof, and a counterexample
/// found with less is one: whatever is said is true of totals anyway.
pub fn script_told(consts: &[(String, Sort)], base: &[String], queries: &[Query], told: Told) -> String {
    let mut script = PRELUDE.to_string();
    let totals = totals(base, queries);
    if totals {
        script.push_str(TOTAL);
        script.push_str(if told >= Told::Totals { TOTALS } else { "" });
        script.push_str(if told >= Told::SameEnds { SAME_ENDS } else { "" });
    }
    for (text, sort) in consts {
        script.push_str(&format!("(declare-const {} {})\n", name(text), sort.declared()));
    }
    if totals && told >= Told::Totals {
        let within =
            consts.iter().filter_map(|(text, sort)| if let Sort::Ints(int) = sort { Some(total_within(text, *int)) } else { None });
        script.extend(within);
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

#[cfg(test)]
mod tests {
    use super::conjuncts;

    #[test]
    fn a_goal_about_every_position_is_split_into_its_conditions() {
        let goal = "(and (and (<= |i@1| |x.len|) (= a b)) (forall ((|k?| Int)) (and p q)) (= (sum! |x.0| 0 n) |t (1)|))";
        let parts = conjuncts(goal);
        assert_eq!(parts, ["(<= |i@1| |x.len|)", "(= a b)", "(forall ((|k?| Int)) (and p q))", "(= (sum! |x.0| 0 n) |t (1)|)"]);
        // Nothing about a list: asked as it is.
        assert_eq!(conjuncts("(and (>= x 0) (<= x 255))"), ["(and (>= x 0) (<= x 255))"]);
        assert_eq!(conjuncts("(and true (sum! a 0 n))"), ["true", "(sum! a 0 n)"]);
    }
}

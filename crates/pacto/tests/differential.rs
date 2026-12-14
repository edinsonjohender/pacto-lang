//! Two implementations of what a contract condition means, compared on generated cases.
//!
//! The solver reads a condition as SMT over mathematical integers (`smt::term`). The generated
//! crate evaluates the same condition at run time (`guard`). Whenever the run-time check gives an
//! answer, the solver must prove that answer. When it gives none, the check refuses.

use pacto::ast::{BinOp, UnOp};
use pacto::ir::Term;
use pacto::smt::{self, Answer, Prover, Query, Sort};
use pacto::z3::Solver;
use pacto_core::guard;
use std::process::Command;

/// xorshift: the cases are the same on every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

const INTS: [&str; 4] = ["a", "b", "c", "d"];
const BOOLS: [&str; 2] = ["p", "q"];
const ARITHMETIC: [BinOp; 5] = [BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Div, BinOp::Rem];
const COMPARISON: [BinOp; 6] = [BinOp::Eq, BinOp::Ne, BinOp::Lt, BinOp::Le, BinOp::Gt, BinOp::Ge];
const LOGICAL: [BinOp; 5] = [BinOp::And, BinOp::Or, BinOp::Implies, BinOp::Eq, BinOp::Ne];

/// What a generator may use: every operator and the extremes, or small sums that can never fail.
#[derive(Clone, Copy)]
struct Shape {
    division: bool,
    literals: &'static [u64],
}

const WILD: Shape = Shape { division: true, literals: &[0, 1, 2, 3, 7, 100, 1 << 32, u64::MAX] };
const TAME: Shape = Shape { division: false, literals: &[0, 1, 2, 3, 7] };

fn int(random: &mut Random, depth: u32, shape: Shape) -> Term {
    match random.below(if depth == 0 { 2 } else { 6 }) {
        0 => Term::Int(random.pick(shape.literals)),
        1 => Term::Var(random.pick(&INTS).to_string()),
        2 => Term::Un { op: UnOp::Neg, arg: Box::new(int(random, depth - 1, shape)) },
        _ => {
            let op = random.pick(if shape.division { &ARITHMETIC[..] } else { &ARITHMETIC[..3] });
            Term::bin(op, int(random, depth - 1, shape), int(random, depth - 1, shape))
        }
    }
}

fn truth(random: &mut Random, depth: u32, shape: Shape) -> Term {
    match random.below(if depth == 0 { 2 } else { 7 }) {
        0 => Term::Bool(random.below(2) == 0),
        1 => Term::Var(random.pick(&BOOLS).to_string()),
        2 => Term::Un { op: UnOp::Not, arg: Box::new(truth(random, depth - 1, shape)) },
        3 | 4 => Term::bin(random.pick(&COMPARISON), int(random, depth - 1, shape), int(random, depth - 1, shape)),
        _ => Term::bin(random.pick(&LOGICAL), truth(random, depth - 1, shape), truth(random, depth - 1, shape)),
    }
}

/// One condition or number, and a value for each variable: `a: u64`, `b: i64`, `c: u32`, `d: i8`.
struct Case {
    term: Term,
    boolean: bool,
    ints: [i128; 4],
    bools: [bool; 2],
}

fn case(random: &mut Random, shape: Shape, small: bool) -> Case {
    let boolean = random.below(4) != 0;
    let term = if boolean { truth(random, 4, shape) } else { int(random, 4, shape) };
    let edge = |random: &mut Random, low: i128, high: i128| match small {
        true => random.pick(&[0, 1, 2, 5, 9]),
        false => random.pick(&[0, 1, 2, 7, high / 2, high - 1, high, low, low + 1, low / 2]),
    };
    let ints = [
        edge(random, 0, u64::MAX as i128),
        edge(random, i64::MIN as i128, i64::MAX as i128),
        edge(random, 0, u32::MAX as i128),
        edge(random, i8::MIN as i128, i8::MAX as i128),
    ];
    Case { term, boolean, ints, bools: [random.below(2) == 0, random.below(2) == 0] }
}

/// A program that prints what `guard` makes of every case, one per line: a value, or `none`.
fn program(cases: &[Case]) -> String {
    let lookup = |name: &str| (name.to_string(), BOOLS.contains(&name));
    let mut text = "#![allow(warnings)]\nmod guard;\nfn show<T: std::fmt::Display>(value: Option<T>) {\n    match value {\n        Some(value) => println!(\"{value}\"),\n        None => println!(\"none\"),\n    }\n}\n".to_string();
    for (index, case) in cases.iter().enumerate() {
        let [a, b, c, d] = case.ints;
        let [p, q] = case.bools;
        text.push_str(&format!(
            "fn case{index}() {{\n    let (a, b, c, d, p, q) = ({a}_u64, {b}_i64, {c}_u32, {d}_i8, {p}, {q});\n    show({});\n}}\n",
            guard::expr(&case.term, &lookup)
        ));
    }
    let calls: String = (0..cases.len()).map(|index| format!("    case{index}();\n")).collect();
    format!("{text}fn main() {{\n{calls}}}\n")
}

/// Compiles and runs the program: what the run-time check answers for each case.
fn at_run_time(cases: &[Case], name: &str) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("pacto-differential-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("guard.rs"), guard::RUNTIME).unwrap();
    std::fs::write(dir.join("main.rs"), program(cases)).unwrap();
    let built =
        Command::new("rustc").args(["--edition", "2021", "-o"]).arg(dir.join("cases.exe")).arg(dir.join("main.rs")).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let ran = Command::new(dir.join("cases.exe")).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&ran.stdout).lines().map(str::to_string).collect()
}

/// Asks the solver to prove each answer the run-time check gave. Returns the cases it did not prove.
fn disagreements(cases: &[Case], answers: &[String]) -> Vec<String> {
    let consts: Vec<(String, Sort)> =
        INTS.iter().map(|name| (name.to_string(), Sort::Int)).chain(BOOLS.iter().map(|name| (name.to_string(), Sort::Bool))).collect();
    let decided: Vec<(&Case, &String)> = cases.iter().zip(answers).filter(|(_, answer)| *answer != "none").collect();
    let query = |(case, answer): &(&Case, &String)| {
        let ints = INTS.iter().zip(case.ints).map(|(name, value)| format!("(= {} {})", smt::name(name), smt::int(value)));
        let bools = BOOLS.iter().zip(case.bools).map(|(name, value)| format!("(= {} {value})", smt::name(name)));
        let expected = if case.boolean { answer.to_string() } else { smt::int(answer.parse().unwrap()) };
        Query { assumptions: ints.chain(bools).collect(), goal: format!("(= {} {expected})", smt::term(&case.term)), show: Vec::new() }
    };
    let queries: Vec<Query> = decided.iter().map(query).collect();
    let proved = Solver::locate().unwrap().prove(&consts, &[], &queries).unwrap();
    let wrong = decided.iter().zip(proved).filter(|(_, answer)| *answer != Answer::Proved);
    wrong.map(|((case, answer), _)| format!("{} with {:?} {:?}: guard says {answer}", case.term.text(), case.ints, case.bools)).collect()
}

fn cases(seed: u64, count: usize, shape: Shape, small: bool) -> Vec<Case> {
    let mut random = Random(seed);
    (0..count).map(|_| case(&mut random, shape, small)).collect()
}

#[test]
fn every_answer_of_the_run_time_check_is_one_the_solver_proves() {
    let cases = cases(0x9E37_79B9_7F4A_7C15, 1500, WILD, false);
    let answers = at_run_time(&cases, "wild");
    assert_eq!(answers.len(), cases.len());
    assert_eq!(disagreements(&cases, &answers), Vec::<String>::new());
    // The comparison means something only if both kinds of answer are common.
    let undecided = answers.iter().filter(|answer| *answer == "none").count();
    assert!(undecided > 100 && undecided < 1200, "{undecided} of {} cases had no answer", cases.len());
}

#[test]
fn without_division_and_with_small_values_the_run_time_check_always_answers() {
    let cases = cases(0xD1B5_4A32_D192_ED03, 800, TAME, true);
    let answers = at_run_time(&cases, "tame");
    assert!(answers.iter().all(|answer| answer != "none"));
    assert_eq!(disagreements(&cases, &answers), Vec::<String>::new());
}

/// The cases the two semantics are known to differ on: the run-time check must refuse, in every position.
#[test]
fn what_does_not_fit_in_128_bits_is_refused_and_never_accepted() {
    let parse = |text: &str| pacto::ir::parse_term(text).unwrap();
    let conditions =
        ["a * a * a > 0", "!(a * a * a > 0)", "a * a * a > 0 || true", "!(a * a * a < 0) ==> p", "b / (c - c) == 0", "!(b % (c - c) == 1)"];
    let cases: Vec<Case> = conditions
        .iter()
        .map(|text| Case { term: parse(text), boolean: true, ints: [u64::MAX as i128, 5, 9, 1], bools: [true, false] })
        .collect();
    assert_eq!(at_run_time(&cases, "edge"), vec!["none"; conditions.len()]);
    // Decided before the part that cannot be evaluated is reached: the same answer the solver gives.
    let lazy = ["q && a * a * a > 0", "p || b / (c - c) == 0", "q ==> a * a * a > 0"];
    let cases: Vec<Case> = lazy
        .iter()
        .map(|text| Case { term: parse(text), boolean: true, ints: [u64::MAX as i128, 5, 9, 1], bools: [true, false] })
        .collect();
    let answers = at_run_time(&cases, "lazy");
    assert_eq!(answers, ["false", "true", "true"]);
    assert_eq!(disagreements(&cases, &answers), Vec::<String>::new());
}

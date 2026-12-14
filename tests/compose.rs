//! Composition: an operation calls another and is verified against the callee's contract alone.

use pacto::commands::{self, Options};
use pacto::generate::{self, Request};
use pacto::ir::Module;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::session::spec_hash;
use pacto::smt::Solver;

const SHOP: &str = "module shop
op clamp_pct(raw: u64) -> (pct: u64 where value <= 100)
op discount(price: u64 where value <= 1_000_000, pct: u64 where value <= 100) -> (final_price: u64)
  ensures: final_price == price - price * pct / 100
op safe_discount(price: u64 where value <= 1_000_000, raw: u64) -> (final_price: u64)
  uses: clamp_pct, discount
  ensures: final_price <= price
op checked_sub(a: u64, b: u64) -> (r: u64)
  ensures: r == a - b
  error: Underflow when a < b
op pay_two(balance: u64, x: u64, y: u64) -> (rest: u64)
  uses: checked_sub
  requires: x <= 1_000_000 && y <= 1_000_000
  ensures: rest == balance - x - y
  error: Insufficient when balance < x + y
op split_hundred(a: u64) -> (q: u64, r: u64)
  ensures: q * 100 + r == a
  ensures: r < 100
op cents_part(a: u64) -> (c: u64)
  uses: split_hundred
  ensures: c == a % 100
";

const PAY_TWO: &str = "let after = match checked_sub(balance, x) {
    Ok(v) => v,
    Err(CheckedSubError::Underflow) => return Err(PayTwoError::Insufficient),
};
match checked_sub(after, y) {
    Ok(rest) => Ok(rest),
    Err(_) => Err(PayTwoError::Insufficient),
}";

fn shop() -> Module {
    pacto::compile(SHOP).unwrap()
}

fn run(module: &Module, name: &str, body: &str) -> Report {
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn codes(report: &Report) -> Vec<&str> {
    report.errors.iter().map(|e| e.code).collect()
}

fn check(src: &str) -> Vec<&'static str> {
    pacto::compile(src).err().unwrap_or_default().iter().map(|e| e.code).collect()
}

#[test]
fn a_caller_is_proved_from_the_contracts_of_its_callees() {
    let report = run(&shop(), "safe_discount", "let pct = clamp_pct(raw);\ndiscount(price, pct)");
    assert_eq!(report.errors, vec![]);
}

#[test]
fn a_call_must_meet_the_callee_precondition() {
    let report = run(&shop(), "safe_discount", "discount(price, raw)");
    // With the precondition unproved, nothing the callee promises can be used either.
    assert_eq!(codes(&report), vec!["E0524", "E0520"]);
    let example = report.errors[0].counterexample.as_ref().unwrap();
    assert!(example["raw"].parse::<u128>().unwrap() > 100, "{example:?}");
}

/// `clamp_pct` promises only `pct <= 100`: the caller cannot assume it returns its argument.
#[test]
fn only_the_contract_of_the_callee_is_known() {
    let module =
        pacto::compile(&SHOP.replace("ensures: final_price <= price", "ensures: raw <= 100 ==> final_price == price - price * raw / 100"))
            .unwrap();
    assert_eq!(codes(&run(&module, "safe_discount", "let pct = clamp_pct(raw);\ndiscount(price, pct)")), vec!["E0520"]);
}

#[test]
fn undeclared_dependencies_are_forbidden() {
    assert_eq!(codes(&run(&shop(), "safe_discount", "checked_sub(price, raw)")), vec!["E0412"]);
    assert_eq!(codes(&run(&shop(), "cents_part", "std::cmp::min(a, 99)")), vec!["E0412"]);
}

#[test]
fn fallible_callees_are_handled_with_match() {
    assert_eq!(run(&shop(), "pay_two", PAY_TWO).errors, vec![]);
    let ignores_second = "match checked_sub(balance, x) {\n    Ok(v) => Ok(v),\n    Err(_) => Err(PayTwoError::Insufficient),\n}";
    assert_eq!(codes(&run(&shop(), "pay_two", ignores_second)), vec!["E0523", "E0520"]);
    assert_eq!(codes(&run(&shop(), "pay_two", "Ok(checked_sub(balance, x + y))")), vec!["E0802"]);
}

#[test]
fn several_outputs_are_destructured() {
    assert_eq!(run(&shop(), "cents_part", "let (_, r) = split_hundred(a);\nr").errors, vec![]);
    assert_eq!(codes(&run(&shop(), "cents_part", "let (q, _) = split_hundred(a);\nq")), vec!["E0520"]);
    assert_eq!(codes(&run(&shop(), "cents_part", "split_hundred(a)")), vec!["E0802"]);
}

#[test]
fn dependencies_are_checked_by_the_front_end() {
    assert_eq!(check("module m\nop f(a: u64) -> (r: u64)\n uses: g\n"), vec!["E0201"]);
    assert_eq!(check("module m\nop f(a: u64) -> (r: u64)\n uses: f\n"), vec!["E0207"]);
    let cycle = "module m\nop f(a: u64) -> (r: u64)\n uses: g\nop g(a: u64) -> (r: u64)\n uses: f\n";
    assert_eq!(check(cycle), vec!["E0207", "E0207"]);
    assert_eq!(check("module m\nop g(a: u64) -> (r: u64)\nop f(a: u64) -> (r: u64)\n requires: a > 0\n uses: g\n"), vec!["E0103"]);
}

#[test]
fn changing_a_callee_contract_invalidates_the_caller() {
    let find = |module: &Module, name: &str| spec_hash(module.ops.iter().find(|op| op.name == name).unwrap());
    let before = shop();
    let after = pacto::compile(&SHOP.replace("(pct: u64 where value <= 100)", "(pct: u64 where value <= 50)")).unwrap();
    assert_ne!(find(&before, "safe_discount"), find(&after, "safe_discount"));
    assert_eq!(find(&before, "pay_two"), find(&after, "pay_two"));
}

#[test]
fn the_prompt_shows_callee_contracts_and_nothing_else() {
    let module = shop();
    let op = module.ops.iter().find(|op| op.name == "pay_two").unwrap();
    let limits = Limits::default();
    let prompt = generate::prompt(&Request { op, attempt: 1, feedback: &[], limits: &limits });
    assert!(prompt.contains("pub fn checked_sub(a: u64, b: u64) -> Result<u64, CheckedSubError>"), "{prompt}");
    assert!(prompt.contains("error: Underflow when a < b"));
    assert!(!prompt.contains("split_hundred") && !prompt.contains("clamp_pct"));
}

#[test]
fn a_module_with_calls_builds_into_one_library() {
    let dir = std::env::temp_dir().join(format!("pacto-compose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let spec = dir.join("shop.pacto");
    std::fs::write(&spec, SHOP).unwrap();
    let bodies = [
        ("clamp_pct", "raw.min(100)"),
        ("discount", "price - price * pct / 100"),
        ("safe_discount", "let pct = clamp_pct(raw);\ndiscount(price, pct)"),
        ("checked_sub", "if a < b {\n    Err(CheckedSubError::Underflow)\n} else {\n    Ok(a - b)\n}"),
        ("pay_two", PAY_TWO),
        ("split_hundred", "(a / 100, a % 100)"),
        ("cents_part", "let (_, r) = split_hundred(a);\nr"),
    ];
    for (name, body) in bodies {
        let outcome = commands::submit(&spec, name, body, "test", &Options::default());
        assert!(outcome.ok, "{name}: {}", outcome.text);
    }
    let outcome = commands::build(&spec, &Options::default());
    assert!(outcome.ok, "{}", outcome.text);
    assert!(dir.join("out/libshop.rlib").exists());
}

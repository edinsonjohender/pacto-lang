//! Fixed-scale decimals: a scale is checked on the text of a contract and gone before the proof.

use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;

const RESERVE: &str = "module reserve
type Food = u64 scale 3 where value <= 1_000_000_000.000
type Share = u32 scale 3 where value <= 1.000
entity Colony
  food: Food
  workers: u32 where value <= 10_000_000
  invariant: food <= 500_000_000.000
op spend(food: Food, cost: Food) -> (left: Food)
  ensures: left == food - cost
  error: NotEnough when food < cost
op tax(food: Food, rate: Share) -> (kept: Food, taken: Food)
  ensures: taken == truncate(food * rate, 3)
  ensures: kept + taken == food
op whole(food: Food) -> (units: u64)
  ensures: units == truncate(food, 0)
op fill(units: u64 where value <= 1_000_000) -> (food: Food)
  ensures: food == truncate(units, 3)
op ration(colony: Colony) -> (each: Food)
  requires: colony.workers > 0
  ensures: each * colony.workers <= colony.food
  ensures: colony.food - each * colony.workers < colony.workers * 0.001
";

fn run(name: &str, body: &str) -> Report {
    let module = pacto::compile(RESERVE).unwrap();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn rejected(spec: &str) -> Vec<String> {
    let errors = pacto::compile(spec).err().unwrap_or_default();
    errors.into_iter().map(|error| format!("{}: {}", error.code, error.detail)).collect()
}

#[test]
fn a_contract_with_decimals_is_a_contract_over_integers() {
    let module = pacto::compile(RESERVE).unwrap();
    let tax = module.ops.iter().find(|op| op.name == "tax").unwrap();
    // What the generator and the solver see: thousandths, and the division that `truncate` stands for.
    assert_eq!(tax.inputs[0].refinements[0].text, "food <= 1000000000000");
    assert_eq!(tax.inputs[1].refinements[0].text, "rate <= 1000");
    assert_eq!(tax.ensures[0].text, "taken == food * rate / 1000");
    let fill = module.ops.iter().find(|op| op.name == "fill").unwrap();
    assert_eq!(fill.ensures[0].text, "food == units * 1000");
}

#[test]
fn bodies_are_proved_as_before() {
    assert_eq!(run("spend", "if food < cost {\n    return Err(SpendError::NotEnough);\n}\nOk(food - cost)").errors, vec![]);
    let tax = "let taken: u64 = ((food as u128) * (rate as u128) / 1000) as u64;\n(food - taken, taken)";
    assert_eq!(run("tax", tax).errors, vec![]);
    assert_eq!(run("whole", "food / 1000").errors, vec![]);
    assert_eq!(run("fill", "units * 1000").errors, vec![]);
    assert_eq!(run("ration", "colony.food / (colony.workers as u64)").errors, vec![]);
    // Rounding the other way is a different number, and the proof says so.
    let up = "let taken: u64 = (((food as u128) * (rate as u128) + 999) / 1000) as u64;\n(food - taken, taken)";
    assert_eq!(run("tax", up).errors.iter().map(|error| error.code).collect::<Vec<_>>(), ["E0520"]);
}

#[test]
fn values_of_different_scales_do_not_mix() {
    let head = "module m\ntype Food = u64 scale 3\ntype Cents = u64 scale 2\n";
    let op = |clause: &str| rejected(&format!("{head}op f(a: Food, c: Cents, n: u64) -> (r: Food)\n  ensures: {clause}\n"));
    assert_eq!(op("r == a + c"), ["E0215: `a` has scale 3 and `c` has scale 2: bring one to the other with `truncate`"]);
    assert_eq!(op("r == a + 1.5"), ["E0215: `a` has scale 3 and `1.5` has scale 1: bring one to the other with `truncate`"]);
    assert_eq!(op("r == a * a"), ["E0215: `r` has scale 3 and `a * a` has scale 6: bring one to the other with `truncate`"]);
    assert_eq!(op("r > n"), ["E0215: `r` has scale 3 and `n` has scale 0: bring one to the other with `truncate`"]);
    assert_eq!(op("r == n / a"), ["E0215: `n` has scale 0, less than the 3 of `a`, which divides it"]);
    // What does fit: zero at any scale, a product by a whole number, a quotient that cancels the scale.
    for fine in ["r >= 0", "r == a * n", "n == a / 0.001", "r == a + truncate(c, 3)", "r == truncate(a * a, 3)", "r == a + 1.500"] {
        assert_eq!(op(fine), Vec::<String>::new(), "{fine}");
    }
}

#[test]
fn a_scale_has_to_fit_the_integer() {
    assert_eq!(rejected("module m\ntype T = u64 scale 30\n"), ["E0215: 30 decimals; a 64-bit value has room for 18"]);
    let far = rejected("module m\ntype T = u64 scale 1\nop f(a: T) -> (r: u64)\n  ensures: r == truncate(a * a * a * a * a * a * a * a * a * a * a * a * a * a * a * a * a * a * a * a * a, 0)\n");
    assert_eq!(far, ["E0215: 10^21 does not fit in 64 bits"]);
}

#[test]
fn a_point_is_a_decimal_only_between_digits() {
    // `colony.food` is still a field, and a number can still end a sentence of fields.
    let module = pacto::compile(RESERVE).unwrap();
    let ration = module.ops.iter().find(|op| op.name == "ration").unwrap();
    assert_eq!(ration.ensures[1].text, "colony.food - each * colony.workers < colony.workers * 1");
}

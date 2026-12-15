//! Wrapping operations: contracts and bodies over machine words, proved as bit-vectors.

use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;

const RNG: &str = include_str!("../../../specs/valid/48_rng.pacto");

fn run_in(spec: &str, name: &str, body: &str) -> Report {
    let module = pacto::compile(spec).unwrap();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn run(name: &str, body: &str) -> Report {
    run_in(RNG, name, body)
}

fn found(report: &Report) -> Vec<(&str, &str)> {
    report.errors.iter().map(|e| (e.code, e.detail.as_str())).collect()
}

fn rejected(src: &str) -> Vec<(&'static str, String)> {
    pacto::compile(src).err().unwrap_or_default().into_iter().map(|e| (e.code, e.detail)).collect()
}

const NEXT: &str = "let mut x: u64 = state;\nx ^= x >> 12;\nx ^= x << 25;\nx ^= x >> 27;\n(x, x.wrapping_mul(2685821657736338717))";

#[test]
fn the_generator_of_the_simulation_is_proved_as_it_is_written() {
    assert_eq!(found(&run("next", NEXT)), vec![]);
    assert_eq!(found(&run("seed", "from.wrapping_mul(11400714819323198485) | 1")), vec![]);
    assert_eq!(found(&run("below", "(((number >> 32) * (n as u64)) >> 32) as u32")), vec![]);
}

#[test]
fn a_state_that_can_become_zero_is_found_with_the_state_that_does() {
    let report = run("next", &NEXT.replace("(x, x.wrapping_mul", "(x & 1, x.wrapping_mul"));
    assert!(found(&report).contains(&("E0520", "`after != 0` does not hold")), "{report:?}");
    // The counterexample is a number, not the bits the solver prints.
    let shown = report.errors[0].counterexample.as_ref().unwrap();
    assert!(shown["state"].parse::<u64>().is_ok() && shown["after"] == "0", "{shown:?}");
}

#[test]
fn arithmetic_written_plainly_still_must_not_overflow() {
    let plain = run("next", &NEXT.replace("x.wrapping_mul(2685821657736338717)", "x * 2685821657736338717"));
    let detail = "`x * 2685821657736338717` may overflow u64; if wrapping is meant, say it with `wrapping_*`";
    assert!(found(&plain).contains(&("E0522", detail)), "{plain:?}");
    // The product of two halves fits; the product of a whole and a half does not.
    let whole = run("below", "((number * (n as u64)) >> 32) as u32");
    assert!(whole.errors.iter().any(|e| e.code == "E0522" && e.detail.starts_with("`number * (n as u64)` may overflow u64")), "{whole:?}");
}

#[test]
fn a_shift_is_by_less_than_the_width() {
    let fixed = run("below", "((number >> 64) as u32).min(n - 1)");
    assert_eq!(found(&fixed), vec![("E0802", "`number >> 64` shifts by 64 bits or more")]);
    let by_input = run("below", "((number >> n) as u32).min(n - 1)");
    assert!(found(&by_input).contains(&("E0522", "`number >> n` may shift by 64 bits or more")), "{by_input:?}");
}

#[test]
fn the_contract_wraps_at_the_width_of_what_it_names() {
    // `pick == (number >> 32) * n >> 32`: the product is at 64 bits, the width of `number`.
    let other = run("below", "(number % (n as u64)) as u32");
    assert_eq!(other.errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0520"]);
    // At 32 bits the same product wraps, and it is no longer what the contract says.
    let narrow = run("below", "(((number >> 32) as u32).wrapping_mul(n)) >> 31 >> 1");
    assert!(narrow.errors.iter().any(|e| e.code == "E0520"), "{narrow:?}");
}

#[test]
fn an_operation_over_integers_knows_what_means_the_same_on_both_sides() {
    let roll = "let (after, number) = next(state);\nlet pick = below(number, sides);\n(after, pick + 1)";
    assert_eq!(found(&run("roll", roll)), vec![]);
    // It does not know what the number is: that clause computes over words, and stays with them.
    let module = pacto::compile(RNG).unwrap();
    let seen = &module.ops.iter().find(|op| op.name == "roll").unwrap().uses;
    let texts =
        |name: &str| -> Vec<String> { seen.iter().find(|op| op.name == name).unwrap().ensures.iter().map(|c| c.text.clone()).collect() };
    assert_eq!(texts("next"), Vec::<String>::new());
    assert_eq!(texts("below"), ["pick < n"]);
    assert!(!seen.iter().any(|op| op.wrapping));
    // And it has no bits of its own.
    let mixed = run("roll", "let (after, number) = next(state);\n(after, ((number ^ 1) as u32) % sides + 1)");
    assert_eq!(found(&mixed), vec![("E0802", "`number ^ 1`: the bit operators exist only in a wrapping operation")]);
    // What the wrapping operation asks is still asked of it.
    let unchecked = run_in(&RNG.replace("sides: u32 where value >= 2 && value <= 20", "sides: u32 where value <= 20"), "roll", roll);
    assert!(unchecked.errors.iter().any(|e| e.code == "E0524"), "{unchecked:?}");
}

#[test]
fn what_a_wrapping_operation_cannot_be() {
    let codes = |src: &str| rejected(src).into_iter().map(|(code, _)| code).collect::<Vec<_>>();
    assert_eq!(codes("module m\nop f(a: u64) -> (r: u64)\n  ensures: r == a ^ 1\n"), ["E0216"]);
    assert_eq!(codes("module m\ntype Odd = u64 where value & 1 == 1\n"), ["E0216"]);
    assert_eq!(codes("module m\nwrapping op f(a: i64) -> (r: u64)\n  ensures: r == 0\n"), ["E0217"]);
    assert_eq!(codes("module m\nwrapping op f(a: u64) -> (r: u64)\n  requires: a + 1 > 2\n  ensures: r == a\n"), ["E0217"]);
    assert_eq!(codes("module m\nwrapping op f(a: u64) -> (r: u64)\n  ensures: r == a\n  error: Odd when a & 1 == 1\n"), ["E0217"]);
    assert!(codes("module m\nwrapping op f(a: u64) -> (r: u64)\n  effects: time\n  ensures: r == a\n").contains(&"E0217"));
    let calls = "module m\nop g(a: u64) -> (r: u64)\n  ensures: r == a\nwrapping op f(a: u64) -> (r: u64)\n  uses: g\n  ensures: r == a\n";
    assert_eq!(codes(calls), ["E0217"]);
    // The other way round is what `roll` does.
    let plain =
        "module m\nwrapping op f(a: u64 where value > 2, b: u64) -> (r: u64)\n  requires: a != b && !(b == 7)\n  ensures: r == (a ^ b)\n";
    assert_eq!(codes(plain), Vec::<&str>::new());
}

#[test]
fn a_constant_wider_than_a_word_is_compared_as_the_number_it_is() {
    // 300 does not fit in a byte. Compared as a byte it would be 44; it is compared as 300.
    let spec = "module m\nwrapping op keep(a: u8) -> (r: u8)\n  ensures: r < 300\n  ensures: r == (a | 1)\n";
    assert_eq!(found(&run_in(spec, "keep", "a | 1")), vec![]);
    let caller = "module m\nwrapping op keep(a: u8) -> (r: u8)\n  ensures: r < 44\n  ensures: r == (a & 43)\nop twice(a: u8) -> (r: u16)\n  uses: keep\n  ensures: r < 88\n";
    assert_eq!(found(&run_in(caller, "twice", "(keep(a) as u16) * 2")), vec![]);
}

#[test]
fn contract_and_body_agree_with_values_computed_outside() {
    // xorshift64* worked out by other means, from the seed 88172645463325252:
    // state 15045783598593865621, then 10690853292568486193 giving 11338180930335608717, and 614 below 1000.
    let pinned = RNG.replace("wrapping op seed(from: u64)", "wrapping op seed(from: u64 where value == 88172645463325252)");
    assert_eq!(found(&run_in(&pinned, "seed", "let _given = from;\n15045783598593865621")), vec![]);
    assert!(!run_in(&pinned, "seed", "let _given = from;\n15045783598593865620").accepted());
    let pinned = RNG.replace("next(state: u64 where value != 0)", "next(state: u64 where value == 15045783598593865621)");
    // The contract, against the constants: this is the translation of the contract alone.
    assert_eq!(found(&run_in(&pinned, "next", "let _given = state;\n(10690853292568486193, 11338180930335608717)")), vec![]);
    assert!(!run_in(&pinned, "next", "let _given = state;\n(10690853292568486193, 11338180930335608716)").accepted());
    assert!(!run_in(&pinned, "next", "let _given = state;\n(10690853292568486192, 11338180930335608717)").accepted());
    // The body, against the constants: the contract here only names them.
    let named = "module rng\nwrapping op next(state: u64 where value == 15045783598593865621) -> (after: u64, number: u64)\n  \
                 ensures: after == 10690853292568486193 && number == 11338180930335608717\n";
    assert_eq!(found(&run_in(named, "next", NEXT)), vec![]);
    let pinned = RNG.replace(
        "below(number: u64, n: u32 where value > 0)",
        "below(number: u64 where value == 11338180930335608717, n: u32 where value == 1000)",
    );
    assert_eq!(found(&run_in(&pinned, "below", "let _given = number;\nlet _range = n;\n614")), vec![]);
    assert!(!run_in(&pinned, "below", "let _given = number;\nlet _range = n;\n615").accepted());
}

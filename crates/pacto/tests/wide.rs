//! All 128 bits of a body's intermediates, and a quotient rounded to the nearest in a contract.

use pacto::commands::Options;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto::{assemble, init};

const FIJO: &str = include_str!("../../../docs/roadmap/spikes/hormiguero/fijo.pacto");

fn run_in(spec: &str, name: &str, body: &str) -> Report {
    let module = pacto::compile(spec).unwrap();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn fixture(op: &str) -> String {
    let dir = format!("{}/../../docs/roadmap/spikes/hormiguero/fixtures/fijo", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(format!("{dir}/{op}/1.rs")).unwrap()
}

fn found(report: &Report) -> Vec<(&str, &str)> {
    report.errors.iter().map(|e| (e.code, e.detail.as_str())).collect()
}

#[test]
fn the_fixed_point_of_the_simulation_is_proved_with_its_own_integers() {
    for op in ["por", "parte_de", "cantidad"] {
        let report = run_in(FIJO, op, &fixture(op));
        assert!(report.errors.is_empty(), "{op}: {report:?}");
    }
    // No bound was added for the proof: the three of `por` and of `cantidad` are any `u64`.
    let module = pacto::compile(FIJO).unwrap();
    for op in module.ops.iter().filter(|op| op.name != "parte_de") {
        assert!(op.inputs.iter().all(|var| var.refinements.is_empty()) && op.requires.is_empty(), "{}", op.name);
    }
}

#[test]
fn two_full_words_multiply_in_128_bits_and_not_one_more() {
    let spec = "module m\n\nop wide(a: u64, b: u64) -> (r: bool)\n  ensures: r == (a * b > 18446744073709551615)\n";
    // (2^64-1)^2 is below 2^128: the product of any two `u64` fits.
    let report = run_in(spec, "wide", "(a as u128) * (b as u128) > u64::MAX as u128");
    assert!(report.errors.is_empty(), "{report:?}");
    // One more does not, and the values that show it are the largest ones.
    let report = run_in(spec, "wide", "(a as u128) * (b as u128) + (a as u128) + (b as u128) + 1 > u64::MAX as u128");
    assert_eq!(report.errors[0].code, "E0522", "{report:?}");
    let shown = report.errors[0].counterexample.as_ref().unwrap();
    assert_eq!((shown["a"].as_str(), shown["b"].as_str()), ("2^64-1", "2^64-1"));
    // The largest value by its name, and as a constant no signed type holds.
    let spec = "module m\n\nop top(a: u64) -> (r: bool)\n  ensures: r == (a == 18446744073709551615)\n";
    let by_name = "u128::MAX - (a as u128) == 340282366920938463444927863358058659840";
    assert!(run_in(spec, "top", by_name).errors.is_empty());
    let off = "u128::MAX - (a as u128) == 340282366920938463444927863358058659841";
    assert_eq!(run_in(spec, "top", off).errors[0].code, "E0520");
    // In 64 bits the same product is refused, as before.
    assert_eq!(found(&run_in(FIJO, "por", "a * b / c"))[0], ("E0522", "`a * b` may overflow u64"));
}

#[test]
fn a_rounded_quotient_is_to_the_nearest_and_a_half_goes_away_from_zero() {
    // Values worked out by hand: the contract accepts exactly those, with the inputs pinned.
    let cases = [(7, 2, 4), (-7, 2, -4), (-7, -2, 4), (5, -2, -3), (1, 3, 0), (-1, 3, 0), (2, 3, 1), (-2, 3, -1), (0, -5, 0), (9, 3, 3)];
    for (a, b, q) in cases {
        let spec = format!(
            "module m\n\nop near(a: i64 where value == {}, b: i64 where value == {}) -> (q: i64)\n  ensures: q == round(a / b)\n",
            if a < 0 { format!("0 - {}", -a) } else { a.to_string() },
            if b < 0 { format!("0 - {}", -b) } else { b.to_string() }
        );
        let body = |value: i64| format!("let _given = (a, b);\n{value}").replace("(a, b)", "a + b");
        assert!(run_in(&spec, "near", &body(q)).errors.is_empty(), "{a} / {b} is {q}");
        assert_eq!(run_in(&spec, "near", &body(q + 1)).errors[0].code, "E0520", "{a} / {b} is not {}", q + 1);
        assert_eq!(run_in(&spec, "near", &body(q - 1)).errors[0].code, "E0520", "{a} / {b} is not {}", q - 1);
    }
}

#[test]
fn rounding_is_what_the_body_has_to_do() {
    // Dropping the remainder is not rounding.
    let dropped = "if c == 0 {\n    return 0;\n}\n(((a as u128) * (b as u128)) / c as u128).min(u64::MAX as u128) as u64";
    let report = run_in(FIJO, "por", dropped);
    assert_eq!(found(&report)[0].0, "E0520", "{report:?}");
    // Without saturating, three factors overflow even 128 bits.
    let plain = "let wide: u128 = cuantas as u128 * tasa as u128 * dias as u128;\n((wide + 500000) / 1000000).min(u64::MAX as u128) as u64";
    let report = run_in(FIJO, "cantidad", plain);
    assert_eq!(found(&report)[0], ("E0522", "`cuantas as u128 * tasa as u128 * dias as u128` may overflow u128"));
    // A contract that divides by what may be zero is refused before any body.
    let module = pacto::compile("module m\n\nop q(a: u64, b: u64) -> (r: u64)\n  ensures: r == round(a / b)\n").unwrap();
    let errors = pacto::verify::check_spec(&module.ops[0], &Solver::locate().unwrap());
    assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["E0502"]);
}

#[test]
fn a_scale_is_reached_by_rounding_as_by_truncating() {
    let spec = "module m\n\ntype Food = u64 scale 3\ntype Rate = u64 scale 2\n\nop share(food: Food where value <= 1000.000, rate: Rate where value <= 1.00) -> (near: Food, down: Food)\n  ensures: near == round(food * rate, 3)\n  ensures: down == truncate(food * rate, 3)\n";
    let module = pacto::compile(spec).unwrap();
    let texts: Vec<&str> = module.ops[0].ensures.iter().map(|clause| clause.text.as_str()).collect();
    assert_eq!(texts, ["near == round(food * rate / 100)", "down == food * rate / 100"]);
    let body = "let wide: u64 = food * rate;\n((wide + 50) / 100, wide / 100)";
    assert!(run_in(spec, "share", body).errors.is_empty());
    assert_eq!(run_in(spec, "share", "let wide: u64 = food * rate;\n(wide / 100, wide / 100)").errors[0].code, "E0520");
    let wrong: Vec<String> =
        pacto::compile(&spec.replace("round(food * rate, 3)", "round(food)")).unwrap_err().into_iter().map(|e| e.detail).collect();
    assert!(wrong[0].contains("`round` takes a division"), "{wrong:?}");
    let words = "module m\n\nwrapping op w(a: u64, b: u64 where value != 0) -> (r: u64)\n  ensures: r == round(a / b)\n";
    assert!(pacto::compile(words).unwrap_err().iter().any(|e| e.code == "E0217"));
}

const SHOP: &str = "module shop

op split(total: u64, among: u64) -> (each: u64)
  requires: among > 0
  requires: round(total / among) <= 1000
  ensures: each == round(total / among)
";

const MAIN: &str = "use store::shop;

fn main() {
    println!(\"{:?}\", shop::split(7, 2));
    println!(\"{:?}\", shop::split(2001, 2).is_err());
    println!(\"{:?}\", shop::split(2000, 2));
    println!(\"{:?}\", shop::split(5, 0).is_err());
}
";

#[test]
fn a_project_rounds_at_run_time_as_the_proof_does() {
    let dir = std::env::temp_dir().join(format!("pacto-wide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("store")).ok);
    std::fs::remove_file(dir.join("contracts/payments.pacto")).unwrap();
    std::fs::write(dir.join("contracts/shop.pacto"), SHOP).unwrap();
    std::fs::create_dir_all(dir.join("fx/shop/split")).unwrap();
    std::fs::write(dir.join("fx/shop/split/1.rs"), "(((total as u128) + (among as u128) / 2) / (among as u128)) as u64\n").unwrap();
    std::fs::write(dir.join("shell/src/main.rs"), MAIN).unwrap();
    let built = assemble::build(&dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    let run = std::process::Command::new("cargo").args(["run", "-q", "-p", "store-shell"]).current_dir(&dir).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout).lines().collect::<Vec<_>>(), ["Ok(4)", "true", "Ok(1000)", "true"]);
    let _ = std::fs::remove_dir_all(&dir);
}

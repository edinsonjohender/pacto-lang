//! Lists: a length and what is held, every position at once, and contracts that say things of every position.

use pacto::commands::Options;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::smt::{self, Answer};
use pacto::z3::Solver;
use pacto::{assemble, init};

const BROOD: &str = include_str!("../../../specs/valid/49_brood.pacto");

fn run_in(spec: &str, name: &str, body: &str) -> Report {
    let module = pacto::compile(spec).unwrap();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn fixture(path: &str) -> String {
    std::fs::read_to_string(format!("{}/../../fixtures/49_brood/{path}.rs", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn found(report: &Report) -> Vec<(&str, &str)> {
    report.errors.iter().map(|e| (e.code, e.detail.as_str())).collect()
}

fn rejected(src: &str) -> Vec<String> {
    pacto::compile(src).unwrap_err().into_iter().map(|e| format!("{} {}", e.code, e.detail)).collect()
}

#[test]
fn a_list_is_a_length_and_the_variables_of_every_position() {
    let module = pacto::compile(BROOD).unwrap();
    let op = module.ops.iter().find(|op| op.name == "how_many").unwrap();
    // What it holds is one variable per plain value, whatever the size: every position at once.
    let names: Vec<&str> = op.inputs.iter().map(|var| var.name.as_str()).collect();
    assert_eq!(names, ["brood.len", "brood.0.age", "brood.0.count"]);
    assert!(op.inputs[1].many() && !op.inputs[0].many());
    assert_eq!(op.inputs[0].refinements[0].text, "len(brood) <= 16");
    assert_eq!(op.ensures[0].text, "total == sum(i in 0 .. len(brood): brood[i].count)");
    assert_eq!(pacto::rustgen::signature(op), "pub fn how_many(brood: Brood) -> u64");
    let records = pacto::rustgen::records(op);
    assert!(records.contains("pub struct Brood {\n    items: [Option<Batch>; 16],\n    len: usize,\n}"), "{records}");
    assert!(records.contains("pub struct Batch {\n    pub age: u64,\n    pub count: u32,\n}"), "{records}");
    // What the type of a value says holds where the list reaches, and is said once to the generator.
    let spec = BROOD.replace("count: u32", "count: u32 where value <= 1000");
    let module = pacto::compile(&spec).unwrap();
    let op = module.ops.iter().find(|op| op.name == "how_many").unwrap();
    assert_eq!(op.inputs[2].refinements[0].text, "all(at in 0 .. len(brood): brood[at].count <= 1000)");
    let lines = pacto::rustgen::contract(op);
    assert_eq!(lines[1], "where: all(at in 0 .. len(brood): brood[at].count <= 1000)");
    assert_eq!(lines.len(), 3);
}

#[test]
fn the_brood_of_the_simulation_is_proved() {
    for path in ["how_many/1", "add/2", "grow/1", "ripe/2", "leave/2", "mature/1"] {
        let name = path.split('/').next().unwrap();
        let report = run_in(BROOD, name, &fixture(path));
        assert!(report.errors.is_empty(), "{path}: {report:?}");
    }
}

#[test]
fn a_position_read_or_written_has_to_exist() {
    // The length is asked after the position is read.
    let report = run_in(BROOD, "ripe", &fixture("ripe/1"));
    assert_eq!(found(&report), [("E0522", "`brood [n]` may be past the end of the list")]);
    // The contract of `add` says there is room; without it, there may be none.
    let spec = BROOD.replace("  requires: len(brood) < 16\n", "");
    let report = run_in(&spec, "add", &fixture("add/2"));
    assert_eq!(found(&report)[0], ("E0522", "`after . push (Batch { age : 0 , count : new })` may not fit: the list holds at most 16"));
    // A counterexample shows of a list only what it holds, and of that the first positions.
    let shown = report.errors[0].counterexample.as_ref().unwrap();
    assert_eq!(shown["brood.len"], "16");
    assert!(shown.contains_key("brood.7.count") && !shown.contains_key("brood.8.count"), "{shown:?}");
    let report = run_in(BROOD, "add", &fixture("add/1"));
    let shown = report.errors[0].counterexample.as_ref().unwrap();
    let held: usize = shown["brood.len"].parse().unwrap();
    assert!(!shown.contains_key(&format!("brood.{held}.count")), "{shown:?}");
}

#[test]
fn a_loop_says_what_holds_of_the_positions_it_has_visited() {
    let counted = fixture("how_many/1");
    // One position too few is in the total the invariant speaks of.
    let report = run_in(BROOD, "how_many", &counted.replace("sum(k in 0 .. i:", "sum(k in 1 .. i:"));
    assert_eq!(report.errors[0].code, "E0526", "{report:?}");
    // Nothing said of the total: the loop ends and nothing is known.
    let report = run_in(BROOD, "how_many", &counted.replace(" && total == sum(k in 0 .. i: brood[k].count)", ""));
    assert!(found(&report).contains(&("E0520", "`total == sum(i in 0 .. len(brood): brood[i].count)` does not hold")), "{report:?}");
    // Changing a list in place: the positions not yet visited have to be said to be as they were.
    let grown = fixture("grow/1");
    let silent: String = grown.lines().filter(|line| !line.contains("all(k in i .. len(brood)")).map(|line| format!("{line}\n")).collect();
    let report = run_in(BROOD, "grow", &silent);
    assert_eq!(report.errors[0].code, "E0526", "{report:?}");
    // An annotation that names a list that is not there is refused before any proof.
    let report = run_in(BROOD, "how_many", &counted.replace("brood[k].count", "nest[k].count"));
    assert_eq!(report.errors[0].code, "E0802", "{report:?}");
}

#[test]
fn nobody_is_lost_when_batches_leave() {
    // The batches that leave are counted from the wrong end of the list.
    let wrong = fixture("leave/2").replace("gone += brood[i].count as u64;", "gone += brood[brood.len() - 1 - i].count as u64;");
    let report = run_in(BROOD, "leave", &wrong);
    assert!(report.errors.iter().any(|e| e.code == "E0526"), "{report:?}");
    // `mature` knows its three steps by their contracts alone. Without the first, nobody is lost and nobody is older.
    let report =
        run_in(BROOD, "mature", "let _still = days;\nlet n = ripe(brood, lasts);\nlet (after, grown) = leave(brood, n);\n(after, grown)");
    assert_eq!(found(&report), [("E0520", "`all(i in 0 .. len(after): after[i].age >= days)` does not hold")]);
    // Leaving with one batch too many: someone grows up who was not ripe, and the first left may be ripe.
    let report =
        run_in(BROOD, "mature", "let _all = lasts;\nlet older = grow(brood, days);\nlet (after, grown) = leave(older, 0);\n(after, grown)");
    assert_eq!(found(&report), [("E0520", "`len(after) > 0 ==> after[0].age < lasts` does not hold")]);
}

#[test]
fn a_position_past_the_length_reads_as_nothing() {
    let spec =
        "module m\n\ntype Marks = list of u8 max 4\n\nop past(marks: Marks) -> (r: u8)\n  ensures: r == marks[len(marks)] + marks[9]\n";
    let errors = rejected(spec);
    assert!(errors[0].starts_with("E0218 `marks` holds at most 4 values"), "{errors:?}");
    let spec = spec.replace(" + marks[9]", "");
    let report = run_in(&spec, "past", "let _given = marks;\n0");
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(run_in(&spec, "past", "let _given = marks;\n1").errors[0].code, "E0520");
    // The body cannot read there at all.
    assert_eq!(run_in(&spec, "past", "marks[marks.len()]").errors[0].code, "E0522");
}

#[test]
fn the_largest_list_is_proved_as_the_smallest_is() {
    let spec = BROOD.replace("max 16", "max 1024").replace("len(brood) < 16", "len(brood) < 1024");
    for path in ["how_many/1", "add/2", "grow/1", "ripe/2", "leave/2", "mature/1"] {
        let report = run_in(&spec, path.split('/').next().unwrap(), &fixture(path));
        assert!(report.errors.is_empty(), "{path}: {report:?}");
    }
    // A wrong body is still shown wrong, with values.
    let report = run_in(&spec, "add", &fixture("add/1"));
    assert_eq!(report.errors[0].code, "E0520", "{report:?}");
    assert!(report.errors[0].counterexample.is_some());
}

/// A solver that gives up on every condition that is an equality of totals.
struct GivesUp(Solver);

impl smt::Prover for GivesUp {
    fn prove(
        &self,
        consts: &[(String, smt::Sort)],
        base: &[String],
        queries: &[smt::Query],
    ) -> Result<Vec<Answer>, pacto::diag::Diagnostic> {
        let answers = self.0.prove(consts, base, queries)?;
        let given_up = |(query, answer): (&smt::Query, Answer)| if query.goal.starts_with("(= (sum! ") { Answer::Unknown } else { answer };
        Ok(queries.iter().zip(answers).map(given_up).collect())
    }
}

/// "Did not conclude" names the condition left open, in the words of the invariant.
#[test]
fn what_the_solver_left_open_is_named() {
    let module = pacto::compile(BROOD).unwrap();
    let op = module.ops.iter().find(|op| op.name == "leave").unwrap();
    let report = judge(op, &fixture("leave/2"), &GivesUp(Solver::locate().unwrap()), &Limits::default());
    let open: Vec<&str> = report.errors.iter().filter(|e| e.code == "E0530").map(|e| e.detail.as_str()).collect();
    let left = "; left open: `sum(k in 0 .. len(after): after[k].count) == sum(k in first .. i: brood[k].count)`; the other 4 proved";
    assert_eq!(open.len(), 2, "{report:?}");
    assert!(open.iter().all(|detail| detail.ends_with(left)), "{open:?}");
}

/// The same operation with every list a thousand times longer than the language allows today.
fn stretched(op: &pacto::ir::Operation, most: u32) -> pacto::ir::Operation {
    use pacto::ir::Term;
    let mut op = op.clone();
    for var in op.inputs.iter_mut().chain(&mut op.outputs) {
        let Some(part) = var.part.as_mut().filter(|part| part.positions > 0) else { continue };
        part.positions = most;
        if part.field == "len" {
            var.refinements[0].term = Term::bin(pacto::ast::BinOp::Le, Term::Len(part.slot.clone()), Term::Int(u64::from(most)));
        }
    }
    op.uses = op.uses.iter().map(|used| stretched(used, most)).collect();
    op
}

#[test]
fn the_proof_does_not_depend_on_the_size() {
    // The limit of the language is what the Rust of a list can hold, not what can be proved: here
    // the same contracts are proved of lists of up to a million, which the checker would refuse.
    let module = pacto::compile(&BROOD.replace("  requires: len(brood) < 16\n", "  requires: len(brood) < 1000000\n")).unwrap();
    let solver = Solver::locate().unwrap();
    for path in ["how_many/1", "add/2", "grow/1", "ripe/2", "leave/2", "mature/1"] {
        let name = path.split('/').next().unwrap();
        let op = stretched(module.ops.iter().find(|op| op.name == name).unwrap(), 1_000_000);
        let report = judge(&op, &fixture(path), &solver, &Limits::default());
        let proof: Vec<_> = report.errors.iter().filter(|e| e.code.starts_with("E05")).collect();
        assert!(proof.is_empty(), "{path}: {proof:?}");
    }
}

/// What the solver is told about totals, each proved from the definition: for no position, and for
/// one position more given that it holds up to there. That is an induction, done here and not by the solver.
#[test]
fn what_the_solver_is_told_about_totals_is_true() {
    let ints = |names: &str| names.split(' ').map(|name| format!("(declare-const {name} Int)\n")).collect::<String>();
    let head =
        format!("{}(declare-const a (Array Int Int))\n(declare-const b (Array Int Int))\n{}", smt::total_alone(), ints("j v lo mid hi"));
    let written =
        |hi: &str| format!("(= (sum! (store a j v) lo {hi}) (+ (sum! a lo {hi}) (ite (and (<= lo j) (< j {hi})) (- v (select a j)) 0)))");
    let split = |hi: &str| format!("(= (sum! a lo {hi}) (+ (sum! a lo mid) (sum! a mid {hi})))");
    let agree = "(forall ((k Int)) (=> (and (<= lo k) (< k hi)) (= (select a k) (select b k))))";
    let same = |hi: &str| format!("(= (sum! a lo {hi}) (sum! b lo {hi}))");
    let typed = "(forall ((k Int)) (and (>= (select a k) (- 128)) (<= (select a k) 4294967295)))";
    let within = |hi: &str| format!("(and (>= (sum! a lo {hi}) (* (- 128) (- {hi} lo))) (<= (sum! a lo {hi}) (* 4294967295 (- {hi} lo))))");
    // (what is known, what follows): the empty stretch, then one position more.
    let steps = [
        ("(<= hi lo)".to_string(), written("hi")),
        (format!("(and (> hi lo) {})", written("(- hi 1)")), written("hi")),
        ("(and (<= lo mid) (= hi mid))".to_string(), split("hi")),
        (format!("(and (<= lo mid) (> hi mid) {})", split("(- hi 1)")), split("hi")),
        ("(<= hi lo)".to_string(), same("hi")),
        (format!("(and (> hi lo) {agree} {})", same("(- hi 1)")), same("hi")),
        (format!("(and (= hi (+ lo 1)) {typed})"), within("hi")),
        (format!("(and (> hi (+ lo 1)) {typed} {})", within("(- hi 1)")), within("hi")),
    ];
    let mut script = head;
    for (known, follows) in &steps {
        script.push_str(&format!("(push)\n(assert {known})\n(assert (not {follows}))\n(echo \"@@\")\n(check-sat)\n(pop)\n"));
    }
    let answers = Solver::locate().unwrap().run(script, 10_000, steps.len()).unwrap();
    assert_eq!(answers, vec![Answer::Proved; steps.len()]);
}

#[test]
fn what_a_list_cannot_be() {
    let head = "module m\n\nentity Batch\n  age: u64\n\ntype Brood = list of Batch max 8\n\n";
    let with = |rest: &str| rejected(&format!("{head}{rest}"));
    assert!(with("type Wide = list of u8 max 1025\n")[0].contains("between 1 and 1024"));
    assert!(with("type Deep = list of Brood max 2\n")[0].contains("a list of lists"));
    assert!(with("entity Nest\n  brood: Brood\n")[0].contains("not a field"));
    assert!(with("extern op load(k: u64) -> (b: Brood)\n  effects: storage(read)\n")[0].contains("not a field, and not in an `extern`"));
    assert!(with("wrapping op mix(b: Brood) -> (r: u64)\n  ensures: r == 0\n").iter().any(|e| e.contains("E0218")));
    assert!(with("op same(a: Brood, b: Brood) -> (r: bool)\n  ensures: r == (a == b)\n")[0].contains("position by position"));
    assert!(
        with("op free(b: Brood, n: u64) -> (r: bool)\n  ensures: r == all(i in 0 .. n: n > 0)\n")[0].contains("the position of nothing")
    );
    assert!(with("op field(b: Brood) -> (r: u64)\n  ensures: r == b[0].weight\n")[0].contains("has no field `weight`"));
}

const HERD: &str = "module herd

entity Batch
  age: u64
  count: u32 where value <= 1000000

type Brood = list of Batch max 16
type Marks = list of u8 where value <= 100 max 8

op how_many(brood: Brood) -> (total: u64)
  ensures: total == sum(i in 0 .. len(brood): brood[i].count)

op best(marks: Marks) -> (top: u8)
  requires: len(marks) > 0
  requires: any(i in 0 .. len(marks): marks[i] >= 50)
  ensures: all(i in 0 .. len(marks): marks[i] <= top)
";

const BEST: &str = "let mut top: u8 = marks[0];
let mut i: usize = 1;
/// invariant: i >= 1 && i <= len(marks) && all(k in 0 .. i: marks[k] <= top)
/// decreases: len(marks) - i
while i < marks.len() {
    if marks[i] > top {
        top = marks[i];
    }
    i += 1;
}
top
";

const MAIN: &str = "use farm::herd::{self, Batch, Brood, Marks};

fn marks(values: &[u8]) -> Marks {
    let mut marks = Marks::new();
    for value in values {
        marks.push(*value);
    }
    marks
}

fn main() {
    let mut brood = Brood::new();
    brood.push(Batch::new(3, 10).expect(\"valid\"));
    brood.push(Batch::new(1, 5).expect(\"valid\"));
    println!(\"{:?}\", herd::how_many(brood));
    println!(\"{:?}\", herd::best(marks(&[70, 90, 20])));
    // A value the type of the list does not allow, an empty list, and a `requires` over every position.
    println!(\"{:?}\", herd::best(marks(&[70, 250])).is_err());
    println!(\"{:?}\", herd::best(marks(&[])).is_err());
    println!(\"{:?}\", herd::best(marks(&[10, 49])).is_err());
}
";

#[test]
fn a_project_checks_at_run_time_the_lists_it_is_handed() {
    let dir = std::env::temp_dir().join(format!("pacto-lists-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("farm")).ok);
    std::fs::remove_file(dir.join("contracts/payments.pacto")).unwrap();
    std::fs::write(dir.join("contracts/herd.pacto"), HERD).unwrap();
    std::fs::create_dir_all(dir.join("fx/herd/how_many")).unwrap();
    std::fs::create_dir_all(dir.join("fx/herd/best")).unwrap();
    std::fs::write(dir.join("fx/herd/how_many/1.rs"), fixture("how_many/1")).unwrap();
    std::fs::write(dir.join("fx/herd/best/1.rs"), BEST).unwrap();
    std::fs::write(dir.join("shell/src/main.rs"), MAIN).unwrap();
    let built = assemble::build(&dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    let run = std::process::Command::new("cargo").args(["run", "-q", "-p", "farm-shell"]).current_dir(&dir).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout).lines().collect::<Vec<_>>(), ["Ok(15)", "Ok(90)", "true", "true", "true"]);
    let _ = std::fs::remove_dir_all(&dir);
}

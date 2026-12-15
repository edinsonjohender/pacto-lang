//! An entity held inside another: its fields are variables of the outer one, at any depth.

use pacto::commands::Options;
use pacto::judge::{judge, Report};
use pacto::limits::Limits;
use pacto::z3::Solver;
use pacto::{assemble, init};

const COLONY: &str = include_str!("../../../specs/valid/47_colony.pacto");

fn run_in(spec: &str, name: &str, body: &str) -> Report {
    let module = pacto::compile(spec).unwrap();
    let op = module.ops.iter().find(|op| op.name == name).unwrap();
    judge(op, body, &Solver::locate().unwrap(), &Limits::default())
}

fn run(name: &str, body: &str) -> Report {
    run_in(COLONY, name, body)
}

fn codes(report: &Report) -> Vec<&str> {
    report.errors.iter().map(|e| e.code).collect()
}

#[test]
fn the_fields_of_the_entity_inside_are_variables_of_the_one_outside() {
    let module = pacto::compile(COLONY).unwrap();
    let tick = module.ops.iter().find(|op| op.name == "tick").unwrap();
    let names: Vec<&str> = tick.inputs.iter().map(|var| var.name.as_str()).collect();
    assert_eq!(names, ["ant.age", "ant.carrying", "ant.task.kind", "ant.task.left", "seconds"]);
    // The invariant of the task is on the first variable of the task, over the names it has here.
    let texts: Vec<&str> = tick.inputs[2].refinements.iter().map(|clause| clause.text.as_str()).collect();
    assert_eq!(texts, ["ant.task.kind <= 3", "ant.task.kind == 0 ==> ant.task.left == 0"]);
    assert_eq!(tick.inputs[2].refinements[1].id, "colony.tick.ant.task.invariant.0");
    assert_eq!(pacto::rustgen::signature(tick), "pub fn tick(ant: Ant, seconds: u32) -> Ant");
    let records = pacto::rustgen::records(tick);
    assert!(records.contains("pub struct Ant {\n    pub age: u32,\n    pub carrying: bool,\n    pub task: Task,\n}"), "{records}");
    assert!(records.contains("pub struct Task {\n    pub kind: u8,\n    pub left: u32,\n}"), "{records}");
}

#[test]
fn a_field_of_the_entity_inside_is_assigned_alone_or_with_the_rest() {
    let by_field = "let mut after = ant;\nafter.age = ant.age + 1;\nif ant.task.left > seconds {\n    after.task.left = ant.task.left - seconds;\n} else {\n    after.task = Task { kind: 0, left: 0 };\n    after.carrying = false;\n}\nafter";
    assert_eq!(codes(&run("tick", by_field)), Vec::<&str>::new());
    // The task runs out and its kind is left as it was: the contract says idle, and so does the task's own invariant.
    let stale = by_field.replace("after.task = Task { kind: 0, left: 0 };", "after.task.left = 0;");
    let report = run("tick", &stale);
    assert!(codes(&report).contains(&"E0520"), "{report:?}");
    let shown = report.errors[0].counterexample.as_ref().map(|found| format!("{found:?}")).unwrap_or_default();
    assert!(shown.contains("ant.task.kind"), "{shown}");
}

#[test]
fn the_invariant_of_the_entity_inside_has_to_be_proved_too() {
    // An idle ant carries nothing, by its invariant: the body may rely on it and keep the field.
    let kept = "if ant.task.kind != 0 {\n    return Err(AssignError::Busy);\n}\nOk(Ant { task: Task { kind, left: length }, ..ant })";
    assert_eq!(codes(&run("assign", kept)), Vec::<&str>::new());
    // Nothing in the guarantees of `assign` forbids this, but a task of kind 0 has nothing left.
    let spec = COLONY.replace("kind: u8 where value >= 1 && value <= 3, length", "kind: u8 where value <= 3, length");
    let body = "if ant.task.kind != 0 {\n    return Err(AssignError::Busy);\n}\nOk(Ant { task: Task { kind, left: length }, carrying: kind == 2 && ant.carrying, ..ant })";
    assert_eq!(codes(&run("assign", body)), Vec::<&str>::new());
    let report = run_in(&spec, "assign", body);
    assert_eq!(codes(&report), ["E0520"]);
    assert!(report.errors[0].detail.contains("after.task.kind == 0 ==> after.task.left == 0"), "{report:?}");
}

#[test]
fn the_entity_inside_is_passed_to_an_operation_and_taken_back() {
    let body = "let task = shorten(ant.task, seconds);\nAnt { age: ant.age + 1, carrying: ant.carrying && task.kind == 2, task }";
    assert_eq!(codes(&run("step", body)), Vec::<&str>::new());
    // The ant keeps carrying whatever became of its task: its own invariant is no longer proved.
    let careless = "let task = shorten(ant.task, seconds);\nAnt { age: ant.age + 1, task, ..ant }";
    assert!(codes(&run("step", careless)).contains(&"E0520"));
}

const TASKS: &str = "module tasks

entity Task
  kind: u8 where value <= 3
  left: u32 where value <= 86_400
  invariant: kind == 0 ==> left == 0
";

const ANTS: &str = "module ants

entity Ant
  age: u32 where value <= 10_000
  carrying: bool
  task: tasks.Task
  invariant: carrying ==> task.kind == 2

op assign(ant: Ant, kind: u8 where value >= 1 && value <= 3, length: u32 where value <= 86_400) -> (after: Ant)
  ensures: after.task.kind == kind && after.task.left == length
  ensures: after.age == ant.age
  error: InsufficientBalance when ant.task.kind != 0
";

const ASSIGN: &str = "if ant.task.kind != 0 {
    return Err(AssignError::InsufficientBalance);
}
Ok(Ant { task: tasks::Task { kind, left: length }, carrying: kind == 2 && ant.carrying, ..ant })
";

const MAIN: &str = "use colony::ants::{self, Ant};
use colony::tasks::Task;

fn main() {
    let idle = Task::new(0, 0).expect(\"valid\");
    println!(\"{:?}\", Task::new(0, 5).is_none());
    // The outer entity checks its own invariant over the fields of the one inside.
    println!(\"{:?}\", Ant::new(3, true, idle).is_none());
    let ant = Ant::new(3, false, idle).expect(\"valid\");
    println!(\"{:?}\", ants::assign(ant, 2, 60).map(|after| (after.task().kind(), after.task().left())));
    println!(\"{:?}\", ants::assign(ant, 0, 60).is_err());
}
";

#[test]
fn a_project_builds_an_entity_that_holds_one_of_another_module() {
    let dir = std::env::temp_dir().join(format!("pacto-nested-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(init::init(&dir, Some("colony")).ok);
    std::fs::remove_file(dir.join("contracts/payments.pacto")).unwrap();
    std::fs::write(dir.join("contracts/shared/tasks.pacto"), TASKS).unwrap();
    std::fs::write(dir.join("contracts/ants.pacto"), ANTS).unwrap();
    std::fs::create_dir_all(dir.join("fx/ants/assign")).unwrap();
    std::fs::write(dir.join("fx/ants/assign/1.rs"), ASSIGN).unwrap();
    std::fs::write(dir.join("shell/src/main.rs"), MAIN).unwrap();
    let built = assemble::build(&dir, &Options { fixtures: Some(dir.join("fx")), ..Options::default() });
    assert!(built.ok, "{}", built.text);
    let run = std::process::Command::new("cargo").args(["run", "-q", "-p", "colony-shell"]).current_dir(&dir).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout).lines().collect::<Vec<_>>(), ["true", "true", "Ok((2, 60))", "true"]);
    let _ = std::fs::remove_dir_all(&dir);
}

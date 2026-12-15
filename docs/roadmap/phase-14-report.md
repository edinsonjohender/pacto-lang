# Phase 14 report: an entity inside another

An entity's field could be an integer or a boolean. It can now be another entity, of the same module or of another, to any depth.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

```
entity Task
  kind: u8 where value <= 3
  left: u32 where value <= 86_400
  invariant: kind == 0 ==> left == 0

entity Ant
  age: u32 where value <= 10_000
  carrying: bool
  task: Task
  invariant: carrying ==> task.kind == 2

op tick(ant: Ant, seconds: u32 where value <= 86_400) -> (after: Ant)
  requires: ant.age < 10_000
  ensures: after.age == ant.age + 1
  ensures: ant.task.left <= seconds ==> after.task.left == 0 && after.task.kind == 0
```

- Still flattening: `ant.task.kind` is one variable of the proof, like `ant.age`. `World::leaves` walks an entity to its plain fields; the checker, the IR and the scale pass all use it.
- The IR records, for each variable, the entities passed through to reach it (`Part.within`). That is what lets the Rust side be a record inside a record: `pub struct Ant { pub age: u32, pub carrying: bool, pub task: Task }`.
- The invariants of the entity inside are assumed and demanded with the outer one, over the names they have there (`ant.task.kind == 0 ==> ant.task.left == 0`).
- In a body: `ant.task` is a record (passed to an operation, bound with `let`, assigned whole), `after.task.left = 0` assigns one field, and a literal takes a record for a field: `Ant { task: Task { kind: 0, left: 0 }, ..ant }`.
- In a project the generated struct takes the inner entity by value: `Ant::new(age, carrying, task: tasks::Task)`. The inner value was checked when it was built; the outer constructor checks its own conditions, which may read the inner fields.
- An entity that holds itself, directly or through others, is `E0214`.

The checker (`check.rs`) and the IR (`ir.rs`) were at their 400-line limit; the entity code of each moved to its own file (`check/entities.rs`, `ir/entities.rs`).

## How it was verified

**[verified]** `cargo test --workspace`: 204 passed, 0 failed (199 before; 5 new in `crates/pacto/tests/nested.rs`). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` clean; `pacto-core` builds for `wasm32-unknown-unknown`.

**[verified]** No golden file of an existing specification changed: the nine new files under `tests/golden` are all for `47_colony`. The IR of the 46 earlier specifications is byte-for-byte the same (`within` is not written when empty).

**[verified]** New specification `specs/valid/47_colony.pacto`, four operations, with fixtures. Benchmark over fixtures: 71 operations, 71 accepted, first-attempt rate 0.48, mean attempts 1.52.

**[verified]** What the tests establish:

- The variables of `tick` are `ant.age, ant.carrying, ant.task.kind, ant.task.left, seconds`; the task's invariant has id `colony.tick.ant.task.invariant.0`.
- A body that lets the task run out and leaves its kind is refuted, with a counterexample that names `ant.task.kind`.
- The invariant of the entity inside has to be proved for an output: with `kind` allowed to be 0, `Task { kind, left: length }` is refused with "`after.task.kind == 0 ==> after.task.left == 0` does not hold".
- `shorten(ant.task, seconds)` passes the inner record to an operation on tasks and puts the result back.
- A project with the task in one module and the ant in another builds, and its hand-written shell runs: `Task::new(0, 5)` is `None`, `Ant::new(3, true, idle)` is `None` (the outer invariant over the inner field), and a proved operation returns `Ok((2, 60))` through the getters.

**[verified]** By hand, not in a test: a project where a `store` holds an entity with an entity inside, and an atomic operation loads, changes and saves it, builds (`built nest: 4 operations in 10 files under impl/`) and its generated crate compiles.

**[verified]** Mutation: 361 mutants, 282 refuted by the solver, 53 rejected before it, 26 accepted (25 before). The one new survivor swaps two assignments that do not depend on each other. The first version of the new specification left three more: two came from a guarantee about `carrying` that was always false under the invariant, one from a guarantee that only bounded it. Both contracts were tightened, and those mutants are now refuted. **[opinion]** This is the mutation run doing its job on a contract I wrote myself.

**[verified]** Real models, the four operations of `47_colony`, Claude Haiku and Claude Sonnet through `claude -p`: 4 of 4 accepted on the first attempt with each. One run each.

## The simulation

The route asks for `Hormiga` with its task as a contract. **[verified]** It is written and its bodies accepted, in `docs/roadmap/spikes/hormiguero/hormiga.pacto`: `Hormiga` holds a `Tarea`, with four invariants across the two (it carries food or rubbish, never both; only a forager carries food; only a cleaner carries rubbish), quantities at scale 9 and waits at scale 3, and three operations (`entregar`, `recoger`, `cambiar`), 16, 14 and 12 obligations.

What it covers is the part of the real struct that is numbers and choices. Position, heading and distance walked are floating point, and `casa`, `destino` and `presa` are optional values; none of that is in the contract.

As in phase 12, nothing was moved into the copy of the simulation: it was being edited from elsewhere while this stage ran. I only read it.

## Limits

- No optional fields and no lists of entities. `Option<IdCaja>` has no counterpart; a colony as a list of ants is the next piece.
- An enumeration is still a small integer with a comment (`clase: u8 where value <= 3`).
- `where` and `secret` cannot be put on a field that is an entity.
- The outer constructor re-evaluates the conditions of the inner entity, which already hold. Harmless and redundant.
- A body that names the wrong record type is caught by rustc, not by the proof, as before.
- `scale` written on a field (`busca: u32 scale 3`) is a syntax error with a poor message ("expected `:`, found `3`"). I hit it writing the spike.

## Decisions: pros and cons

**Flatten, and remember the shape.** Pro: the solver sees what it saw; every existing proof script is unchanged. Con: an entity used at depth costs one variable per plain field wherever the outer one appears, and the shape lives in a side list that two generators (`rustgen`, `surface`) have to read the same way; both go through one function, `ir::members`.

**The inner invariant travels with the outer entity.** Pro: nothing to state twice; `recoger` in the spike keeps `basura` untouched and the proof knows it is false from the cleaner-only invariant. Con: every operation on the outer entity proves the inner invariant again for its output.

**No self-reference.** Pro: flattening terminates. Con: no trees or linked values; **[opinion]** those belong with collections, not here.

## How others do it

No source was read for this stage. **[not verified]** from memory: Dafny datatypes and Verus structs nest freely and the solver gets them as algebraic datatypes with field selectors; flattening to scalars is what bounded model checkers such as CBMC do to structs before bit-blasting.

## What only an AI changes here

**[opinion]** The generated bodies built the nested record in the way the prompt's record listing suggests, whole literals in each branch, where my own fixtures assigned fields one by one. Both are accepted. The verifier has to accept every style a model may pick, which is why record expressions, field assignment and whole-record assignment all had to work at depth before this could be called done.

## State

- Commit: local on `roadmap`, not pushed.
- 47 valid specifications, 16 invalid ones, 71 operations with fixtures, 204 tests.
- No new error code and no new word.

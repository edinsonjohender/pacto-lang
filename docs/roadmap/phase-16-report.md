# Phase 16 report: small lists

**Superseded in part by phase 18.** The unrolled encoding described here, one variable per position, is gone: a list is now an array in the proof. The language, the contracts and the Rust of a list are as described.

`type Brood = list of Batch max 16` is a list of up to 16 batches. Contracts read it with `len`, a position, and four bounded forms (`all`, `any`, `sum`, `count`); bodies loop over it. The brood of the ant simulation, which was pairs in a vector, is now a contract with proved bodies.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

```
entity Batch
  age: u64
  count: u32

type Brood = list of Batch max 16

op how_many(brood: Brood) -> (total: u64)
  ensures: total == sum(i in 0 .. len(brood): brood[i].count)

op leave(brood: Brood, n: u64) -> (after: Brood, gone: u64)
  requires: n <= len(brood)
  ensures: len(after) == len(brood) - n
  ensures: all(i in 0 .. len(after): after[i].age == brood[i + n].age && after[i].count == brood[i + n].count)
  ensures: gone == sum(i in 0 .. n: brood[i].count)
  ensures: sum(i in 0 .. len(after): after[i].count) == sum(i in n .. len(brood): brood[i].count)

op mature(brood: Brood, days: u64, lasts: u64) -> (after: Brood, grown: u64)
  uses: grow, ripe, leave
  ensures: sum(i in 0 .. len(after): after[i].count) + grown == sum(i in 0 .. len(brood): brood[i].count)
```

How it is built, following step A of `design-hormiguero-pieces.md` section 3:

- **Unrolled.** A parameter that is a list is a length and one variable for each plain value at each position (`brood.len`, `brood.3.age`). Everything a contract says of a list unfolds into a formula over those (`ir/lists.rs`, `expand`): no quantifier, no array, no recursion. The rest of the pipeline sees variables it already knew: calls, records, `if`, the two-run check of secrets, all unchanged.
- **`sum` and `count` as running totals.** `sum(i in a .. b: e)` is the total up to `b` less the total up to `a`. See "What failed" for why.
- **A position past the length** reads as zero or false in a contract. In a body, every read and write at a position carries a proof that it is below the length, and every `push` a proof that there is room (`E0522`).
- **In a body** (`body/lists.rs`): `Name::new()`, `.len()`, `x[i]` and `x[i].field` to read and to write, `.push(value)`. A write at a position that is not a constant writes every position under "if this is the one". A loop that pushes or writes forgets the whole list, and the invariant says what is known of it.
- **In Rust**: a generated type with a fixed number of places (`[Option<T>; N]` and a length), `Copy`, no allocation.
- **At the surface of a project**: the type is exported, and what a contract asks of a list handed in from outside is evaluated at run time by small loops (`guard::all`, `guard::sum`, ...), not by an unrolled expression.
- **Refused** (`E0218`): more than 64 positions, a list of lists, a list as a field or in a store, in an `extern`, `wrapping` or `atomic` operation, two lists compared with `==`, a bounded form that reads no list at its position.

## How it was verified

**[verified]** `cargo test --workspace`: 222 passed, 0 failed (213 before; 9 new in `crates/pacto/tests/lists.rs`). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` clean; `pacto-core` builds for `wasm32-unknown-unknown`. No golden file of the 48 earlier specifications changed.

**[verified]** The six operations of `specs/valid/49_brood.pacto` at 16 positions:

```
accepted: brood.how_many (7 obligations proved in 49 ms)
accepted: brood.add (24 obligations proved in 87 ms)
accepted: brood.grow (11 obligations proved in 83 ms)
accepted: brood.ripe (8 obligations proved in 21 ms)
accepted: brood.leave (17 obligations proved in 965 ms)
accepted: brood.mature (8 obligations proved in 373 ms)
```

**[verified] What it costs, by size.** The same contracts and bodies with only `max` changed. One run each on this machine; times vary by tens of percent between runs.

| Operation | What it needs | 8 | 16 | 32 | 64 |
| --- | --- | --- | --- | --- | --- |
| `how_many` | a sum, in a loop | 21 ms | 49 ms | 60 ms | 302 ms |
| `ripe` | a condition on each position | 16 ms | 21 ms | 27 ms | 42 ms |
| `grow` | every position rewritten in place | 44 ms | 83 ms | 244 ms | 937 ms |
| `add` | one write at a position that is not a constant, and two sums | 55 ms | 87 ms | 353 ms | 3450 ms |
| `leave` | a copy shifted by `n`: `after[i]` is `brood[i + n]` | 104 ms | 965 ms | 7779 ms | no answer in 10 s |
| `mature` | no loop: three calls, and the shifted copy of `leave` read through its contract | 62 ms | 373 ms | 9245 ms | no answer in 10 s |

The line is not the size. It is whether a position read depends on two numbers. `brood[i + n]` for each of N values of `i` is N choices among N positions.

**[verified]** Refusals, each with the body that causes it:

```
`brood [n]` may be past the end of the list                    (`while brood[n].age >= lasts && n < brood.len()`)
`after . push (Batch { age : 0 , count : new })` may not fit: the list holds at most 16     (without `requires: len(brood) < 16`)
E0526 loop invariant not preserved                             (invariant sums from 1; a list changed in place with nothing said of the positions not yet visited)
`total == sum(i in 0 .. len(brood): brood[i].count)` does not hold     (invariant says nothing of the total)
`all(i in 0 .. len(after): after[i].age >= days)` does not hold        (`mature` without its first step)
`len(after) > 0 ==> after[0].age < lasts` does not hold                (`mature` that lets nobody leave)
```

A counterexample shows of a list only the positions it holds.

**[verified] A project.** A generated crate with a list of entities and a list of `u8 where value <= 100` is built, and a shell calls it: `how_many` of two batches is `Ok(15)`; `best` of `[70, 90, 20]` is `Ok(90)`; `[70, 250]` (a value the type forbids), `[]` (`requires: len(marks) > 0`) and `[10, 49]` (`requires: any(...: marks[i] >= 50)`) are each rejected before proved code runs.

**[verified]** Mutation: 453 mutants (384 before), 343 refuted by the solver, 77 rejected before it, 33 accepted. The 7 new accepted ones swap `let` lines that do not depend on each other. The first run had 10: three of them changed when `add` starts a new batch and with what age, and the contract did not say. It does now.

**[verified]** Real models, the six operations, Claude Haiku and Claude Sonnet through `claude -p`: 6 of 6 accepted on the first attempt with each. One run each. Both wrote `leave` as two loops with the shifted invariant, including the equality of the two sums.

## What failed on the way

- **[verified] The first encoding of `sum`.** One term per position, each guarded by "is this position in range", did not prove the loop of `how_many` at 64 positions (`the solver did not conclude`, 10 s). As the difference of two running totals it takes 0.3 s. Adding one position to a total is then one more term; with guards it was 64 conditions that all change meaning when the bound moves.
- **[verified] My own contracts.** `mature` did not mention `days`, so a body that never aged anybody was accepted, and I had written a test asserting that it should be. `add` did not say when a new batch starts. `grow` did not say what a saturated age is, so `mature` could not prove its batches were older. Mutation testing found the second; the other two I found reading a test that passed and should not have.
- **[verified] 64 for the brood.** The specification started at 64 and is at 16: `leave` has no answer at 64.

## The simulation

**[verified]** `docs/roadmap/spikes/hormiguero/cria.pacto` is the brood with the names of the simulation: `cuantas` and `meter` are the functions of the same name in `crates/sim/src/lib.rs`, and `madurar` is `madurar` in three steps (`crecer`, `listas`, `salir`). All six bodies are accepted. 16 is the number of batches the simulation spreads a population over (`REPARTO`); nothing there bounds how many batches a long game makes, so a migration needs either that bound stated or `meter` merging when full.

Not done: `criar` itself. It reads and writes the whole colony (food, workers, rules, three broods) and its arithmetic is decimals times rates. It is now writable, piece by piece, with what stages 2 to 6 added; it was not written.

Nothing was moved into the copy of the simulation, for the reason given in the phase 12 report.

## Limits

- At most 64 positions, and in practice 16 to 32 for anything that copies with a shift.
- A list is a parameter or a result only: not a field of an entity, not in a store. The colony cannot hold its brood yet; the brood is passed beside it.
- No `pop`, `remove`, `insert`, no iterators, no `for`. Removal is a new list built by `push`.
- The generator must write the invariant of every loop, including "the rest is as it was" for a list changed in place, and the conditions of the type for a list being built. Nothing is inferred.
- A scale (`scale 3`) is not followed into what a list holds: a position fits any scale.
- A call that returns a list and another value cannot be the last expression of a body; it is bound with `let (a, b) = ...` first. This limit is older than lists.
- The golden files of this one specification are 2.3 MB, most of it the unrolled proof scripts.
- Kani is not asked: its harness skips operations with records, and a list is one.

## Decisions: pros and cons

**Unrolled, not arrays with quantifiers.** Pro: nothing the solver has to guess; no triggers, no lemmas; a counterexample is plain values. Con: cost grows with the size, quadratically for shifted reads, and the size is capped by the language.

**A position past the length is zero, not an error, in a contract.** Pro: contracts stay total, and the run-time check can evaluate them. Con: `brood[len(brood)].count == 0` is a true sentence somebody may write by mistake.

**The size in the type.** Pro: it is what makes unrolling possible, and `push` on a full list is a proof obligation instead of a panic. Con: 16 has to be chosen by the person who writes the contract, and a wrong choice is a `requires` every caller must meet.

**Invariants written by the generator, none inferred.** Pro: no heuristic. Con: an invariant for a list is three or four lines, and a forgotten "the rest is as it was" gives a counterexample, not a hint.

## How others do it

- Dafny's sequences are immutable values with quantified specifications [R66]. Verus asks the programmer for triggers because the solver cannot expand a `forall` on its own [R61]. Z3 with quantifiers "is no longer a decision procedure" [R64].
- SPARK's bounded formal containers "do not use dynamic allocation" [R67]: the closest to this. None of the three unrolls.
- **[not verified]** Bounded model checkers (CBMC, and Kani on top of it) unroll loops and arrays to a bound, which is the same trade: no page was read for this.

## What only an AI changes here

**[opinion]** The price of this design is that every loop needs an invariant written out in full, over every position. A person would not accept that for a loop that adds numbers. Both models wrote them correctly on the first attempt, shifted sums included, from one paragraph of rules. The part that a person did badly here was the other one: saying what the operation is for. Three of six contracts were too weak when first written.

## What step 7 would need

**[opinion]** The ants are thousands, not sixteen. Unrolling does not reach them, and the measurements above say where it stops. Step B of the design (arrays, quantified invariants, a fixed set of proved lemmas for `sum` after a write) is still research. A cheaper step first: reads at a position that is not a constant could go through an array symbol for lists that are inputs, which would make the shifted copy linear. I did not try it.

## State

- Commit: local on `roadmap`, not pushed.
- 49 valid specifications, 19 invalid ones, 81 operations with fixtures, 222 tests.
- New code: `E0218`. New words, all contextual: `list`, `of`, `max`, `len`, `in`, `all`, `any`, `sum`, `count`.

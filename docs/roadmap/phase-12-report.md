# Phase 12 report: decimals

First piece of the route in `design-hormiguero-pieces.md`. A type can now say that it counts tenths, thousandths or million-millionths of a unit, and a contract can be written with decimal numbers. Nothing was added to the proof.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

```
type Food = u64 scale 3 where value <= 1_000_000_000.000
type Share = u32 scale 3 where value <= 1.000

op tax(food: Food, rate: Share) -> (kept: Food, taken: Food)
  ensures: taken == truncate(food * rate, 3)
  ensures: kept + taken == food
```

- `scale N` on a `type` (0 to 18). Decimal literals: `1.250` has scale 3.
- A pass that runs before the checker (`scale.rs`, 222 lines) and does two things. It checks scales: `+`, `-`, `%` and comparisons need equal scales, `*` adds them, `/` subtracts them, zero fits any, and `truncate(x, N)` is the only way to change one. Then it rewrites the file into integers: `1.250` becomes 1250, `truncate(food * rate, 3)` becomes `food * rate / 1000`.
- After that pass the checker, the IR, the prompt, the solver and the generated Rust are what they were. The IR has no notion of scale.

**[verified]** What the generator receives for `tax`:

```
where: food <= 1000000000000
where: rate <= 1000
ensures: taken == food * rate / 1000
ensures: kept + taken == food

pub fn tax(food: u64, rate: u32) -> (u64, u64)
```

## How it was verified

**[verified]** `cargo test --workspace`: 196 passed, 0 failed (191 before; 5 new in `crates/pacto/tests/decimals.rs`). `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` clean; `pacto-core` builds for `wasm32-unknown-unknown`. One new golden (`diagnostics/e0215_scale.txt`); none changed.

**[verified]** Errors, as printed:

```
error[E0215]: scales differ
  → `food` has scale 3 and `food * rate` has scale 6: bring one to the other with `truncate`
  → `a` has scale 3 and `1.5` has scale 1: bring one to the other with `truncate`
  → `n` has scale 0, less than the 3 of `a`, which divides it
  → 30 decimals; a 64-bit value has room for 18
```

**[verified]** Bodies are proved as before: five accepted in the test, and a `tax` that rounds up instead of down is refuted (`E0520`).

**[verified]** Real model, Claude Haiku through `claude -p`, seven operations over three modules with scales 3, 9 and 12: 7 accepted, 7 on the first attempt. One run. The model never sees a scale, only integers; **[opinion]** that is why there was nothing to get wrong.

**[verified]** One existing test had to change: `frontend.rs` called the parser and the checker directly, which skips the new pass. It now goes through `pacto_core::compile`, as the golden tests already did.

## The simulation

The route asks that each stage move part of `hormiguero`. For this one: the reserve (`gastar`, `devolver`, `reserva`) and `Reglas::revisar`.

**[verified]** The contracts are written and their bodies accepted, in `docs/roadmap/spikes/hormiguero/` (`reserva.pacto`, `reglas.pacto`, four operations, with the scales the simulation's own `fijo.rs` uses: 10^-9 for quantities, 10^-12 for days).

**[verified]** The verifier found something on the way. The first body for `devolver` was the simulation's own line, `comida + cantidad * NANO`:

```
error[E0522]: possible runtime failure
  → `comida + cantidad * 1_000_000_000` may overflow u64
  → counterexample: cantidad = 446744074, comida = 17999999999709551616
```

The ceiling of the reserve (1.8 * 10^10 units at 10^-9) sits just under 2^64, so a refund near the ceiling wraps. The accepted body adds in 128 bits and stops at the ceiling.

**Not done, and why.** The contracts were not moved into the copy at `pacto-projects/hormiguero`, and the conversion of `sim` from floating point was not done by this session. While this stage was in progress that copy was being edited by someone else: `crates/sim/src/fijo.rs` appeared and `lib.rs` changed between two of my readings, minutes apart, with the conversion to fixed point half applied. Two sessions editing one file tree is how work gets lost, so I left it alone. Whether the game behaves the same after that conversion is therefore **[not verified]** here: I measured nothing.

For the record: before noticing, I had run `cargo test -p sim` in the copy (60 passed, against the files as they were at that moment), and created an empty git repository and one temporary file there, both of which I removed. No source file of the copy was changed by me.

## Limits

- `scale` exists on `type` only. A parameter cannot say `u64 scale 3` inline, and an entity field gets a scale only through a type.
- `truncate` rounds toward zero. The simulation's fixed point rounds to nearest (`razon` adds half the divisor). A contract can say that with plain arithmetic, `(a * b + c / 2) / c`, but there is no `round` form, and for signed values "nearest" needs a rule for ties and for negatives that was not designed.
- Scales are powers of ten. Hours in sixtieths or bytes in 1024ths are whole numbers with a comment, as before.
- Stores and atomic operations are not visited by the pass: an expression there has no scale checked.
- A product of two variables is nonlinear arithmetic, with or without a scale. Nothing here makes it easier to prove.
- `exp` and `sqrt` are still outside.
- `check.rs` is at 395 lines and `ir.rs` at 397 of 400.

## Decisions: pros and cons

**A pass that rewrites, instead of a type the checker knows.** Pro: 222 lines in one file, and every later stage untouched, including golden files and the prompt. Con: the IR cannot tell a caller which values are scaled, so a generated shell boundary cannot print `1.250` for 1250; and a function that calls the checker without the pass would accept a file with mismatched scales (the checker refuses a decimal literal it meets, but a mismatch between two variables leaves no trace). `compile` and the project loader are the only entries, and both run the pass.

**No implicit rounding.** Pro: every division by a power of ten is in the contract's text, and that is where GNATprove stops for Ada's fixed-point types too: it refuses a product whose result is "not in the “perfect result set”" [R68]. Con: `truncate(food * rate, 3)` is longer than `food * rate`.

**Zero fits every scale; other whole numbers do not.** Pro: `value > 0` reads the same on every type. Con: `value <= 1000` on a scaled type is an error and has to be `1000.000`, which is the point, and is annoying exactly once per type.

**The generator sees integers.** Pro: nothing new to explain, and 7 of 7 on the first attempt. Con: a counterexample for a contract about food prints `food = 1250`, not `1.250`.

## How others do it

- Ada has fixed-point types in the language and GNATprove proves them except where the result is not exact or floating point is involved [R68] (**[not verified]** that everything outside its list of five exceptions is proved; the list is quoted in `references.md`).
- Dafny and Verus have no fixed-point type; one writes integers (**[not verified]**, from memory).
- **[opinion]** What is particular here is that the scale never reaches the verifier at all. That is possible because contract arithmetic is over mathematical integers: a rescaling is an ordinary division, with nothing to model.

## Future

- Rounding to nearest as a form of its own, once its behaviour on ties and negatives is chosen.
- The scale in the IR, for shell boundaries and for counterexamples that print decimals.
- Scales in stores and atomic operations.
- Moving the four contracts into the simulation, when its conversion to fixed point is finished by whoever is doing it.

## What only an AI changes here

**[opinion]** For a person, a decimal type is a convenience at the point of writing code. Here the code is written by a model that is handed integers, so the type does nothing for the writer; its whole value is on the other side, for the person reading and writing contracts, who can no longer subtract millionths from thousandths without the tool saying so.

## State

- Commit: local on `roadmap`, not pushed.
- 46 valid specifications, 16 invalid ones, 196 tests.
- New code: `E0215`. New words, both contextual: `scale`, `truncate`.

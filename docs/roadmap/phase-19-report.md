# Phase 19 report: a step for the solver, and each open question asked alone

Three small things after phase 18, all about a right body that the solver does not conclude on: `E0530` names what was left open; a body can state an intermediate fact with `/// assert:`; and the queries left open after the first turn are each asked in a process of their own, which made the third turn of phase 18 unnecessary.

Marks: **[verified]** I ran it; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

- **`E0530` names the conditions left open** (commit `3a0fecf`): when a goal was asked one condition at a time, the message ends with the ones that got no answer, in the words of the contract, and how many of the others were proved. Only when the contract has as many conditions joined by `&&` as were asked.
- **`/// assert: <condition>`** above a `let`, a `while`, an `if`, a `return` or a final name or tuple: one more obligation (`E0528`, with a counterexample when it does not follow), then a fact known from there on. Contract syntax, the same as invariants.
- **Each open query alone.** After the first turn (nothing told, 1 s, one process), every query still open goes to its own Z3 process with the lemmas, four at a time.
- **The third turn is gone**, and with it the fifth lemma ("same ends, same total").
- `PACTO_SMT=<file>` now also writes every script of the run as `<file>.0`, `<file>.1`, and so on.

## What was measured

**[verified]** The case the assertion was built for: `leave` as Haiku wrote it, with the list at 1024, took 14 s in phase 18 and needed the third turn. With `/// assert: n_us + j == len(brood)` before the result it still took 14 s. The scripts of the run showed why: in the second turn the query was the fourth of four and got `unknown` after 10 s; the same query alone, same lemmas, `unsat` in 106 ms. All four alone: 67, 293, 184 and 106 ms.

**[verified]** After asking each alone, without any assertion: that `leave` at 1024 in 4.3 s (was 14.2 s); no query of any example reaches a third turn, so it was removed. The wrong `leave/1` at 1024 is refused in 12 s (was 22 s). The other times of phase 18 did not move (`add` 1.4 s, `how_many` 1.05 s, `leave/2` 3.1 s, `mature` 1.05 s at 1024).

**[verified]** With the assertion, that `leave` at 1024: 3.6 s against 4.3 s. That is the whole measured benefit of `assert` so far.

**[verified]** Where Rust takes the doc comment, by running rustc on each: above `let`, `while`, `return`, and a final `total` or `(after, gone)`: accepted. Above `i = i + 0;` and a final `total + 0`: `error[E0658]: attributes on expressions are experimental`. Pacto refuses those itself with `E0802` and says where to write it.

**[verified]** Tests: `asserts.rs` (3: proved and counted as one more obligation; refused with values; refused where Rust does not take it), `what_the_solver_left_open_is_named` in `lists.rs`. Suite, clippy, fmt, wasm: see State.

## What others do

Dafny: "assert" statements and lemma calls are how a person leads the verifier when it "cannot prove it directly" [R77]. Verus: `assert(..)` and `assert(..) by { .. }`, with triggers chosen by the person [R78]. **[opinion]** Pacto's form is the weakest of these, a bare fact with no proof block, because a model has no way to see inside the solver either; the message of `E0530` is what tells it which fact to try.

## Honest state of `assert`

**[opinion]** It is sound and cheap, and it is what every comparable tool has. It has not yet rescued a proof here: the case that motivated it was the solver's own state, fixed elsewhere. It is in the prompt as a last resort, in two sentences. If the next runs with real models never use it, the sentences should go and the feature can stay unadvertised.

**[not verified]** No model has been run with the new prompt.

## Limits

- An assertion above an assignment or a call is refused; the body has to put it above the `let` before or after.
- A process per open query: four Z3 at once. A wrong body with many open questions pays about 10 s per four.
- `E0530` still says nothing more for a guarantee that is one condition.

## State

- **[verified]** `cargo test --workspace`: 236 passed, 0 failed (233 before). fmt and clippy clean, the core builds for wasm. Fixtures: 81 of 81, first-attempt rate 0.49, mean attempts 1.51. The golden files that changed are the 82 prompts, by the two sentences about `assert`.
- Local commits, not pushed.
- New error code: `E0528`.

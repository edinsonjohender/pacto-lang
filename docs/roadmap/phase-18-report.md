# Phase 18 report: lists as arrays, at any size

**Changed by phase 19:** the third turn and the fifth lemma described here are gone; the queries left open are asked each in a process of its own, and a question left open costs about 11 s.

A list is no longer one variable per position. In the proof it is a length and one SMT array per plain value it holds; `all` and `any` are quantified formulas; `sum` and `count` are a recursive total with a few lemmas the solver is told. The six operations of the brood example, including the two that had no answer at 64 positions, are proved in the same time at 16, at 1024 and at a million. The price is that a question about every position is not always settled, and this report says where.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## Why

Phase 16 unrolled a list into N variables. It proved everything it was asked at 16 and paid for it with size: a shifted copy (`after[i] == brood[i + n]`) took 1 s at 16, 8 s at 32 and had no answer at 64, because a read at a position that is not a constant became a case for every position. The limit of the language was 64.

## What others do, read before building

- **Boogie** handles its maps "by default with the SMT theory of arrays", with axioms as an option [R75].
- **Dafny** does not use arrays for sequences: `type Seq;` with axioms, each with a trigger, such as the one for an appended element [R76]. Its arrays are reads of a heap map [R76].
- **Verus** specifies `Seq` by lemmas with `#[trigger]`, says "Triggers are the way you program the instantiations of the `forall` expressions", and rejects a trigger that "potentially leads to an infinite *matching loop*" [R78].
- **Z3** "contains a decision procedure for the basic theory of arrays"; with quantifiers, "the pattern-based instantiation method is quite effective, even though it is inherently incomplete" [R79].
- **Sums.** Dafny's own tutorial, on a count over a sequence: "This is true, but Dafny cannot prove it directly", and "Recursive functions like this are prone to requiring lemmas" [R77]. Verus: fuel 1 by default and induction as a recursive proof [R78].

**[opinion]** So arrays for reads and writes are standard, quantifiers with triggers are standard, and the part nobody has for free is sums: every tool leaves the lemma to the person. Pacto has no person writing proofs, so the lemmas have to be fixed in the verifier.

## Measured before building

A spike outside Pacto (`gen.py`, Z3 5.1.0, 60 s limit): the same obligation in three encodings. S is one variable per position, U is arrays with every form still unrolled, Q is arrays with quantifiers.

**[verified]** "A push keeps the shifted copy":

| | 16 | 64 | 1024 | 4096 | 1 000 000 |
|---|---|---|---|---|---|
| S | 672 ms | no answer | | | |
| U | 86 ms | 116 ms | 4.2 s | no answer | |
| Q | | | | 78 ms | 58 ms |

**[verified]** Sums, at a million, Q: one step of a summing loop 55 ms with the definition alone; "a push keeps the sum" and "two stretches add up" no answer in 60 s with the definition alone, 74 ms and 54 ms with the lemmas. `mature` written by hand from the contracts of `grow`, `ripe` and `leave`: its four guarantees in 65 to 404 ms.

**[verified]** The same with wrong bodies: two of three got a counterexample in 0.1 s; the third, with the lemmas present, `unknown` after the whole time limit.

## What was done

- **The model.** A parameter that is a list is `x.len` and one variable per plain value held, `x.0.age`, of sort `(Array Int Int)` or `(Array Int Bool)`: 3 variables for the brood, where there were 33. `x[i]` in a body is `(select a i)` and a write is `(store a i v)`; `push` writes at the length. `Brood::new()` is a constant array.
- **`all`, `any`.** One `forall` or `exists` over the position, with the reads at exactly that position as triggers. What a type says of a value held (`where`, invariants) is an `all` over the positions below the length.
- **`sum`, `count`.** `sum!`, a recursive function over an array. A sum of a field as it is, `sum(i in a .. b: x[i].count)`, is the total of that array between the ends that fall inside the list; any other body is the total of a `lambda`.
- **What the solver is told** (`smt::TOTALS`): a write changes a total by the difference; two stretches add up; arrays that agree on a stretch have the same total; and, for each array, a total is between so many times the smallest value of its type and so many times the largest. A fifth, "same ends, same total", is kept apart.
- **Asking in turns** (`z3.rs`): a batch that adds up a list is asked with nothing told and 1 s, then what is left open with the lemmas, then with the fifth.
- **One condition at a time**: a goal that is a conjunction and speaks of every position is one query per condition.
- **Counterexamples** show the first 8 positions of a list, and of those the ones below its length.
- **The limit** went from 64 to 1024.

Not changed: the language, the checker's rules, the Rust of a list, the prompt, the run-time checks.

## How it was verified

**[verified]** `cargo test --workspace`: 231 passed, 0 failed (228 before). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` clean; `pacto-core` builds for `wasm32-unknown-unknown`. Fixtures: 81 of 81 accepted, first-attempt rate 0.49, mean attempts 1.51, as before. Mutation: the list of survivors did not change.

**[verified]** Golden files: only `49_brood` changed. Its IR went from about 11 100 lines to 3 024, and its six proof scripts are 95 to 305 lines each.

**[verified]** `pacto verify`, time the solver took, the brood fixtures. The old column is phase 16.

| | unrolled, 16 | unrolled, 64 | arrays, 16 | arrays, 1024 |
|---|---|---|---|---|
| `how_many` | 49 ms | 302 ms | 29 ms | 1062 ms |
| `add` | 87 ms | 3450 ms | 187 ms | 1463 ms |
| `grow` | 83 ms | 937 ms | 26 ms | 26 ms |
| `ripe` | 21 ms | 42 ms | 15 ms | 17 ms |
| `leave` | 965 ms | no answer | 1220 ms | 3108 ms |
| `mature` | 373 ms | no answer | 1076 ms | 1070 ms |

Where a time is about a second, one obligation needed the lemmas and waited for the first turn to give up. That is why `mature` is slower at 16 than it was.

**[verified]** At a million: `the_proof_does_not_depend_on_the_size` takes the six operations, sets every list to a million in the IR (the checker refuses more than 1024) and proves them. Before the turns were added I measured them at a million through `pacto verify` with the limit lifted by hand: `how_many` 1065 ms, `add` 1456, `grow` 27, `ripe` 17, `leave` 3159, `mature` 1052.

**[verified]** The lemmas: `what_the_solver_is_told_about_totals_is_true` proves each of the four from the definition of `sum!` alone, as two queries: the empty stretch, and one position more given that it holds up to there. Eight queries, eight `unsat`. The induction is done by the test, not by the solver.

**[verified]** Bodies written by models. The twelve bodies Haiku and Sonnet wrote for `49_brood` in phase 16 were verified again: twelve accepted at max 16. With the spec at 1024, ten accepted, one of them (`leave` by Haiku) only on the third turn, in 14 s; two refused, correctly, because their invariants say `<= 16`.

**[verified]** Wrong bodies at 16: `add/1` two guarantees with counterexamples, 0.2 s; `leave/1` invariant not held on entry, with a counterexample, 0.5 s; `ripe/1` a read past the end, 0.2 s. At 1024 `leave/1` takes 22 s: one of its questions goes through the three turns and stays open.

## Where the solver stops

Each of these happened while building this, and each is why something above exists.

1. **A wrong body and the lemmas.** With the lemmas asserted, Z3 answered `unknown` to every wrong body that touched a sum, after the whole time limit, where the unrolled encoding gave a counterexample. Without the lemmas it answers `sat` with values in 0.1 s. Hence the first turn.
2. **A conjunction.** The invariant of a `leave` written by Haiku, kept by a turn of the loop: its forall proved alone in 0.8 s and its sum alone in 0.1 s, and the two together not in 10 s. Hence one condition at a time.
3. **Ends that arithmetic makes equal.** After that loop, `sum(k in n .. n + j: ..)` with `n + j == len(brood)` known, against `sum(i in n .. len(brood): ..)`: not concluded. With the equality asserted by hand, 75 ms. Hence the fifth lemma.
4. **The fifth lemma always on.** With it, the overflow check of `leave` at 1024 stopped concluding. Hence it is a turn of its own.
5. **Overflow of a sum.** `total += brood[i].count` at a million: true, since a million values of 32 bits fit in 64, and not concluded until a total was said to be bounded. A general form of that lemma, for any array, was too slow (no answer with eight of them, 2 s with one); said of each array of the proof it is 78 ms.

**[opinion]** Items 2 to 4 are not theory, they are this solver's search, and another proof will find a sixth. What Dafny and Verus give their users for that moment is a way to help the solver: an `assert`, a lemma call. A generated body here has only its loop invariants. That is the next thing to look at, more than a larger limit.

## Limits

- A right body can be refused with `E0530`. None of the 18 right bodies at hand is (6 fixtures, 12 from models), at 16.
- A question left open costs up to 21 s (1 + 10 + 10) before the body is refused, where it used to cost 10.
- A sum of anything but a field as it is (`sum(.. where ..)`, `count`, a body with arithmetic) is a total of a `lambda`: the step of a loop is proved from the definition, but the lemma about writes does not apply to it. **[not verified]** No example here proves such a sum kept by a write.
- A trigger whose array is not a name (a write, or the two sides of an `if`) is ignored by Z3, which then chooses its own. Seen as a warning on `add`; the proofs went through.
- The values a counterexample shows for positions come from the solver's model of an array: often large and alike. They are a counterexample, not a small one.
- **The limit is 1024, and it is the Rust.** A list is `[Option<T>; N]` and `Copy`. Measured with a `mature`-like chain: fine at 1024; stack overflow at 4096 in a debug build; at 16384 in release too. A list of a million needs a list that is borrowed or moved, and then `let mut after = brood;` followed by a read of `brood` is no longer something a body may write.
- Lists are still parameters and results only: not fields, not stored.

## Decisions: pros and cons

**One model for every size.** Pro: one encoding to trust; the small case is the large one. Con: at 16 the old encoding always concluded and this one may not.

**Lemmas fixed in the verifier.** Pro: nobody writes proofs. Con: four facts are what is known about sums, and a body that needs a fifth is refused. Each is checked by a test, so they are not axioms taken on faith; the base and the step are proved, the induction principle itself is assumed.

**Turns.** Pro: counterexamples came back, and lemmas that hurt each other are apart. Con: three processes and up to 21 s for what stays open; the order is a heuristic.

**Splitting conjunctions only for goals about lists.** Pro: no other proof script changed. Con: two ways of asking.

**Element ranges for every position, the length aside.** An array is assumed to hold values of its type everywhere, past the length too. Pro: a simpler fact with a clean trigger. It is sound because nothing reads there: a body's read is proved below the length and a contract's read past it is zero.

## What only an AI changes here

**[opinion]** Dafny and Verus can leave sums to lemmas because a person is there to write them. A model can write an invariant, and did, twelve times out of twelve; it cannot see why the solver gave up, and neither can a person from `E0530` alone. The verifier has to carry the lemmas and has to say more than "did not conclude": which condition of which goal was left open is known at that point. **Added after this report:** `E0530` now ends with it, in the words of the contract (`; left open: `sum(..) == sum(..)`; the other 4 proved`), when the goal was asked one condition at a time and the contract has as many conditions joined by `&&` as were asked; otherwise it says nothing more, since there is no telling which.

## State

- Commit: local, not pushed.
- 49 valid specifications, 19 invalid ones, 81 operations with fixtures, 231 tests.
- New in the language: nothing. The limit of a list is 1024.
- `PACTO_SMT=<file>` writes the last script sent to the solver.

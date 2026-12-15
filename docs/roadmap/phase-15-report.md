# Phase 15 report: bits

A `wrapping op` is an operation over machine words: `+ - *` wrap and `^ & | << >>` exist. It is proved over bit-vectors, apart from everything else, and the generator of random numbers of the ant simulation is now a contract with a proved body.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

```
wrapping op seed(from: u64) -> (state: u64 where value != 0)
  ensures: state == (from * 11400714819323198485 | 1)

wrapping op next(state: u64 where value != 0) -> (after: u64 where value != 0, number: u64)
  ensures: after == (state ^ state >> 12 ^ (state ^ state >> 12) << 25) ^ (state ^ state >> 12 ^ (state ^ state >> 12) << 25) >> 27
  ensures: number == after * 2685821657736338717

wrapping op below(number: u64, n: u32 where value > 0) -> (pick: u32)
  ensures: pick < n
  ensures: pick == (number >> 32) * n >> 32

op roll(state: u64 where value != 0, sides: u32 where value >= 2 && value <= 20) -> (after: u64 where value != 0, face: u32)
  uses: next, below
  ensures: face >= 1 && face <= sides
```

How it is built, following `design-hormiguero-pieces.md` section 2:

- **Two theories, never mixed.** In a wrapping operation every integer variable is a bit-vector of the width of its type (`Var.word`, `Term::Word`). A clause is translated from what its leaves are, so nothing else has to know which kind of operation it belongs to (`smt/words.rs`, 120 lines). The integer translation did not change: no proof script of the 47 earlier specifications moved.
- **The contract** wraps at the width of what it names. Mixed widths extend with zeros. A literal takes the width it meets, or a wider one if it does not fit.
- **The body** (`body/words.rs`) gets `^ & | << >>`, their assignment forms, `!` on a word, `wrapping_add/sub/mul`, and `as` between unsigned widths. Plain `+ - *` still carry a proof that they do not overflow, and a shift a proof that it is by less than the width.
- **The border.** What a wrapping operation asks of its inputs is restricted to names, constants, comparisons and logic (`E0217`). An operation over integers that calls one receives a copy of its contract with only the promises of that kind (`ir/words.rs`, `exported`). `roll` above knows `pick < n` and `after != 0`; it does not know what `number` is.
- A wrapping operation has no effects, capabilities, secrets, signed integers or loops, and calls only wrapping operations (`E0217`). The bit operators anywhere else are `E0216`.

## How it was verified

**[verified]** `cargo test --workspace`: 213 passed, 0 failed (204 before; 9 new in `crates/pacto/tests/wrapping.rs`). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` clean; `pacto-core` builds for `wasm32-unknown-unknown`. No golden file of an earlier specification changed.

**[verified]** The four operations, as the tool reports them:

```
accepted: rng.seed (2 obligations proved in 12 ms)
accepted: rng.next (3 obligations proved in 15 ms)
accepted: rng.below (3 obligations proved in 751 ms)
accepted: rng.roll (5 obligations proved in 13 ms)
```

`below` is the slow one: it proves that the product of two 32-bit halves does not overflow 64 bits.

**[verified]** Refutations, with counterexamples printed as numbers:

```
`after != 0` does not hold                      counterexample: after = 0, state = 2            (body returns `x & 1`)
`x * 2685821657736338717` may overflow u64; if wrapping is meant, say it with `wrapping_*`
`number * (n as u64)` may overflow u64 ...      counterexample: n = 3469492445, number = 151277555499478595
`number >> n` may shift by 64 bits or more
`pick == (number >> 32) * n >> 32` does not hold    (body returns `number % n`)
`number ^ 1`: the bit operators exist only in a wrapping operation     (in the body of `roll`)
```

**[verified] Against arithmetic done elsewhere.** The proofs above compare my model of the contract with my model of the body, so one test compares each with values computed outside, in Python: from seed 88172645463325252 the state is 15045783598593865621, the next is 10690853292568486193 giving 11338180930335608717, and 614 is the pick below 1000. With the input pinned to those values, the contract accepts exactly those constants and refuses each of them off by one, and the body is proved against a contract that only names them.

**[verified]** A constant wider than a word: on a `u8`, `ensures: r < 300` is proved for `a | 1` (as a byte 300 would be 44), and a caller over integers that relies on `r < 44` from another contract is proved too.

**[verified]** Mutation: 384 mutants, 298 refuted by the solver, 60 rejected before it, 26 accepted (the same 26 as before). All 23 mutants of the new bodies are rejected. With the first version of `next`, which said only `after != 0` and what `number` is, 8 survived: other shifts, statements removed. The contract did not say which generator it was. It does now.

**[verified]** Real models, the four operations, Claude Haiku and Claude Sonnet through `claude -p`: 4 of 4 accepted on the first attempt with each. One run each. Both wrote `next` with three `let` and `wrapping_mul`, and `below` with a plain `*`, which is the product that had to be proved.

## The simulation

**[verified]** `docs/roadmap/spikes/hormiguero/azar.pacto` is `Azar` as contracts: `nuevo` and `siguiente` are the two functions of `azar.rs` with the same constants (0x9E3779B97F4A7C15 and 0x2545F4914F6CDD1D, checked in decimal), `unidad` is the top 24 bits as a count of 16 777 216ths in place of the `f32`, and `tirada` is an ordinary operation that draws with a given chance. All four bodies are accepted.

Nothing was moved into the copy of the simulation, for the reason given in the phase 12 report.

## Limits

- **No `let` in contracts.** `next` repeats `state ^ state >> 12` four times. It is exact and it is hard to read.
- No loops in a wrapping operation, so no hash over a list.
- No signed words, no `rotate_left`, no `count_ones`, no `wrapping_neg`.
- A caller over integers learns nothing that needs arithmetic to say. `roll` cannot promise which face comes out for a given state; only an operation that is itself wrapping can.
- The overflow check of a product uses `bvumul_noovfl`, which is Z3's own predicate. Another solver would need another spelling (**[not verified]**: SMT-LIB 2.7 is said to standardize overflow predicates; I did not read it).
- Multiplication of two variables at 64 bits is the known slow case for bit-vectors. One instance took 751 ms here. Nothing bounds the next one.
- Kani, which is bit-precise and would be the natural second opinion, is not asked: its harness evaluates contracts over integers, so wrapping operations are left out of it.
- Statistical quality is not a property of one call and is not proved: not that `below` is uniform, not the period.

## Decisions: pros and cons

**The kind of an operation in its terms, not in a mode.** Pro: the integer translation was not touched, and every helper that turns a clause into SMT works for both without knowing. Con: a term can only be translated after the IR has marked its leaves; a clause built by hand in a test needs `Term::Word`.

**Only plain clauses cross.** Pro: no translation between theories exists, so none can be wrong. Con: strict. `requires: a + b > 3` is refused on a wrapping operation even when its only callers are wrapping too.

**Plain arithmetic in the body is still checked.** Pro: the body means what Rust means, in debug and in release. Con: a generator has to know to write `wrapping_mul`; the error says so (`if wrapping is meant, say it with wrapping_*`), and both models did without being told twice.

**A literal that does not fit widens the comparison.** Pro: `r < 300` means what it says on both sides of the border, which the border depends on. Con: one more rule about widths.

## How others do it

- Verus proves bit facts in a mode of their own, `by(bit_vector)`, that does not see the surrounding facts [R60]. This is the same separation, drawn around the operation instead of around the assertion.
- Z3's guide on mixing bit-vectors and integers: "reasoning in the combination has significant overhead" [R63]. The spike in the design document measured it: no answer in 60 s.
- Dafny has `bvN` types [R66].

## What only an AI changes here

**[opinion]** A person writing xorshift copies it from a reference and tests a few outputs. Here the reference is the contract, the body comes from a model, and "copied correctly" is a proof over all 2^64 states that takes 15 ms. The eight surviving mutants showed the other half: with a body nobody reads, a contract that says only what the caller needs lets a different generator through. The contract had to become the definition.

## State

- Commit: local on `roadmap`, not pushed.
- 48 valid specifications, 18 invalid ones, 75 operations with fixtures, 213 tests.
- New codes: `E0216`, `E0217`. New word, contextual: `wrapping`.

# Phase 17 report: all of `u128`, and rounding in the language

The fixed-point helpers of the ant simulation are now proved with the integers `fijo.rs` has and the lines it has: no bound added for the proof, and no rounding written by hand in a contract. Two things in the core made the difference: a body's `u128` reaches 2^128-1, and a contract can say `round(a / b)`.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## Why

The addendum to phase 12 proved `por`, `parte_de` and `cantidad` by going around two limits: `b <= 2^63-1` on `por` and two bounds on `cantidad`, because a body's `u128` stopped at 2^127-1; and `(a * b + c / 2) / c` in the contracts, because there was no rounding. Neither bound exists in the simulation. A bound that is there only because the verifier is short is a wrong contract.

## What others do, read before building

- **Machine integers as mathematical integers with a range.** Verus: "Internally, Verus uses int to represent the other integer types, adding mathematical constraints to limit the range of the integers" [R69]. Dafny: `int` "has no upper bound", and a bounded type is a constraint on it [R70]. Z3's `Int` is "the mathematical integers" [R71]. This is what Pacto already did; the range of `u128` was simply wrong by one bit, and nothing in the approach needed to change.
- **Division.** SMT-LIB's `div` is Euclidean [R71], and so are Verus's ghost `/` [R69] and Dafny's [R70]. Rust's rounds toward zero [R72], Ada's too [R73]. Pacto's contract `/` is Rust's, built on `div` over sizes. This was already so.
- **Rounding.** Rust has no stable integer division to the nearest [R72]. Ada defines the one case it has, a real converted to an integer: "rounded to the nearest integer (away from zero if exactly halfway between two integers)" [R73]. That is the rule taken here.
- **[not verified]** How Kani, Why3 or Frama-C treat 128-bit integers: nothing found [R74].

## What was done

- **`u128` whole.** The largest value of a type is held as an unsigned 128-bit number (`IntType::max`), so `u128` ends at 340282366920938463463374607431768211455. `u128::MAX` and `i128::MAX` are constants a body may name, and a literal above 2^127-1 is a `u128`. `.saturating_mul()` joins `.saturating_add()` and `.saturating_sub()`.
- **`round(a / b)`** in contracts and loop annotations: the quotient to the nearest whole number, a half away from zero, for any signs. **`round(x, N)`** brings a scaled value to N decimals the same way, next to `truncate(x, N)`. In the proof it is the sizes divided with half the divisor added, and the sign put back (`smt::nearest`); at run time, at the surface of a project, it is `guard::round`. A divisor that may be zero is `E0502`, as with `/`. It does not exist in a `wrapping op` (`E0217`).
- A body still writes the rounding out, because Rust has nothing for it; the prompt says how. The proof is that what it wrote is the same number.

## How it was verified

**[verified]** `cargo test --workspace`: 228 passed, 0 failed (222 before; 6 new in `crates/pacto/tests/wide.rs`). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` clean; `pacto-core` builds for `wasm32-unknown-unknown`. The fixtures: 81 of 81 accepted, as before.

**[verified]** Golden files that changed: two proof scripts, each in one number, the bound of `u128` (`...105727` to `...211455`); and the 78 prompts, in the two sentences of the rules that changed. No IR and no diagnostic changed.

**[verified]** `docs/roadmap/spikes/hormiguero/fijo.pacto`, with bodies that are the lines of `fijo.rs`:

```
op por(a: u64, b: u64, c: u64) -> (r: u64)
  ensures: c == 0 ==> r == 0
  ensures: c > 0 && round(a * b / c) <= 18446744073709551615 ==> r == round(a * b / c)
  ensures: c > 0 && round(a * b / c) > 18446744073709551615 ==> r == 18446744073709551615

    if c == 0 {
        return 0;
    }
    let producto: u128 = (a as u128).saturating_mul(b as u128);
    (producto.saturating_add(c as u128 / 2) / c as u128).min(u64::MAX as u128) as u64

accepted: fijo.por (9 obligations proved in 27 ms)
accepted: fijo.parte_de (6 obligations proved in 15 ms)
accepted: fijo.cantidad (5 obligations proved in 15 ms)
```

`por` and `cantidad` take any `u64`: a test asserts that they have no `where` and no `requires`. The one bound left, `parte <= 1.000000` on `parte_de`, is the domain's: a part is at most the whole. `cantidad` multiplies three factors, which do not fit in 128 bits; its body saturates as the simulation's does, and the contract says the exact value or the largest one.

**[verified] The 128th bit.** `(a as u128) * (b as u128)` for any two `u64` is accepted. The same plus `a + b + 1` is refused, `may overflow u128`, with a = b = 2^64-1: that sum is exactly 2^128. `u128::MAX - a == 340282366920938463444927863358058659840` is proved to hold exactly when `a` is the largest `u64`, and refused with the constant off by one.

**[verified] Rounding against values worked out by hand.** With the inputs pinned, the contract `q == round(a / b)` accepts exactly: 7/2 → 4, -7/2 → -4, -7/-2 → 4, 5/-2 → -3, 1/3 → 0, -1/3 → 0, 2/3 → 1, -2/3 → -1, 0/-5 → 0, 9/3 → 3; and refuses each of them plus one and minus one.

**[verified] Refusals.** A body that drops the remainder where the contract rounds: `E0520`. Three factors multiplied plainly: `may overflow u128`. `round(a / b)` with `b` that may be zero: `E0502`. `round(food)`: "`round` takes a division ... or a value and its decimals". `round` in a `wrapping op`: `E0217`.

**[verified] At run time.** A generated crate with `requires: round(total / among) <= 1000`: `split(7, 2)` is `Ok(4)`, `split(2000, 2)` is `Ok(1000)`, `split(2001, 2)` (1000.5, which rounds to 1001) and `split(5, 0)` are rejected before proved code runs.

## Limits

- A parameter cannot be a `u128`: the types of the language end at 64 bits. `razon(a: u128, b, c)` of the simulation is not written as such; `por` and `cantidad` are, each with its own body.
- One rule for a half: away from zero. No half-to-even, no rounding up or down by name.
- A body cannot call anything to round; it writes `(a + b / 2) / b`, which is right only where nothing is negative. For signed values the body is longer, and no example here proves one.
- These proofs multiply unknowns, which is nonlinear arithmetic, and took milliseconds. **[not verified]** Nothing says the next one will: the products here are compared with themselves, not inverted.
- Real models were not run on these three operations.

## Decisions: pros and cons

**The largest value unsigned, the smallest signed.** Pro: the smallest change that is exact; constants in the proof are text, so nothing else widened. Con: two types for the two ends of a range.

**`round` takes a division, not a number.** Pro: there are only integers; "round x" means nothing until something divides. `round(a * b / c)` reads as what it is. Con: `round((a / b))` with the division inside more parentheses is accepted, and `round(a / b / c)` rounds only the last division.

**A half away from zero.** Pro: one rule that is the same for both signs, and the one Ada wrote down [R73]; for values that are not negative it is the `+ c / 2` of `fijo.rs`. Con: it is not what IEEE floating point does by default, which someone coming from there may expect.

**No helper for bodies.** Pro: nothing generated that is not proved. Con: every body repeats the idiom.

## What only an AI changes here

**[opinion]** The first version of these contracts was mine, and I bent them to what the verifier could do: a bound here, an idiom there, each defensible. Nobody reading the result would have known which bounds were the domain's and which were the tool's. A contract is the one thing a person signs in this language; a limit of the tool must show up as a refusal, never as a clause.

## State

- Commit: local, not pushed.
- 49 valid specifications, 19 invalid ones, 81 operations with fixtures, 228 tests.
- New in the language: `round(a / b)`, `round(x, N)`. No new error code.

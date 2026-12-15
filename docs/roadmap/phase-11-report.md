# Phase 11 report: evidence

Three things the earlier reports listed as missing: a run on another operating system, a benchmark that a model can fail, and a second opinion on the bodies the verifier accepts. All three now exist, and each found something.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

1. **CI on Linux.** The branch `roadmap` was pushed (no pull request, `main` untouched) and `ci.yml` now also runs on it.
2. **A hard benchmark**, `bench/hard`: ten specifications with one accepted body each, run with three models.
3. **A fix that the benchmark forced**: the prompt now names the returned values in order.
4. **Kani** as an independent reading of accepted bodies: `crates/pacto/examples/kani_harness.rs` writes a crate with one harness per operation, `scripts/kani.sh` runs each with a time limit, `.github/workflows/kani.yml` runs it on Linux, with three bodies broken on purpose as a control.

## 1. Linux

**[verified]** GitHub Actions, `ubuntu-24.04`, Rust 1.92.0, Z3 5.1.0. Run 49425364057 on commit `e055ddc`: format, clippy with `-D warnings`, the `wasm32` build of the core, and `cargo test --workspace`: 29 test binaries, 189 passed, 0 failed, 0 ignored. The later commits passed too (runs 49428552398 on `4a05270`, 49428735817 on `0dfcc03`).

This is the first run outside Windows. Nothing had to change for it: every golden file, proof script and counterexample recorded on Windows matched on Linux.

## 2. The hard benchmark

Ten specifications, listed with what makes each hard in `bench/hard/README.md`. **[verified]** With the recorded bodies: 10 of 10 accepted (`cargo test -p pacto --test hard`).

Models: Claude Haiku, Sonnet and Opus as `claude -p --model haiku|sonnet|opus` resolved them on 2026-12-15 (Claude Code 2.1.347), no tools, five attempts allowed. One run per model and per prompt.

**[verified]** First run, prompt as it was at the end of phase 10:

| Model | Accepted | First attempt | Not accepted after 5 attempts |
| --- | --- | --- | --- |
| Haiku | 9 of 10 | 7 | `split_bill` |
| Sonnet | 8 of 10 | 8 | `split_bill`, `pay` |
| Opus | 9 of 10 | 9 | `split_bill` |

These are the first operations no model could finish, in any run of this project. The cause was the same in all four cases, and it was Pacto's:

```
## Rust signature
pub fn split_bill(total: u64, people: u64) -> (u64, u64)
```

The contract says `first` and `each`; the signature says `(u64, u64)`; nothing said which is which. All three models returned `(first, each)`, the order in which a body computes them. The counterexample (`each = 99, first = 0, people = 100, total = 99`) was correct and useless: each model sent the same body back, up to five times. For `pay`, Sonnet was told "`paid` is u64 where bool is expected" three times and did not move either.

**[verified]** The prompt now adds one line under the signature when there is more than one output:

```
The values returned are, in this order: `(each, first)`. The contract calls them by these names.
```

Second run, same models, same specifications:

| Model | Accepted | First attempt | Retries |
| --- | --- | --- | --- |
| Haiku | 10 of 10 | 9 | `isqrt` |
| Sonnet | 10 of 10 | 10 | none |
| Opus | 10 of 10 | 10 | none |

**[verified]** The retries that were real corrections from the verifier's answer, all by Haiku:

- `isqrt`, both runs: the first body's invariant did not bound `high`, so `mid * mid` could overflow (`E0522`, counterexample `n = 10`). The second body added `hi <= 1000001` to the invariant, or widened the product, and was accepted. This is a model repairing a proof from a counterexample.
- `round_half_even`, first run: a nested `if` expression with untyped literals, outside the subset (`E0802`); rewritten and accepted.

**[verified]** The 46 specifications of `specs/valid` (67 operations), same day, prompt before the fix:

| Model | Accepted | First attempt | Retries |
| --- | --- | --- | --- |
| Haiku | 67 | 67 | none |
| Sonnet | 67 | 64 | `vault.login`, `teller.withdraw_twice`, `ledger.post_all` |
| Opus | 67 | 66 | `ledger.post_all` |

All four retries were `E0540`: rustc's unused-variable lint on a result or a parameter the body did not need. None was a failed proof.

**[opinion]** What this says: on these sizes the three models are not far apart, and what separated a pass from five failures was a line in the prompt, not the model. The old benchmark could not have found that: no operation in it had two outputs whose natural order differs from the declared one. It does not say the benchmark is hard enough; after the fix nothing fails.

**[verified]** A limit found while writing `h01_mul_div`: the verifier models `u128` up to 2^127 - 1, so the product of two full 64-bit values is reported as a possible overflow (`E0522`, `a = 2^64-1, b = 2^64-1`) although it fits in a real `u128`. The specification stops at 2^63 - 1 for that reason. The rule was already in the prompt; that it makes a plain contract unprovable was not written anywhere.

## 3. Kani

Kani compiles the Rust function and checks it bit-precisely with machine integers; Pacto reads the body's syntax tree into formulas over unbounded integers for Z3. They share no code. A harness:

```rust
#[kani::proof]
fn withdraw_keeps_its_contract() {
    let balance: u64 = kani::any();           // and the other inputs
    kani::assume(guard::holds(&[/* where and requires */]));
    match super::withdraw(balance, amount, daily_limit, withdrawn_today) {
        Ok((new_balance, new_withdrawn)) => { /* no error applied; ensures hold; never does not */ }
        Err(super::WithdrawError::LimitExceeded) => { /* its condition holds, no earlier one does */ }
        ...
    }
}
```

The conditions are the run-time guards of phase 2 (`guard.rs`), evaluated over `i128`; Kani also checks every overflow and panic of the body on its own (R55).

What gets a harness: operations with no effects, no entities and no loop. **[verified]** Of the 67 operations of `specs/valid`: 45 harnesses, 22 left out (9 reach a host, 7 take or return an entity, 4 have a loop, 2 are in a module with stores). Of the 10 hard ones: 6 harnesses, 4 left out.

**[verified] Results.** Run 49428735863 of the workflow, on commit `0dfcc03`, Kani on `ubuntu-latest`, each harness alone: 120 s, and after a timeout a second try of 900 s. The tables are the artifact `kani-results` of that run.

| Set | Harnesses | Verified | Refuted | No answer in either try |
| --- | --- | --- | --- | --- |
| `specs/valid`, accepted bodies | 45 | 43 | 0 | 2 |
| `bench/hard`, accepted bodies | 6 | 2 | 0 | 4 |
| `bench/kani-control`, bodies broken on purpose | 3 | 0 | 3 | 0 |

- Kani refuted the three broken bodies and none of the accepted ones. Nothing Pacto accepted was contradicted.
- It did not finish 6 of 51 accepted bodies. In `specs/valid`: 02_split_fee `split_fee`, 26_fee_any `fee_any`. In `bench/hard`: h01_mul_div `mul_div`, h03_prorate `split3`, h04_split_bill `split_bill`, h05_percent_change `change_bp`. A timeout is not a second reading: for these bodies there is still only one. **[opinion]** The likely reason is products and quotients of two unknown 64-bit values, which a bit-precise check pays for bit by bit; I did not profile them.
- Of the 43 verified in `specs/valid`, 36 took a minute or less. The slowest, counting both tries: 13_capped_fee `capped_fee` (993 s), 01_fee `fee` (878 s), 11_add_tax `add_tax` (273 s), 27_ceil_units `ceil_units` (79 s).
- An earlier run (49425863377) of `specs/valid` gave 40 verified, 4 without an answer and 1 not run.

## Limits

- One run per model and prompt. No variance, no confidence interval.
- The models were named by alias; the exact model versions behind `haiku`, `sonnet` and `opus` on that day were not recorded.
- The raw answers of the models are not in the repository, only the tables above.
- After the prompt fix no model fails anything: the benchmark no longer discriminates.
- Kani covers pure operations without loops or entities. The operations with effects, the part of the language added in phases 3 to 10, have no second reading.
- A harness uses Pacto's own guards for the contract. A mistake in `guard.rs` and the same mistake in the SMT translation would agree with each other; the differential test of phase 5 is what compares those two.
- A guard that cannot be evaluated (a division by zero inside a contract, a value beyond 128 bits) counts as false; the solver gives it some value. No harness hit the difference; none was written to look for it.
- `u128` up to 2^127 - 1 only.
- The Kani workflow is not a required check and runs only on `roadmap` and by hand.

## Decisions: pros and cons

**Fix the prompt, not the feedback.** The counterexample could also have said "you returned (99, 0)". Pro of the prompt: the mistake is not made in the first place (first-attempt acceptances rose from 24 to 29 of 30). Con: the feedback is still weak for a wrong order, and a model that ignores the line gets the same unhelpful answer as before.

**Harnesses written by a generator, results not in the test suite.** Pro: Kani does not run on Windows (R57: not among the supported platforms), and a 15-minute check does not belong in `cargo test`. Con: nothing local fails if a harness stops proving.

**One harness at a time with a time limit, instead of one `cargo kani` over all.** Pro: one slow product does not hide forty results. Con: slower in total, and the names had to be made unambiguous, because the first run picked two harnesses for `reserve` (R54: the documentation does not say how the name is matched).

**Leave loops out instead of giving Kani a bound.** Pro: no bound is invented that the contract does not state (R56). Con: the four operations with loops, where the executor does the least obvious thing, are exactly the ones not checked twice.

**Broken bodies as a control.** Pro: without them "verified" could be an empty statement (an assumption that is never true, a harness that checks nothing). Con: three bodies; they show the harness shape can fail, not that every harness can.

## How others do it

- Kani's own model is the one used here: a harness, `kani::any()` for inputs (R52), assumptions, assertions, and automatic checks for overflow and panics (R55). Loops need a bound (R56). Stubbing external functions exists and is unstable (R58); it is what a harness for an operation with a host would need. All **[verified]** quotes in `references.md`.
- Verus trusts what it is told about external code (R51). **[opinion]** Checking one verifier with another, as here, is closer to translation validation than to what Verus or Dafny do for themselves.
- Benchmarks of generated verified code (for Dafny and Verus) exist in the literature. **[not verified]**: none was read for this report, and no comparison with their figures is made.

## Future

- Harnesses for operations with hosts, with `kani::any()` answers constrained by the host's `where`, and for entities.
- A bound for loops taken from the `decreases` measure when it is bounded by the input ranges.
- Specifications that still fail after the prompt fix: the benchmark needs them to mean anything.
- Several runs per model, and the exact model versions.
- Say what the body returned in a counterexample, in the order it returned it.
- `u128` to its full range.

## What only an AI changes here

**[opinion]** The failure this phase found is one a person would not have: a person reading `-> (each: u64, first: u64)` in the specification never sees the anonymous tuple, because they wrote both. The model sees only what the prompt shows, and the prompt had dropped the names. A language whose bodies are written by a model has an interface that no human-facing language has, the prompt, and it needs its own tests; the hard benchmark is the first one that tested it.

## State

- Branch `roadmap` on GitHub, `main` untouched, no pull request.
- 46 valid specifications (67 operations), 10 hard ones, 3 control bodies, 191 tests.
- New: `bench/hard`, `bench/kani-control`, `crates/pacto/examples/kani_harness.rs`, `scripts/kani.sh`, `.github/workflows/kani.yml`.

# Phase 10 report: contracts that name what the outside answered

Until now a contract could not say anything about the answer of the clock, a read or a write. `vault.is_expired` had no `ensures` at all, and "listening is not obeying" was a stated limit of `E0574`: `!ok` passed. This phase adds one clause, `observes`, that closes both.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[not verified]** stated without a check.

## What was done

```
op is_expired(issued: u64 where value <= 4_000_000_000, ttl: u64 where value <= 86_400) -> (expired: bool)
  uses: now
  effects: time
  observes: at = now()
  ensures: expired == (at - issued > ttl)
```

`observes: names = extern(args)` gives a name to each result of one call to an external operation. The names are usable in `ensures`, `never`, `error ... when` and in the arguments of a later `observes`; not in `requires`.

How the proof ties the name to the body (`observe.rs`):

1. Each name is a symbol of the proof with the type and `where` of the external operation's output.
2. One equation per name: `name = ite(path of call 1, result of call 1, ite(path of call 2, ..., name))`. Where the body makes the call the name is its answer; where it does not, the equation is `name = name` and the name is free.
3. Two obligations, `E0580`: the body makes the call at most once on any path, and every call has the arguments the contract wrote. A call inside a loop is rejected outright.
4. A caller of an operation that observes gets fresh symbols for the observations, constrained only by what the external operation's contract promises.
5. The secrecy proof and the `E0574` proof treat the names as answers of the outside: they may differ between the two runs when the call's result may.

Static rules (`E0470`): the operation is listed under `uses`, is external, is observed once, name and argument counts match, results are plain and public, names are new.

Contracts rewritten with it: `vault.is_expired`, `teller.withdraw`, `ledger.lookup`, `ledger.post`, `ledger.settle`. No recorded body had to change.

## How it was verified

**[verified]** `cargo test --workspace`: 189 passed, 0 failed (182 before; 6 new in `crates/pacto/tests/observes.rs`, 1 new in `crates/pacto-core/tests/effects.rs`). `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and the `wasm32-unknown-unknown` build of `pacto-core` are clean.

**[verified]** `pacto bench specs/valid --fixtures fixtures --fresh`: 67 of 67 operations accepted, `first_attempt_rate` 0.46, `mean_attempts` 1.54: the same figures as before the change.

**[verified]** The off-by-one that no contract could see before (`>=` for `>`):

```
error[E0520]: guarantee not proved
  → `expired == (at - issued > ttl)` does not hold
  → counterexample: expired = true, issued = 0, ttl = 1
```

**[verified]** Two readings of the clock:

```
error[E0580]: observation not made as declared
  → may call `vault.now` more than once: the contract observes one call
  → counterexample: issued = 0, ttl = 0
```

**[verified]** "Listening is not obeying": `withdraw` returning `(!saved, left)` passed `E0574` in phase 9. Now:

```
error[E0520]: guarantee not proved
  → `done == (found && balance >= amount && saved)` does not hold
  → counterexample: account = 0, amount = 1, done = true, left = 999999999
```

**[verified]** Tests also cover: a body that never asks the clock is rejected; one call in each branch of an `if` is one call; an `error` whose condition is observed; a write with other arguments than declared (`E0580`); a caller that proves `issued == 4_000_000_000 ==> fresh` from the clock's `where` and fails to prove a stronger claim.

**[verified]** Mutation test, 333 mutants as before:

| | Phase 9 | Phase 10 |
| --- | --- | --- |
| Refuted by the solver | 250 | 258 |
| Rejected before it | 50 | 50 |
| Accepted | 33 | 25 |

The 8 that no longer survive are exactly the ones the phase 9 notes attributed to "a contract cannot refer to what `now` returned" or to a missing `ensures` on a write: `is_expired` (call repeated, `-` to `+`), `withdraw` (two), `lookup` (call repeated), `post` and `settle` (`&&` to `||`), and one more of `is_expired`. The 25 left are classified in `mutation-survivors.txt`: 5 equivalent operators, 8 reorderings without effects, 4 reorderings the contract allows, 2 repeated calls the contract does not observe, 6 behaviours the contract allows. I classified them by reading the bodies, not by a tool. **[opinion]** None breaks its contract.

The per-rule count in that file shows `E0574` falling from 7 to 1 and no `E0580`. That count takes the first error of each mutant, and `E0520` now comes first for most of them; it does not mean `E0580` never fired.

**[verified]** Real model: Claude Haiku through `claude -p`, on `43_vault`, `44_teller`, `45_ledger` with the new contracts: 12 operations, 12 accepted, 12 on the first attempt (phase 8, older contracts: 8 of 12 on the first attempt; phase 9: 5 of 8). One run, one model: **[opinion]** this suggests the `## Observed` section of the prompt and a stated `ensures` help more than they cost, and proves nothing more. Bodies read: `is_expired` used `at.saturating_sub(issued) > ttl`, which the verifier proved equal to the contract; `withdraw` added an unreachable guard, accepted because the path is infeasible.

## Limits

- One call per external operation per contract. Two readings of the clock (a duration) cannot be named.
- Only external operations. The answer of an operation with a body cannot be observed, so `teller.withdraw_twice` still has no `ensures`.
- No call in a loop.
- Entities and secrets cannot be observed.
- A counterexample does not print the observed values (`at` is missing in the outputs above).
- The name is free on a path without the call. That is sound, but the message for a body that forgot the call is a plain `E0520`, not "you never asked".
- Nothing is said about the atomic operations of phase 7: an `atomic op` still cannot call a host. Duet's suggestion (keep the host out, pass its answers in as inputs, bound the retry) was not taken up here; it is a design for a later stage, not decided.
- `at - issued` in a contract is over mathematical integers. The body has to guard the subtraction itself; the verifier checks that it does (`E0522`).
- `ir.rs` is at 396 lines and `check.rs` at 391 of the 400 allowed: the next change to either has to split it.
- Windows only; CI has never run.

## Decisions: pros and cons

**Name the call inside the operation, instead of passing the answer in as an input.** Pro: the call, its count and its arguments stay under proof; the shell stays thin. Con: a new clause and a new proof obligation; the "inputs" design needs no new mechanism at all. **[opinion]** Passing answers in is the right design where the caller must fix them before a transaction (phase 7); naming is right for an operation whose job is to ask.

**A name per call, not a history.** Pro: one symbol and one equation; errors are easy to read. Con: no "second answer". A trace of calls would be more general and much heavier.

**Free name when the call is not made, instead of a "must call" rule.** Pro: no false alarm for `withdraw`, whose early return never writes; `quota: effect >= 1` already expresses "must call". Con: the weaker error message noted above.

**Observed values are trusted to respect the host's `where`.** Same trust as every `extern` already had; the generated shell boundary checks results at run time (phase 4). Nothing new is trusted.

## How others do it

- Verus trusts the specification of a function marked `external_body` and does not look at its body (R51, **[verified]** quote). Pacto's `extern op` is the same trust; `observes` adds a way for the *caller's* contract to mention the returned value, which in Verus is done by ordinary `ensures` over a returned value or a ghost/tracked value. **[not verified]** that last clause is from memory.
- Kani models an unknown input with `kani::any()`, a nondeterministic value valid for its type (R52, **[verified]** quote). An observed name on a path without the call behaves the same way. The Kani stubbing page returned 404; nothing is claimed about stubs.
- Dafny: body-less methods and `{:extern}` are the usual way to state a contract for outside code, and ghost variables the usual way to name an intermediate value. **[not verified]**: the manual's relevant sections were not reached (R53).
- Hoare-logic "auxiliary" or "logical" variables are the textbook form of a name that exists only in the specification. **[not verified]**, from memory, no source read.

## Future

- A second observation of the same operation (`observes: start = now(), end = now()` in order of call).
- Observing an operation with a body by re-exporting its observations to the caller's contract.
- Printing observed values in counterexamples.
- Hosts in atomic operations, as inputs fixed before the transaction, with a bounded retry on `Aborted`.

## What only an AI changes here

**[opinion]** A human rarely writes `observes: saved = write_balance(account, balance - amount)`: it repeats what the body will say. For a generated body the repetition is the point: it is the only statement of intent the verifier has, and the model gets it as an instruction ("call at most once, with exactly these arguments") and as a proof obligation. The Haiku run is one data point in that direction.

## State

- Commit: local, not pushed.
- 46 valid specifications, 67 operations with a body, 1 atomic operation, 189 tests.
- New codes: `E0470` (invalid observation), `E0580` (observation not made as declared). New reserved word: `observes`.

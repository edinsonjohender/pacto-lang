# Phase 9 report: the result of a write, proved

Phase 8 added `E0574` as a check on the shape of a body, and reported that a model got past it in one retry. It is now a proof, and the mutation test measures it.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment.

## What was done

For every call that writes to storage, the body is run twice in one formula. The two runs have the same inputs and the same answers from every other call; only the result of this call may differ. The verifier asks two questions:

1. Can the result differ at all? If the callee's contract leaves one possible value, there is nothing to listen to and the call is left alone.
2. Is everything observable the same in both runs: how the call ends, every value it returns, which operations with effects are called afterwards and with what arguments?

If the second is not refuted, the answer was thrown away: `E0574`. The construction is the one the secrecy proof uses (`flow::Second`), with the roles turned round: there a difference is the error, here the absence of one is.

The check on the shape of the body is gone (`body/unused.rs` deleted). One mechanism, in `depends.rs`.

**[verified]** The three bodies of `ledger.settle` that matter:

```
let _audit: bool = write_audit(host, id);  entry          E0574
let audited = write_audit(host, id);       audited || true   E0574
let audit: bool = write_audit(host, id);   entry && audit    accepted
```

```
error[E0574]: result of a write thrown away
  → nothing this operation returns or does depends on the result of `write_audit`: it says whether the write happened
```

A result that only decides whether the next write is made also counts as listened to (`if !write_entry(..) { return false; } write_audit(..)` is accepted).

## How it was verified

All **[verified]** on 2026-12-14, Windows 11, Rust 1.92.0, Z3 from winget.

```
cargo test --workspace          182 passed, 0 failed
cargo fmt --all --check         ok
cargo clippy --workspace --all-targets -- -D warnings      clean
cargo build -p pacto-core --target wasm32-unknown-unknown  ok
pacto bench specs/valid --fixtures fixtures                67 of 67 accepted
```

No recorded body had to change. Goldens: six proof scripts changed (the operations of `44_teller` and `45_ledger` that write: two more queries per write).

**Mutation**, with a new mutant: the answer of a call to the outside is renamed `_name` and every later use of it becomes `true`.

```
333 mutants: 250 refuted by the solver, 50 rejected before it, 33 accepted
by the rules on effects: E0560 7, E0570 2, E0571 1, E0574 7
```

`E0574` refuted nothing in phase 8. Three earlier survivors are gone because of it: a removed statement in `teller.withdraw_twice` and the two repeated writes of `ledger.settle`, where the answer of the first of two identical calls is never listened to.

**A real model.** Claude Haiku on the 8 operations of `44_teller` and `45_ledger`: 8 accepted, 5 on the first attempt. For `ledger.settle` it made the same first attempt as in phase 8:

```
let _audit_ok: bool = write_audit(host, id);
true
```

and, told `E0574`, this time answered:

```
let audit = write_audit(host, id);
audit
```

In phase 8 the retry was `audited || true`. One run each; it shows the rule can no longer be met that way, not how often a model would try.

**Not verified.** Only Windows; CI has never run.

## Limits

- **Loops.** A call inside a loop is not asked about. The verifier replaces what a loop assigns by "any turn of the loop", so a dependency cannot be followed through it. Two tests showed the false alarm before the exclusion went in. Such a write is `E0570` unless `several_writes` is left aside, and then its result can be ignored unnoticed.
- **Listening is not obeying.** `!ok`, or returning `ok` where the contract wanted failure reported another way, passes. What the operation must do with the answer belongs in `ensures`, and a contract still cannot refer to what a host returned (stage 4 of the plan).
- **Unknown from the solver is an error.** If Z3 cannot decide the second question the body is refused. Not seen on any body here.

## Decisions: pros and cons

| Decision | For | Against |
| --- | --- | --- |
| A proof instead of a check on shape | Cannot be met by renaming or by a read that changes nothing | Two solver queries per write; a formula twice the size |
| What a later call with effects receives counts as observable | A result that decides whether to write again is listened to | A result passed only to a log counts too |
| A determined result is skipped | No false alarm on a callee that always answers the same | An extra query to find that out |

**[opinion]** The lesson of phase 8 stands as the reason: a model satisfies the letter of a rule faster than a person would, so a rule it is held to has to be about what the code does.

## State

- Commit: local, not pushed.
- 46 valid specifications, 67 operations with a body, 1 atomic operation, 182 tests.
- `E0574` keeps its code; its meaning is the proof.

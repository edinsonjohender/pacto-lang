# Phase 13 report: the same operation observed more than once

Phase 10 let a contract name the answer of one call to an external operation, and listed as its first limit that two readings of the clock could not be named. They can now.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment.

## What was done

```
op elapsed() -> (seconds: u64)
  uses: now
  effects: time
  observes: start = now()
  observes: end = now()
  ensures: end >= start ==> seconds == end - start
  ensures: end < start ==> seconds == 0
```

The n-th `observes` of an operation names its n-th call on a path. In the proof (`observe.rs`):

- A call is "the n-th" on a path when it is made and exactly n calls recorded before it are made on that path. Calls are recorded in program order, and two calls in different branches are never both made, so this count is the order of execution.
- A name equals the result of whichever call is the n-th on the path, and is free where there is none. As before, a clause that depends on a free name cannot be proved.
- Two obligations (`E0580`): the body makes at most as many calls as the contract names; and every call, on the paths where it is the n-th, has the arguments of the n-th `observes`.
- With one observation of an operation the formulas are exactly the ones of phase 10: no proof script of an existing specification changed.

The rule `E0470` "observed twice" is gone.

## How it was verified

**[verified]** `cargo test --workspace`: 199 passed, 0 failed (196 before; 3 new in `crates/pacto/tests/observes.rs`). `cargo clippy --workspace --all-targets -- -D warnings` clean. No golden file changed.

**[verified]** What the tests establish:

- `elapsed` with two readings in order is accepted. The same body with its variables named the other way round (`let end = now(host); let start = now(host);`) is refuted (`E0520`): the names in the body mean nothing to the proof, the order of the calls does. A third reading is `E0580`: "may call `clock.now` more than 2 times: the contract observes 2 calls".
- A second call made only on some paths is still the second: a body that rolls again only after a first hit is accepted against a contract that names both rolls.
- Each call is checked against its own line: a body that makes two writes in the other order is `E0580`, "calls `clock.write` with other arguments than the contract observes".

**[verified]** Real models, three operations (two rolls, two clock readings, a read and two writes), Claude Haiku and Claude Sonnet through `claude -p`: 3 of 3 accepted on the first attempt with each. One run each. The prompt for two observations of one operation lists the calls by number with their arguments and names.

## Limits

- Still no observation inside a loop, so "one roll per ant" cannot be named. The design document's answer for random numbers is a generator inside the proof (bits), not more observations.
- Still only external operations.
- The order is the order on a path. A contract cannot say "the two calls may happen in either order".
- A counterexample still does not print observed values.

## Decisions: pros and cons

**Order of calls as identity.** Pro: nothing new in the syntax, and it is the one thing both sides can see. Con: a contract that names three calls fixes their order; reordering the body is a contract change.

**One formula shape for one observation, another for several.** Pro: every earlier proof script is byte-for-byte the same. Con: two shapes to keep correct; the general one reduces to the special one, and a test covers each.

## How others do it

No source was read for this stage. **[opinion]** In Dafny or Verus this is not a feature: an external call returns a value, and the caller's postcondition mentions the variables it was bound to, because the contract and the body are one text. Here they are two texts by two authors, so the contract needs its own way to point at a call.

## State

- Commit: local on `roadmap`, not pushed.
- 199 tests.

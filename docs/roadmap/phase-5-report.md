# Phase 5 report: trust in the verifier

No new language. This phase checks the checker: it compares the two implementations of contract semantics, measures the verifier by mutation, and reviews the proof of secrets. The review found three leaks that the verifier accepted, and they are fixed. Two more that an external review reported are closed on the contract.

This phase follows an external validation of the five earlier reports (by another Claude session, referred to below as "the review"). Each of its claims that this report relies on was checked here against the code or a source, and the result is stated.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment; **[from memory]** a claim nobody checked.

## What was done

### 1. The run-time checks against the solver

A contract condition is read twice: as SMT over mathematical integers, for the proof, and as Rust over checked 128-bit integers (`guard`), for the public surface of a generated crate. Nothing compared the two.

`tests/differential.rs` generates conditions and numbers from every operator of the language, with variables of four widths and values at the edges of each, compiles a program that prints what `guard` makes of each, and asks Z3 to prove every answer.

- 1,500 cases with every operator and extreme values: every answer `guard` gave is one the solver proves.
- 800 cases with small values and no division: `guard` always answers, and always as the solver does.
- Six conditions built to overflow 128 bits or divide by zero, under negation, on either side of `||` and of `==>`: `guard` answers none of them, which the surface treats as "refuse".

The review asked whether an overflow under a negation could make a check pass ("fail open"). It cannot: `guard` has three values, the negation of "cannot be evaluated" is "cannot be evaluated", and only "true" lets a call through. This is now a test and not a reading of the code.

### 2. Accepted bodies, mutated

`tests/mutation.rs` takes the accepted body of each of the 60 operations and changes one thing at a time: an operator, a comparison, a number by one, a boolean, a statement removed. Each mutant goes through the proof again.

| | Mutants |
| --- | --- |
| Total | 264 |
| Refuted by the solver | 219 |
| Rejected before the solver (does not parse, undefined name, outside the subset) | 29 |
| Accepted | 16 |

The 16 accepted mutants were read one by one; the notes are in `crates/pacto/tests/mutation-survivors.txt`, and the test fails if the list changes.

- 4 behave exactly as the original (a boundary where both branches agree).
- 12 behave differently and the contract allows it. All 12 are in operations with effects.
- None breaks its contract.

The 12 are the most useful output of the phase, because they are the gap of phase 4 seen from the other side:

- `vault.is_expired` and `teller.withdraw` have no `ensures`, because a contract cannot refer to what the host returned. Any arithmetic on the host's answer is accepted.
- `vault.login` is described as "records every attempt". Removing either call to `audit` is accepted. A contract can say an effect is used at most N times (`quota`); it cannot say it is used at all.

### 3. The proof of secrets, reviewed

I read `flow.rs` against the question "what reaches the outside that this does not look at". Three bodies that leak were accepted before this phase [verified, each run before and after the fix]:

| Leak | Body | Before | After |
| --- | --- | --- | --- |
| A secret handed to the host through another operation | `let _done: bool = record(host, pin); true`, where `record` passes its argument to the log | accepted | `E0550`: a secret may reach `record` through its argument `event` |
| A call to the host decided by a secret, through another operation | `if pin == 7 { let _done: bool = record(host, 1); } true` | accepted | `E0550`: whether `record` is called depends on a secret |
| A secret that arrives as the result of a call | `read_pin(host)` returned as a public output, in an operation with no secret input | accepted, with 0 obligations | `E0550`: `pin` depends on a secret |

Causes: the proof treated only external operations as sinks, so an ordinary operation with effects was a way around it; and an operation was considered to handle secrets only if it had a secret input.

Two more, reported by the review and confirmed here, are not about bodies and are closed on the contract:

- **A precondition on a secret.** `pin: secret u32 where value >= 1000` was accepted. The public surface refuses a call that breaks it, and the refusal is public. Now `E0550`, for `where`, for a refined type and for a `requires` that mentions a secret.
- **A host that receives a secret.** The proof assumed that a host's public results do not depend on a secret argument. Now an external operation that takes a secret and returns something public must say what that may show with `reveals` (allowed on external operations from this phase), or mark the output `secret`. Its callers then need the same `reveals`, by the rule that already existed.

### 4. Granting a capability

`grants` on an operation with no `error` clause and no `needs` is `E0430`: it would hand the capability to every caller. The review proposed requiring an `error` clause; I also accept `needs`, because an operation that turns one capability into another is legitimate and cannot fail.

### 5. Citations corrected in earlier reports

- Phase 3 named Dafny's `{:extern}` as the attribute that makes a specification trusted. It is `{:axiom}` [reference R46].
- Phase 0 said `no_std` would cost the standard collections. It would not: `alloc` has them [reference R47 for `BTreeMap`; `Vec` and `String` from memory].
- Phase 3 dates "delimited release" 2004. The review dates it ISSS 2003, published 2004. I could open neither bibliographic page I tried, so the report now says whose date it is.

## How it was verified

### Checks [verified]

```
fmt ok
clippy --workspace --all-targets -D warnings: Finished
build -p pacto-core --target wasm32-unknown-unknown: Finished
tests\architecture.rs   6 passed; 0 failed     (toolchain: Z3, rustc, cargo)
tests\compose.rs       10 passed; 0 failed
tests\cycle.rs         12 passed; 0 failed
tests\differential.rs   3 passed; 0 failed     new
tests\effects.rs       10 passed; 0 failed     3 new
tests\entities.rs       8 passed; 0 failed
tests\hygiene.rs        2 passed; 0 failed
tests\judge.rs         14 passed; 0 failed
tests\loops.rs          8 passed; 0 failed
tests\mutation.rs       1 passed; 0 failed     new
tests\project.rs       12 passed; 0 failed
tests\verify.rs        14 passed; 0 failed
tests\architecture.rs   9 passed; 0 failed     (core, pure)
tests\effects.rs        8 passed; 0 failed     2 new
tests\entities.rs       5 passed; 0 failed
tests\frontend.rs       7 passed; 0 failed
tests\golden.rs         4 passed; 0 failed
tests\ir.rs             6 passed; 0 failed
tests\project.rs       13 passed; 0 failed
```

152 tests, 9 of them new. One golden file was added (the diagnostic of a new invalid example); none changed.

### The new tests can fail [verified]

A test that compares two things proves little until it has been seen to disagree. I broke each side once and restored it:

- Solver side: SMT-LIB `div` in place of the truncating division. The differential test failed with cases such as `(d - a) / (a - a / 100 + 4294967296 / d * (d - 2))` at `d = -128`.
- Run-time side: `sub` computing a sum. All three differential tests failed, the first case being `0 - b` with `b = 5`: "guard says 5".

The mutation test was not broken on purpose; its evidence is the 219 refutations.

### Not verified

- **The mutation operators are few and textual.** No mutant changes a type, a cast, a call's arguments or the order of statements. 264 mutants over 60 small bodies is a floor, not a measure of the verifier in general.
- **Nothing executes a body.** The differential test compares conditions. Whether the symbolic executor's reading of a Rust body matches what rustc compiles is still checked only indirectly, by mutation. A mutant that the proof accepts and that breaks the contract when run would be the finding; none of the 16 does, by reading, not by running.
- **The review of `flow.rs` was mine, of my own code.** It found three holes; that is evidence there were holes, not that there are none left.
- CI, Linux and macOS, as before.

## Decisions: pros and cons

### Tests in place of a second verifier

The review's first recommendation was to generate Kani harnesses from the contracts and let Kani check every accepted body [reference R44].

- For doing it: it is the only option here that is an independent implementation of "this Rust meets this contract".
- Against doing it now: Kani installs on Linux and macOS only [reference R45], and this project has run only on Windows. It belongs with CI, which needs a push.
- What was done instead runs today, and found real faults. It does not replace Kani: neither test executes or independently analyses a body.

### Forbidding preconditions on secrets

- For: the rule is simple and the leak is real.
- Against: it removes a convenience. A PIN "of at least four digits" has to be written as an `error` with a `reveals`, which is more honest and more verbose.
- Against: entity invariants over secret fields are not covered. An entity is built through a checked constructor by whoever holds the values, so I judged it not a leak; I did not prove that. [opinion]

### `reveals` on external operations

- For: the trust in the host is now written where a reviewer reads it, and it propagates to every caller.
- Against: it is a declaration, not a check. A host can still return anything.
- Against: a host with memory is outside it. One external operation can keep a secret and another return it later; nothing connects the two. This is stated in the grammar under "still trusted".

### What stays open in secrets

The review listed a third silent release: `reveals` has no budget, so one bit per call, asked often enough, is the whole secret. True, and not addressed. Bounding it needs a count across calls, and Pacto reasons about one call at a time.

## How others solve the same problems

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| Is the verifier itself right? | An independent tool on the same contract: Kani's `proof_for_contract` [R44] | Differential and mutation tests; no independent verifier |
| Trusted specifications of external code | Dafny `{:axiom}`: "may be assumed to be true without proof" [R46] | Checked at run time for values (phase 3); for secrets, declared with `reveals` and trusted |

Not verified, from memory: mutation testing of verifiers and compilers is an established practice; I did not look for references and cite none.

## Possibilities and evolution

- **Run the mutants.** Compile each accepted mutant with the generated surface and call it on edge values, checking the contract with `guard`. That turns "read by hand" into a test, and it is an execution-based second opinion that needs no new tool.
- **Kani in CI**, once there is CI.
- **More mutation operators**: casts, argument order, swapped branches.
- **Require an effect.** `vault.login` shows the need: "is audited" cannot be said. A lower bound next to `quota` is the smallest form.
- **Contracts over what the host returned**, which would kill most of the 12 surviving mutants. The stores of the atomic-operations proposal do this for storage.

## What only an AI can exploit

Opinion throughout.

- **The surviving mutants are a description of the contract.** Each one is a concrete body the contract permits and the author probably did not intend. Showing them to whoever wrote the contract is a review no person would do by hand, and a generator does it for the price of a few hundred proofs.
- **Mutation measures the verifier with the verifier's own inputs.** A language whose bodies are disposable can afford to throw hundreds of wrong ones at its checker on every change. With hand-written bodies nobody would.
- **The finding of this phase, again, was about the human side.** The verifier rejected every mutant that broke a contract. The three leaks were in what the proof was asked to cover, and the twelve permissive survivors are in what the contracts say. No model was involved in this phase at all.

## State

- 152 tests passing; clippy and formatting clean; the core still builds for wasm.
- 44 valid specifications, 60 operations. No accepted fixture changed.
- One local commit for this phase. Nothing pushed.

Next, as agreed in the plan: detecting non-atomic writes (`storage` split into read and write, at most one write per path, none before an error, `non_atomic "reason"`), then keyed stores and atomic units.

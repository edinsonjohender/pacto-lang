# Phase 6 report: writes that can stop halfway

An operation that writes to storage is now held to two proved rules: it writes at most once in a call, and never on a path that returns an error. A contract can take the risk on purpose with `non_atomic` and a reason, and `pacto check` lists every one. This is the first step of the atomic-operations proposal: it finds the risk. It does not give a transaction.

The design comes from a proposal written outside this session ("Pacto: operaciones atómicas y transaccionales", referred to below as "the proposal"). I read it whole, and where this phase departs from it the report says so.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment; **[from memory]** a claim nobody checked.

## What was done

### Storage is read or written

```
extern op read_entry(id: u32) -> (found: bool, amount: u64 where value <= 1_000_000)
  effects: storage(read)

extern op write_entry(id: u32, amount: u64 where value <= 1_000_000) -> (saved: bool)
  effects: storage(write)
```

- An external `storage` with nothing after it is a write: what was already written keeps compiling, and is treated with caution.
- An operation with a body writes if something it uses writes. It may say plain `storage`, or the one that is true; the other is `E0420`.
- `quota` and the layers still speak of `storage` as one effect.

### Two rules, proved for every input

| Rule | Code | How it is proved |
| --- | --- | --- |
| At most one write in a call | `E0570` | The sum, over the calls that write, of "this call is made" is at most 1. The count `quota` uses, with a bound of 1 |
| No write on a path that returns an error | `E0571` | For every path that ends in an error and every call that writes, the two conditions never hold together |

- A call to another operation that writes counts as one write, because that operation is held to the same rule.
- A write inside a loop, and a call to an operation that is `non_atomic`, cannot be counted as one. They are `E0570` without asking the solver.

### The exception

```
op settle(id: u32, amount: u64 where value <= 1_000_000) -> (saved: bool)
  uses: write_entry, write_audit
  effects: storage(write)
  non_atomic: "the audit record is advisory; an entry without one is repaired by the nightly job"
```

- A reason is required, and something to excuse (`E0450`).
- It lives in the contract. No body can silence the rules.
- `pacto check` prints every exception with its reason, and puts them in its JSON.
- When the accepted body turns out not to need it, the proof says so with a note (`W0572`); `pacto check --locked` repeats it.
- The reason goes into the prompt.
- The risk spreads: an operation that calls a `non_atomic` one has to be `non_atomic` itself.

### Level per project

```toml
[atomicity]
level = "warn"    # "deny" is the default
```

With `warn` the body is accepted and the finding is kept as a note with its counterexample.

## How it was verified

### Checks [verified]

```
fmt ok
clippy --workspace --all-targets -D warnings: Finished
build -p pacto-core --target wasm32-unknown-unknown: Finished
cargo test --workspace: 163 passed, 0 failed
```

163 tests, 11 of them new: `tests/atomic.rs` in the core (4, no solver) and in the toolchain (7, with Z3 and cargo).

Golden files: 11 added for the new specification. 4 existing files changed, all of `44_teller`, and all as intended: its IR gained the `writes` flag and one `non_atomic`, two prompts gained the storage section and show `storage(write)`, and one proof script gained the obligation for two writes. No golden of any other specification moved.

Three tests of phase 4 had to change, because their example contracts broke the new rules: one expected `effects: storage` in a contract line and now reads `storage(write)`; the quota tests write several times on purpose and now run with the level set to `warn`; one project marked its reading operation as `storage(read)`.

### What the new tests establish [verified]

With Z3:

- A body that writes and then checks the amount is `E0571`, and the counterexample is `amount = 500001`: the first value that writes and then fails. The same statements with the check first are accepted.
- A write, an early return, and a second write is `E0570` with `both = true`. A write in each branch of an `if` is accepted. Reads are not counted.
- A write in a loop is `E0570` with the reason. So is a call to `settle` from an operation that does not say `non_atomic`; with the clause it is accepted.
- `settle` with two writes is accepted in silence. `settle` with one write is accepted with the note `W0572`.
- With `warn`, a body that writes twice is accepted and the report carries `E0570` as a note; with the default it is rejected.

Through the tool:

- `pacto check` on a project prints both exceptions with their reasons, and its JSON has two entries.
- After building that project with a one-write body for `settle`, `pacto check --locked` passes and prints `note[W0572]: ledger.settle: ...`.
- `level = "warn"` in `pacto.toml` reaches the proof; `level = "sometimes"` is `E0003`.

On contracts alone:

- Which operations write, including through another operation, and the three ways of saying it wrong (`E0420`).
- `non_atomic` with a blank reason, with no quotes, with an unclosed quote, and on an operation that only reads.
- The four outcomes of a finding: error, note under `warn`, silence under an exception, and "not needed".

### The rule found something in the existing examples [verified]

`teller.withdraw_twice`, written in phase 4, calls `withdraw` twice. Under this phase that is two writes, and the specification did not compile until it said why:

```
non_atomic: "each withdrawal is complete on its own; if the second fails, one was made and done is false"
```

That is the feature doing its job on a contract nobody wrote to exercise it. `teller.withdraw` itself (one read, one write, no error) passed unchanged.

### Mutation, again [verified]

The mutation test of phase 5 now covers 65 operations: 275 mutants, 221 refuted by the solver, 34 rejected before it, 20 accepted. The 4 new survivors are in `ledger` and are of the kind already known: the contract says nothing about `saved`. None breaks a contract.

### A real model [verified, one run]

Claude Haiku through `claude -p`, no tools, the five operations of the new specification:

```
operations: 5, accepted: 5, first_attempt_rate: 1.0, mean_attempts: 1.0
```

Its `post` checked the amount before writing; its `post_all` chose the id first and wrote once; its `settle` wrote twice, as the contract allows. The prompt states the rule, so this shows the instruction is followed, not that the model would have found it alone.

Across all phases: 25 operations by a real model, 25 accepted at the first attempt.

### Not verified

- **That the two rules are the right two.** They are the ways I and the proposal could name in which an operation leaves a store between states. A write that fails on its own, reported in an output the body ignores, is a third and is not covered.
- **A callee that returns an error.** A caller that calls a writing operation and passes its error on is flagged by `E0571`, although the callee wrote nothing when it failed. I reasoned that this is a false alarm in the safe direction; no test exercises it.
- **`warn` in a real project.** It was tested on one body.
- CI, Linux and macOS, as before.

## Decisions: pros and cons

### An unqualified `storage` is a write

- For: nothing that compiled stops compiling for a syntax reason, and the default errs toward the check.
- Against: an old contract that only reads is now treated as writing until someone marks it. It happened here once, in a test.

### Error by default, and the exception in the contract

This is the proposal's position and I kept it.

- For: a warning repeated on every build is ignored, by people and by a generator. An error with a named way out is a decision.
- For: the generator cannot take the way out. Its only moves are a body without the risk, or failing.
- Against: nobody checks that the reason is a good one. `"inherits the risk of settle"` is accepted as readily as a real argument.
- Against: with `warn` the rule is easy to ignore again. The findings still reach every report as notes, which is the most that can be done without stopping.

### A note when the exception is not needed, not an error

The proposal says to warn; Rust's `#[expect]` does the same. I considered an error and rejected it.

- For a note: whether the exception is needed depends on the body, and a body can be regenerated. An error would make a correct body fail because of a line in the contract the generator may not touch.
- Against: a note can sit unread. It is repeated by `pacto check --locked` for that reason.

### Where this departs from the proposal

- **`E0453` became `E0450`**, and covers both "no reason" and "nothing to excuse". The proposal's `E0450` to `E0452` belong to stores, which do not exist yet.
- **The level is per project only.** The proposal suggests one per layer; that waits for a project that needs it.
- **No aliasing rule (`E0572` in the proposal).** It needs keys, and keys come with stores. `W0572` here is a different thing: the unneeded exception.

## How others solve the same problems

Taken from the proposal's sources; I did not open them again for this report, so these are **[from memory of that reading]**, not verified by me.

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| Saying what an operation reads and writes | SPARK's `Global` contracts; Dafny's `modifies` | Per effect, not per datum: `storage(read)` or `storage(write)` |
| An opt-out that has to be justified | Rust's `unsafe`, and `#[allow(..., reason = "...")]` | `non_atomic: "reason"`, in the contract |
| An opt-out that is no longer needed | Rust's `#[expect]` warns when the lint does not fire | `W0572` |

## Possibilities and evolution

- **Stores with keys and atomic units**, the next step of the plan: `load`, a proved pure operation, `save`, one commit. That is where atomicity is given and not only its absence detected, and where two entities with the same key get a counterexample.
- **A write that reports failure.** `saved: bool` is an output a body is free to ignore. A rule that the result of a write reaches an output would close the third way of losing one.
- **Level per layer**, as the proposal suggests.
- **Finer accounting of callees**: a callee that failed did not write, so a caller that passes its error on is not at risk.

## What only an AI can exploit

Opinion throughout.

- **The rule is free for a generator and a discipline for a person.** "Check everything, then write once" is how a careful programmer orders a function, most days. Haiku did it five times out of five because one paragraph of the prompt asked.
- **The exception is the one thing the generator may not write.** That asymmetry only makes sense when bodies are machine-written: the human-written part of the system is where risk is accepted, and it is small enough to read in one command.
- **Reasons are a review queue.** `pacto check` on a project is now also the list of every place a person decided that half-done was acceptable. A reviewer, or a model asked to audit the project, starts there.

## State

- 163 tests passing; clippy and formatting clean; the core still builds for wasm.
- 45 valid specifications, 65 operations.
- One local commit for this phase. Nothing pushed.

Next in the plan: keyed stores and `atomic` units.

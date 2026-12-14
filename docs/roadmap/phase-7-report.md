# Phase 7 report: stores and atomic operations

An entity can now live in a `store`, where it has a key, and an `atomic op` loads entities by key, runs one proved operation and saves the results in one transaction. An atomic operation has no body: Pacto writes it whole. Phase 6 found the risk of a write that stops halfway; this phase gives the way to not have it.

Three decisions were given before the work started: a key may have several parts; a key that is not there is an error declared in the contract; opening a transaction needs a capability. All three are in.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment; **[from memory]** a claim nobody checked.

## What was done

### The language

```
store accounts(branch: u16, number: u32) -> Account
  needs: Teller

atomic op transfer(branch: u16, from: u32, to: u32, amount: u64) -> (left: u64)
  needs: Teller
  requires: amount > 0
  requires: from != to
  loads: source = accounts(branch, from), target = accounts(branch, to)
  runs: move_money(source, target, amount) -> (debited, credited, left)
  saves: accounts(branch, from) = debited, accounts(branch, to) = credited
  error: UnknownAccount when missing source
  error: UnknownAccount when missing target
```

`move_money` is an ordinary operation with no effects: a generator writes its body and the verifier proves it, as before. Nothing about entities changed; they are still plain values. Identity exists only in a store.

`store`, `atomic`, `loads`, `runs`, `saves` and `missing` are words only where they are expected, so no existing contract that uses them as names breaks. **[verified]** the 45 earlier specifications and their goldens are unchanged.

### Checked on the contract, without a solver (`E0460`, `E0430`, `E0440`)

- Keys are plain values, and each part of a key given to a load or a save is an input of the right type.
- `runs` names exactly one operation with a body, no effects and no `grants`; its arguments have the types of its inputs.
- Every load has exactly one `error: Name when missing it`, from the catalog.
- Every entity the operation returns is saved exactly once; a secret plain result cannot be returned.
- A store declares `needs`; the atomic operation holds what its stores and the operation it runs need.
- In a layer that lists its effects, an atomic operation is a use of `storage`.

### Proved with Z3 (`transaction.rs`)

| What | Code | Assumes |
| --- | --- | --- |
| Two loads, or two saves, of one store never have equal keys | `E0573` (new) | input types and `requires` |
| The operation it runs is called inside its contract | `E0524` | the same, plus the invariants of everything loaded |
| Some input satisfies the contract | `E0501` | |

The invariants of a loaded entity can be assumed because an entity has one constructor outside the crate, and it checks them.

### Generated code

For a module with stores, the shell implements two traits: `Stores` (`begin`) and `Transaction` (`load_<store>`, `save_<store>`, `commit(self) -> bool`). `Transaction` is a generic associated type so it can borrow the store **[reference R48]**. The atomic operation becomes:

```rust
pub fn transfer<S: proved::Stores>(stores: &mut S, _held0: &crate::bank::Teller, branch: u16, from: u32, to: u32, amount: u64) -> Result<u64, Error> {
    use proved::Transaction as _;
    if !guard::holds(&[
        guard::gt(guard::int(amount as i128), guard::int(0)),
        guard::ne(guard::int(from as i128), guard::int(to as i128)),
    ]) {
        return Err(Error::Rejected);
    }
    let mut transaction = stores.begin();
    let source = transaction.load_accounts(branch, from).ok_or(Error::UnknownAccount)?;
    let target = transaction.load_accounts(branch, to).ok_or(Error::UnknownAccount)?;
    let (debited, credited, left) = crate::proved::bank::move_money(source, target, amount)?;
    transaction.save_accounts(branch, from, debited);
    transaction.save_accounts(branch, to, credited);
    if !transaction.commit() {
        return Err(Error::Aborted);
    }
    Ok(left)
}
```

**[verified]** This is the file `pacto build` wrote. Every return of an error comes before the first save; a transaction dropped without `commit` is the shell's rollback.

### Two fixes from the validation of phase 6

- **Unsafe default.** When a chain of `uses` was deeper than 64, `World::writes` answered "does not write". It now answers "writes". **[verified]** a test with a chain of 70 operations that only read: the first one, past the depth the walk follows, is reported as writing, and the short chains are still reported as reading. The old answer was read in the code (`depth < 64 && ...`), not reproduced by running it.
- **Mutants that reorder statements** (asked for in the validation of phase 5): two neighbours swapped, or one statement moved to the start.

Two other findings of that validation are confirmed and **not fixed here**, because each changes the language: one `non_atomic` excuses both `E0570` and `E0571` (`atomic::settle` filters on both codes at once); and nothing requires the result of a write to be used.

## How it was verified

All **[verified]** on 2026-12-14, Windows 11, Rust 1.92.0, Z3 from winget.

```
cargo test --workspace          177 passed, 0 failed
cargo fmt --all --check         ok
cargo clippy --workspace --all-targets -- -D warnings      clean
cargo build -p pacto-core --target wasm32-unknown-unknown  ok
```

Goldens: 6 new (`46_bank` IR, two prompts, two proof scripts, `e0460_atomic`), none changed.

**The proofs, by removing one line of the contract** (`pacto check`):

```
without `requires: from != to`
error[E0573]: the same stored entry under two names
  → `source` and `target` may be the same entry of `accounts`: require their keys to differ
  → counterexample: amount = 1, branch = 0, from = 0, to = 0

without `requires: amount > 0`
error[E0524]: call precondition not proved
  → `bank.move_money` may be run outside what it requires
  → counterexample: amount = 0, branch = 0, from = 0, to = 1

without `error: UnknownAccount when missing target`
error[E0460]: `target` may not be there: declare one `error: Name when missing target`

without the save of `credited`
error[E0460]: `credited` is returned by `runs` and saved 0 time(s): what changes is saved once, or not returned

without `needs: Teller` on the atomic operation
error[E0430]: `transfer` opens a transaction on `accounts`, which needs `bank.Teller`; declare `needs: bank.Teller`
```

A composite key: the same number in two branches is proved to be two entries once `branch != other` is required, and is `E0573` twice without it (`a_composite_key_differs_when_any_of_its_parts_does`).

**The generated code, run.** The test `the_generated_transfer_is_all_or_nothing_against_a_real_shell` creates a project, builds it, writes a shell that keeps the store in memory (pending saves applied on commit), and runs `cargo test` on it: 5 passed.

| Case | Result | Store afterwards |
| --- | --- | --- |
| transfer 100 from (1,10) to (1,20) | `Ok(400)` | 400 and 1000; one transaction, one commit |
| the same account twice | `Rejected` | unchanged; no transaction was opened |
| a number, or a branch, that is not there | `UnknownAccount` | unchanged; no commit |
| more than the balance; over the target's limit | `InsufficientBalance`; `LimitExceeded` | unchanged; no commit |
| the store refuses the commit | `Aborted` | unchanged |

Writing this test found a real defect: the two traits were not re-exported from the public module, so no shell could have implemented them. Fixed, and the test now holds it.

**Mutation.** 314 mutants: 234 refuted by the solver (1 of them by the rules on writes), 48 rejected before it, 32 accepted. The 12 new survivors since phase 6 are all reorderings: 8 swap statements that do not depend on each other and have no effects; 4 are in operations with effects where the contract allows the order (two in `ledger.post` that move a read, two in `non_atomic` operations). Classified by reading the bodies, not by running them.

**A real model.** Claude Haiku through `claude -p` on the two operations of `46_bank`: 2 accepted, both on the first attempt. The atomic operation was not given to it: there is nothing to write.

**Not verified.**
- Only Windows; CI has never run.
- The shell in the test is one implementation, in memory, single-threaded. Nothing was run against a database.
- Of the reordering mutants only 1 exercises `E0571` and none `E0570`. The mutation test says little about those two rules.
- No real model has failed a proof yet (27 operations, 27 first attempts), so the retry path is still only exercised by fixtures.

## Decisions: pros and cons

| Decision | For | Against |
| --- | --- | --- |
| An atomic operation has no body | Nothing to prove about its shape, no generator call, and the proved operation stays pure and testable alone | Rigid: one operation, loads first, saves last. A read that depends on what was loaded cannot be written |
| Identity only in a store | No proof about entities changed. Aliasing is a question about keys | An operation over two entities still cannot say "these are different" for itself; only the atomic operation that calls it can |
| Keys must be provably different | `transfer(a, a)` is refused by the contract, with a counterexample | An operation that is meaningful on the same entry twice has to be written as a second atomic operation that loads once |
| A missing key is a declared error | The case cannot be forgotten, and the caller gets a name from the catalog | No way yet to create an entry "only if it is not there": a save under a key that was not loaded replaces what was there |
| A store names its capability | One mechanism, enforced by the Rust compiler | One capability per store for reading and writing alike |
| `commit` returns `bool` | A store that can refuse a commit is not lied about | `Aborted` says nothing about why, and Pacto does not retry |

**[opinion]** The rigidity is the right first form. Every case it refuses is refused in the contract, where a person sees it, and each relaxation (several operations, loads that depend on loads, create-if-absent) can be added as its own proved rule.

## How others solve the same problems

- **Dafny** states what a method may change with a `modifies` clause: "`Frame` denotes a set of objects whose fields may be updated by the method" **[reference R49]**. Pacto's `loads` and `saves` are the same idea for stored entries: the contract lists every key the operation touches. Dafny reasons about objects in a heap; in the parts of its reference I read there is no notion of a transaction or a persistent store **[reference R49, partial read]**.
- **Databases** give atomicity but leave isolation to a level the application picks. PostgreSQL's default is Read Committed, where each statement sees its own snapshot, and the stricter levels "must be prepared to retry transactions due to serialization failures" **[reference R50]**. This is why `commit` can answer `false`, and why Pacto claims nothing about two transactions at once.
- **Rust** borrows: holding `&mut` to two entries of one map at once is refused by the compiler. Pacto's `E0573` asks the same question about keys, at the level of the contract, and answers it with an input. **[from memory]** for the comparison; no page was read.
- **Verus, Kani**: not consulted for this phase.

## Possibilities and evolution

- One exception per rule (`non_atomic` naming `E0570` or `E0571`), and a rule that the result of a write is used. Both come from the validation of phase 6.
- Creating and deleting entries: `saves ... when absent`, and a `removes` clause.
- Loads whose key comes from what another load returned.
- A retry policy for `Aborted`, declared in the contract and bounded by a `quota`.
- Optimistic versions: a store that declares a version field, and a generated check that it did not change.
- Contracts for time, randomness and the network that name what the host returned (stage 4 of the plan).

## What only an AI can exploit

- **[opinion]** The model is never asked to write the code where the order of effects matters. It writes a pure function, which is the kind of code it gets right and the verifier can judge completely. The dangerous part is generated from six lines of contract.
- **[opinion]** `loads` and `saves` are an exact list of what an operation touches. An agent planning a change can read, without opening a body, which operations can conflict on a key.
- **[opinion]** A counterexample such as `from = 0, to = 0` is something a model can act on at once: the fix is one `requires`. A person would more likely find it in production.

## State

- Commit: local, not pushed.
- 46 valid specifications, 67 operations with a body, 1 atomic operation, 177 tests.
- New codes: `E0460`, `E0573`.
- Open from the validations: per-rule exceptions, used write results, a breakdown of the mutants rejected before the solver, the termination channel for secrets, `reveals` as an oracle.

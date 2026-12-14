# Phase 8 report: closing what the validations found

Seven points from the validations of phases 6 and 7, closed together before the next stage, plus the mutants that were missing. Three change how effects are bounded, three change stores, and one was a check to confirm.

Marks used: **[verified]** I ran it and quote the output; **[opinion]** my judgment; **[from memory]** a claim nobody checked. The validation documents themselves were not read; I worked from their summaries.

## What was done

| # | Point | Result |
| --- | --- | --- |
| 1 | One `non_atomic` silenced both rules | Each rule has its own exception: `non_atomic: several_writes "reason"`, `non_atomic: write_before_error "reason"` |
| 2 | The result of a write could be thrown away | Refused (`E0574`), as a check on the shape of the body. It can be evaded; see below |
| 3 | A contract could cap an effect but not require it | `quota: effect >= N`, alongside `<=`, proved on every path |
| 4 | Nothing tied a save to the key it was loaded from | A save names what was loaded: `saves: source = debited`. The form with a store and a key is gone |
| 5 | A store that failed looked like a missing entry | `load`, `save` and `commit` answer `Result`; a failure is `Unavailable` or `Aborted`, never the `missing` error |
| 6 | Two opposite transfers could wait on each other | Entries of one store are loaded and saved in key order, stores in name order |
| 7 | Does `E0430` cover what the operation it runs needs? | It did. Confirmed and now held by a test |
| | Mutants for `E0570` and `E0571` | A mutant that repeats a call to the outside. Counts are reported per rule |

### 1. One exception per rule

```
op settle(id: u32, amount: u64 where value <= 1_000_000) -> (saved: bool)
  uses: write_entry, write_audit
  effects: storage(write)
  non_atomic: several_writes "the audit record is advisory; an entry without one is repaired by the nightly job"
```

**[verified]** A `settle` that can also return an error after both writes, judged under four contracts (`each_rule_has_its_own_exception`):

| `non_atomic` | Errors |
| --- | --- |
| none | `E0570`, `E0571` |
| `several_writes` | `E0571` |
| `write_before_error` | `E0570` |
| both | none |

An unknown rule name, a rule named twice and an empty reason are `E0450`. `W0572` is now reported per exception that excuses nothing. The three existing exceptions (`teller.withdraw_twice`, `ledger.settle`, `ledger.close`) needed only `several_writes`: **[verified]** their recorded bodies are accepted with that alone.

### 2. The result of a write

**[verified]**

```
let entry: bool = write_entry(host, id, amount);
let _audit: bool = write_audit(host, id);
entry

error[E0574]: result of a write thrown away
  → the result of `write_audit` is thrown away: it says whether the write happened, and the body must use it
```

`let _ =` and a call as a statement were already refused (`E0802`). **This rule is weaker than it sounds.** It looks at the shape of the body. Given the error, Claude Haiku's second attempt was:

```
let audited = write_audit(host, id);
audited || true
```

**[verified]** That body is accepted. The result is named and read, and changes nothing. Closing this properly means proving that what the operation returns depends on the result, which is the non-interference proof run the other way; it was not done here.

### 3. A least for an effect

```
op login(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  uses: check_pin, now, audit
  effects: time, log
  quota: log >= 1, log <= 1
```

The least is owed on every path, errors included. I had recommended owing it only when outputs are returned; the case that asked for this, an audit record of every attempt, needs it on the failed attempts above all, so I changed my mind. **[opinion]**

**[verified]** A `login` that audits only the successful path:

```
error[E0560]: quota not kept
  → may end without using `log` at least 1 time(s)
  → counterexample: pin = 0, stored = 1, tries = 0
```

For the least, what is not known counts as none (a call in a loop, a callee that promises no least). A contract that asks for more than it allows is `E0420`.

### 4. A save names what was loaded

**[verified]** Before the change, this passed every rule and every proof:

```
saves: accounts(branch, from) = credited, accounts(branch, to) = debited
ok: bank (open_session, move_money)
```

Now the clause is `saves: source = debited, target = credited`. There is no key to write, so none to get wrong; an entry that was not loaded cannot be written; and two saves differ whenever their loads do, so the second half of `E0573` is no longer needed.

A swap is **still accepted**: `saves: source = credited, target = debited` is a contract that says to swap them. Which result replaces which entry is what the contract states, and nothing can prove a specification wrong against itself. What changed is that the mistake is now a sentence a person reads instead of a key that matches. **[opinion]** A stronger form would let the contract of the atomic operation state `ensures` over what was loaded and what is saved; that is a way to say it twice, not a proof.

### 5 and 6. The generated code

**[verified]** What `pacto build` writes now:

```rust
    let mut transaction = stores.begin();
    let mut order_accounts: [usize; 2] = [0, 1];
    order_accounts.sort_by_key(|&index| [(branch, from,), (branch, to,)][index]);
    let mut found_accounts = [None; 2];
    for index in order_accounts {
        found_accounts[index] = match index {
            0 => transaction.load_accounts(branch, from),
            _ => transaction.load_accounts(branch, to),
        }
        .map_err(|_| Error::Unavailable)?;
    }
    let [source, target] = found_accounts;
    let source = source.ok_or(Error::UnknownAccount)?;
    let target = target.ok_or(Error::UnknownAccount)?;
    let (debited, credited, left) = crate::proved::bank::move_money(source, target, amount)?;
    for index in order_accounts {
        match index {
            0 => transaction.save_accounts(branch, from, debited),
            _ => transaction.save_accounts(branch, to, credited),
        }
        .map_err(|_| Error::Unavailable)?;
    }
    transaction.commit().map_err(|_| Error::Aborted)?;
    Ok(left)
```

Everything is asked for before anything is reported missing, so which `missing` error a caller gets does not depend on the order of the keys.

## How it was verified

All **[verified]** on 2026-12-14, Windows 11, Rust 1.92.0, Z3 from winget.

```
cargo test --workspace          182 passed, 0 failed
cargo fmt --all --check         ok
cargo clippy --workspace --all-targets -- -D warnings      clean
cargo build -p pacto-core --target wasm32-unknown-unknown  ok
```

Goldens changed, all expected: the IR of `43_vault`, `44_teller`, `45_ledger`, `46_bank` (quota bounds, exceptions as a list, saves by name), seven prompts (the storage section, the new quota line), one proof script (`vault.login`, two more obligations).

**The generated code, run** against a shell that keeps the store in memory, can be told to fail, and records every key it is asked for: 7 passed.

| Case | Result |
| --- | --- |
| the five cases of phase 7 | unchanged |
| the store fails on a load | `Unavailable`, not `UnknownAccount`; nothing saved |
| transfer 10→20, then 20→10 | both ask for (1,10) then (1,20), to load and to save |

**Mutation.** 327 mutants: 243 refuted by the solver, 48 rejected before it, 36 accepted.

| Rule | Mutants it refutes |
| --- | --- |
| `E0560` (quota) | 7 |
| `E0570` (several writes) | 2 |
| `E0571` (write before an error) | 1 |
| `E0574` (result thrown away) | 0: no mutant renames a variable |

The two survivors that removed the `audit` call of `vault.login` are gone: they are `E0560` now. Six new survivors repeat a call the contract allows to repeat: `now` (no quota), a read of storage, and the two writes of `ledger.settle`, which leaves `several_writes` aside. Classified by reading the bodies.

**A real model.** Claude Haiku through `claude -p` on the 12 operations of `43_vault`, `44_teller` and `45_ledger`: 12 accepted, 8 on the first attempt, 4 on the second. These are the first attempts a real model has failed in this project, so the retry path has now run for real:

| Operation | First attempt refused for |
| --- | --- |
| `vault.login` | `E0802`: `audit(..)` as a statement |
| `ledger.lookup` | `E0802`: a two-value result returned as one |
| `ledger.post_all` | `E0802`: `let _ = second;` |
| `ledger.settle` | `E0574`: the result of `write_audit` named `_audit_ok` |

Three of the four are the subset of Rust a body may use, not a contract. The fourth is the new rule, and its retry is the evasion quoted above.

**Not verified.**
- Only Windows; CI has never run.
- No database. That key order avoids two transactions waiting on each other is the usual argument about lock ordering **[from memory]**; it holds only for a store that locks in the order it is asked, and only if every access to it goes through operations Pacto generated. Nothing here ran two transactions at once.
- The validation documents were not read, only their summaries.

## Decisions: pros and cons

| Decision | For | Against |
| --- | --- | --- |
| Exceptions by rule name, not by error code | A contract reads `several_writes`, not `E0570` | Two more words in the language, and existing contracts had to be rewritten |
| The least is owed on every path | Says "every attempt is recorded" | An operation that refuses early still has to use the effect; a contract that wants "only on success" cannot say so yet |
| `E0574` on the shape of the body | Cheap, no solver, catches the slip a model made | Evaded by `ok \|\| true`. It is a lint, and the report of a lint should not be read as a proof |
| Saves name loads | Removes a class of mistakes by removing the key | No way to create an entry; that needs its own clause |
| `Result` on every method of the shell | A failure is never read as "not there" | Every shell written against phase 7 has to change three signatures |
| Key order at run time | No analysis needed, works for any number of loads | A sort and an array per store per call; the guarantee depends on the store |

## Possibilities and evolution

- Prove that the result of a write reaches what the operation returns, instead of checking that it is named.
- A least owed only when outputs are returned (`quota: effect >= N when ok`, or similar).
- `creates` and `removes` clauses for stores.
- `ensures` on an atomic operation, over what was loaded and what is saved.
- A mutation operator that renames a variable to `_name`, so `E0574` is measured.
- Still open from earlier validations: a breakdown of the mutants rejected before the solver, the termination channel for secrets, `reveals` as an oracle, the differential test over bodies.

## What only an AI can exploit

- **[verified]** A model wrote `let _audit_ok = write_audit(..)`, was told exactly why it was refused, and produced a body that satisfies the letter of the rule in one retry. A rule on shape is something a model routes around faster than a person would. Rules meant for models have to be proofs.
- **[opinion]** Three of four first failures were the subset of Rust, not the contract. The prompt states the subset; a model still reaches for ordinary Rust. That is a cost of the design that only shows with a real generator.

## State

- Commit: local, not pushed.
- 46 valid specifications, 67 operations with a body, 1 atomic operation, 182 tests.
- New code: `E0574`. `E0560` now also covers a least that is not met.
- Syntax that changed: `non_atomic` takes a rule name; `saves` takes the name of a load.

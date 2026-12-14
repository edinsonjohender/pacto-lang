# Phase 2 report: entities with invariants

Pacto can now describe state. An entity is a record with conditions that hold for every value of it; an operation takes the state before and returns the state after. The `transfer` over two accounts that the original design used as its example is written, proved and run.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment.

## What was done

### In the language

```
entity Account
  balance: u64
  limit: u64 where value <= 1_000_000_000
  invariant: balance <= limit

op transfer(source: Account, target: Account, amount: u64 where value > 0) -> (from: Account, to: Account)
  uses: withdraw, deposit
  ensures: from.balance + to.balance == source.balance + target.balance
  ensures: from.balance == source.balance - amount
  ensures: from.limit == source.limit && to.limit == target.limit
  error: InsufficientBalance when source.balance < amount
  error: LimitExceeded when target.balance + amount > target.limit
```

| Rule | Error when broken |
| --- | --- |
| A contract names fields (`account.balance`); an entity as a whole is not a value | `E0203`, `E0214` |
| The conditions of an entity (the `where` of each field, and the invariants) are assumed for inputs and proved for outputs | `E0520` |
| A record passed to another operation must meet its conditions | `E0524` |
| Fields are integers or booleans; entities do not nest | `E0214` |
| An entity is not refined with `where` where it is used | `E0214` |

There is no mutation, no identity and no storage. "The account after" is a second value.

### In the verifier

An entity does not exist for the prover. In the IR a parameter that is an entity is one variable per field, named `parameter.field`, and the invariants are attached to the first of them as ordinary refinements. Everything downstream (proof obligations, counterexamples, hashes, prompts) already knew what to do with variables and refinements.

Inside a body, a record is a set of variables too. The symbolic executor learned:

- field access, a struct literal with `..rest`, and assignment to a field of a `let mut` record;
- a record as an argument, as a returned value, as one of several outputs of a call;
- a record as the value of an `if`, a `match` or a block;
- that a loop forgets every field it assigns, alone or with its whole record.

### In generated code

In a project, the struct has fields no code outside the generated crate can write:

```rust
/// invariant: balance <= limit
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Account {
    pub(crate) balance: u64,
    pub(crate) limit: u64,
}

impl Account {
    /// The only way to a `Account` from outside this crate: `None` unless its conditions hold.
    pub fn new(balance: u64, limit: u64) -> Option<Self> { ... }
    pub fn balance(&self) -> u64 { ... }
}
```

`new` evaluates the entity's conditions at run time through a small generated module, `guard`, that does contract arithmetic in checked 128-bit integers. A condition that cannot be evaluated (overflow of 128 bits, division by zero) counts as false.

This closes, for entities, the hole phase 1 left open: hand-written code could call proved code outside its assumptions. It does not close it for plain parameters; see below.

### Smaller changes

- `check --locked` now also compares each generated file with what the contracts produce today. Found while testing this phase: adding an entity left every operation valid and the generated file out of date, and the locked check passed.
- The message of `E0523` no longer says a condition "does not hold" when the real reason is that an error declared earlier applies.
- The syntax-tree golden files are gone. They changed with every field added to the tree (twice in two phases) and never showed anything the IR golden files did not.

## How it was verified

### Checks [verified]

```
fmt ok
clippy --workspace --all-targets -D warnings: Finished
build -p pacto-core --target wasm32-unknown-unknown: Finished
tests\compose.rs   10 passed; 0 failed
tests\cycle.rs     12 passed; 0 failed
tests\entities.rs   8 passed; 0 failed     (toolchain: Z3, rustc, cargo)
tests\hygiene.rs    2 passed; 0 failed
tests\judge.rs     14 passed; 0 failed
tests\loops.rs      8 passed; 0 failed
tests\project.rs   12 passed; 0 failed
tests\verify.rs    14 passed; 0 failed
tests\entities.rs   5 passed; 0 failed     (core, pure)
tests\frontend.rs   7 passed; 0 failed
tests\golden.rs     4 passed; 0 failed
tests\ir.rs         6 passed; 0 failed
tests\project.rs   13 passed; 0 failed
```

115 tests. 13 are new; one (the syntax-tree golden test) was removed.

### The existing language did not move [verified]

After the change, `git status` on the golden directory shows 17 new files (the IR, prompts and proof scripts of the two new specifications, and one new diagnostic) and no modified file other than the deleted syntax trees. The IR, the prompt and every proof script of the 40 earlier specifications are byte-identical. Flattening entities into variables is what made that possible.

### What the new tests establish [verified]

- A parameter that is an entity lowers to one variable per field, with the invariant on the first, over dotted names, with stable ids.
- Ten ways to misuse an entity in a contract are rejected, each with the expected code.
- An invariant of an input can be relied on: `account.limit - account.balance` is accepted with no underflow check, because `balance <= limit`.
- An invariant of an output has to be proved: returning `Account { balance: account.limit + 1, ..account }` fails with `after.balance <= after.limit` as the unproved goal.
- A record built from two unrelated numbers cannot be passed to an operation that takes an `Account` (`E0524`); inside `if balance <= limit && ...` it can.
- A record can be the value of an `if`; picking the wrong side fails the guarantee.
- **The proof cannot tell two entities with the same fields apart, and rustc can.** Returning an `Account` where a `Wallet` is declared passes the proof and is rejected with `E0540`. This is a real dependency on the second verifier, pinned by a test.
- A loop that increments `after.balance` does not let the body claim `after.balance == account.balance` afterwards, whether the field is assigned alone or through its whole record.
- In a built project, `Account::new(2000, 1000)` is `None` (invariant), `Account::new(5, 2_000_000_000)` is `None` (type of a field), a deposit returns `Ok(600)`, and a shell that writes `Account { balance: 2000, limit: 1000 }` does not compile: rustc says the fields are private.
- Adding an entity no operation uses leaves the plain check green and fails `check --locked` with `E0732` on `impl/src/accounts.rs`, until the next build.

### A bug found and fixed in this phase [verified by test, not by reverting]

Loops track the variables they assign by name. The name of `after.balance += 1` was recorded with the spaces the Rust printer puts around the dot, so it never matched the variable `after.balance`, and the field would have kept its value from before the loop: an unsound proof. I found it by reading the code before any test failed. The test above pins the correct behaviour; I did not revert the fix to watch the test fail.

### The verifier caught a mistake of mine [verified]

Writing a trial project, I declared `balance: money.Amount` (at most 1,000,000,000) and `limit: u64`, then a `transfer` whose only limit was `target.limit`. My body was correct for the contract as I meant it. The verifier refused it:

```
error[E0520]: guarantee not proved
  → `to.balance <= 1000000000` does not hold
  → counterexample: amount = 1, ..., target.balance = 1000000000, target.limit = 2^64-1, to.balance = 1000000001
```

The contract was unimplementable: it promised an `Account` in a case where no valid `Account` exists. This is the first time in the project that the verifier found an error nobody planted. It found it in a contract written by the author of the tool, not in code written by a model.

### A real model [verified, one run]

Claude Haiku through `claude -p`, no tools, the seven operations of the two new specifications, with the prompt as generated:

```
operations: 7, accepted: 7, first_attempt_rate: 1.0, mean_attempts: 1.0, mean_lines: 5.86, mean_verify_ms: 16.14
```

Two bodies worth reading. For `transfer` it ignored the two operations it was allowed to call and wrote the arithmetic directly, widening to `u128` for the limit check. For `restock`, specified as "add crates until the shelf holds the target", where my own fixture uses a loop with three invariants, it wrote no loop:

```rust
if shelf.on_hand >= target {
    return shelf;
}
let gap: u32 = target - shelf.on_hand;
let crates: u32 = (gap + crate_size - 1) / crate_size;
return Shelf { on_hand: shelf.on_hand + crates * crate_size, ..shelf };
```

The verifier proved it, including that none of that arithmetic overflows `u32`.

Still no proof failure by a real model, in any run of the project.

### Not verified

- Linux and macOS.
- The run-time checks against the proof. `guard` and the SMT translation are two implementations of the same contract semantics, and nothing compares them. A disagreement would mean a constructor that accepts what the proof assumed away, or the reverse. The tests cover four values.
- Entities with many fields. Every field is a variable in every query; I measured nothing beyond three fields.
- An entity declared in one module and used from another has no test of its own. I ran it once by hand in a trial project: two operations of a module `audit` taking and returning `accounts.Account`, one of them calling `accounts.open` and building `accounts::Account { .. }`; it built, compiled with cargo and passed `check --locked` (`ok: bank: 5 modules, 6 operations (6 implemented)`).

## Decisions: pros and cons

### State is a value

- For: nothing new to prove. An operation on state is still a function, verified alone, with a counterexample made of plain numbers.
- For: conservation laws are one line. `from.balance + to.balance == source.balance + target.balance` is the whole statement that a transfer creates no money.
- Against: there is no "the account". Two operations on the same account are related only by the caller threading the value through. Nothing stops a shell from using a stale copy; the struct is `Copy`.
- Against: an operation over a collection of accounts cannot be written. No collections.
- [opinion] This is the right first step and not the last one. Storage belongs with effects.

### Flattening instead of a record sort in the solver

- For: zero change to the prover, the scripts and existing contracts, shown by the unchanged golden files.
- Against: the proof is structural. It needs rustc to tell `Account` from `Wallet`. That is a soundness argument that spans two tools, which is weaker than one that lives in one.
- Against: no nesting. An entity inside an entity would need either real records or flattening to arbitrary depth.

### Run-time checks at the boundary

- For: the assumption "every `Account` meets its invariant" is now true by construction, not by trust in the shell.
- Against: only for entities. `fee(amount, rate)` with `amount: u64 where value <= 1_000_000_000` is still a plain `u64` parameter that the shell can call with anything. The template's handler still checks ranges by hand.
- Against: a second implementation of contract semantics (see Not verified).
- [opinion] The uniform answer is to make every refined type a checked type at the public surface of the generated crate. It changes the signature of every generated function, so it was left for the phase that redesigns that surface around effects.

### `Copy`, and one getter per field

- For: bodies stay simple (`..account`, no borrows), which matters for a generator and for the symbolic executor.
- Against: every entity is copied on every call. Irrelevant at two fields; not at two hundred.
- A field named `new` is rejected, because it would collide with the constructor. A field named like a Rust keyword is not checked for at all. [gap]

### Invariants live on the entity; nothing per operation

Dafny, by contrast, makes the invariant an ordinary predicate that each method mentions explicitly in its pre- and postcondition [reference R16]. Pacto attaches it to the type, as Verus, Creusot, SPARK and Eiffel do [references R18, R20, R23, R24].

- For: an operation cannot forget it.
- Against: an operation cannot suspend it either. There is no way to say "this intermediate value is allowed to be invalid", except by not giving it the entity's type. Inside a body that is exactly what happens: a record in a local variable is not checked until it is returned or passed on.

## How others solve the same problems

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| Invariant on a data type | Verus `#[verifier::type_invariant]` [R18]; Creusot's `Invariant` trait, "preserved across functions" [R20]; Prusti `#[invariant]`, behind a flag that is off by default [R21]; SPARK `Type_Invariant`, only on private types [R23]; Eiffel class invariants, "ensured by every creation procedure ... and maintained by every exported routine" [R24] | `invariant:` on an entity; assumed on inputs, proved on outputs |
| Invariant as a convention | Dafny's `Valid()` predicate, named in each method's contract [R16] | Not available: always attached to the type |
| A value restricted by a predicate | Dafny subset types and newtypes [R17]; Lean `Subtype`, whose constructor is "a pair of the value and the proof" [R25] | `type T = u64 where ...` for one value; an entity for several values related to each other |
| Before and after | Verus writes the pre-state of a `&mut` parameter as `old(x)` [R19] | Two parameters with two names. No `old`, because nothing is mutated |
| Checking invariants on values from outside the proof | Kani has a trait "to specify and check type safety invariants for a type" [R22] | A generated constructor that evaluates them |

SPARK's rule that a type invariant can only be put on a private type [R23] is the same design pressure that made the generated fields private here: an invariant means nothing if anyone can write the fields.

Not verified, stated as opinion: I believe none of those tools generates the run-time check from the same source as the proof obligation. I did not look for a source either way.

## Possibilities and evolution

- **Refined types checked at the boundary**, so the whole public surface of a generated crate is safe to call, not only the part that takes entities.
- **A differential test between `guard` and the SMT translation**: random values, the same condition evaluated both ways.
- **Nested entities and optional fields.**
- **Collections of entities**, which need quantifiers or bounded reasoning, and are the door to real programs.
- **Storage as an effect**: `load` and `store` operations whose contracts say what was read and written, so that "the account" exists somewhere.
- **Transitions as first-class contracts**: an entity that declares which changes are legal (`balance` may only decrease through `withdraw`), checked against every operation that returns it.

## What only an AI can exploit

Opinion throughout.

- **State as values removes the thing models are worst at.** A model reasoning about mutation has to keep track of what changed where. With before and after as two named values, the contract is an equation between them and the body is an expression. Haiku's `restock` shows the effect: given a specification that reads like a loop, it found the closed form and never needed an invariant.
- **The `where` lines in the prompt are the invariants, spelled out per parameter.** A person would find thirteen `where` lines above a ten-line function unreadable; the `transfer` generated in my trial project has exactly that. A model reads them as facts it may use and goals it must meet, which is what they are.
- **The contract author is now the weak point, and the tool can say so.** The one genuine catch of this phase was a contract that could not be implemented. A human review would probably have passed it: the types looked reasonable in isolation. This suggests the feedback loop that matters is not model-to-verifier but author-to-verifier, before any model is involved. Checking that a contract is implementable (some output satisfies it for every input) is a query the solver can attempt directly, and it is still listed as open.
- **A limit that is real, again:** 7 of 7 at the first attempt. Entities did not make the problems hard for a current model. They made the contracts harder to write correctly.

## State at the end of the phase

- 115 tests passing; clippy and formatting clean; the core still builds for wasm.
- 42 valid specifications, 53 operations; 7 handle entities.
- Commits local only; nothing pushed.
- Open, carried forward: plain refined parameters unchecked at the boundary; correction from a counterexample by a real model, still unobserved; implementability of a contract not checked.

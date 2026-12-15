# Core grammar (MVP)

Covers refined types, entities with invariants, operations and contracts, declared effects, secrets, quotas, capabilities and the layers of a project.

## Lexical structure

- Whitespace and line breaks carry no meaning.
- Comments: `//` to end of line.
- Identifiers: a letter or `_`, followed by letters, digits or `_`. Unicode letters are accepted.
- Integers: decimal digits, with optional `_` separators (`1_000_000`).
- Reserved words: `module type op where value uses requires ensures never error when true false`.
- Base types: `u8 u16 u32 u64 i8 i16 i32 i64 bool`.

## Syntax

```
file       := "module" IDENT item*
item       := type | list | entity | capability | store | op | extern_op | atomic_op | error_decl
name       := IDENT ("." IDENT)?               // `Amount`, or `money.Amount` from another module

type       := "type" IDENT "=" BASE ("scale" INTEGER)? ("where" expr)?   // `scale 3`: a unit in thousandths
type_ref   := (BASE | name) ("where" expr)?
list       := "type" IDENT "=" "list" "of" type_ref "max" INTEGER   // up to so many values: see "Lists"
error_decl := "error" IDENT                    // an entry of the project's error catalog

capability := "capability" IDENT               // something a caller has to hold

entity     := "entity" IDENT field+ invariant*
field      := IDENT ":" type_ref               // an integer, a boolean or another entity
invariant  := "invariant" ":" expr             // over the field names

op         := "op" IDENT "(" params? ")" "->" "(" params ")" clause*
extern_op  := "extern" op                      // a contract the shell implements
wrapping_op := "wrapping" op                   // over machine words: see "Wrapping operations"
params     := param ("," param)*
param      := IDENT ":" "secret"? type_ref     // also the form of an entity's field

clause     := "uses" ":" name ("," name)*
            | "effects" ":" EFFECT ("," EFFECT)*
            | "quota" ":" bound ("," bound)*
            | "non_atomic" ":" excuse ("," excuse)*
            | "observes" ":" IDENT ("," IDENT)* "=" name "(" (expr ("," expr)*)? ")"
bound      := EFFECT ("<=" | ">=") INTEGER
excuse     := ("several_writes" | "write_before_error") STRING   // the rule left aside, and a reason in double quotes, on one line
            | "needs" ":" name ("," name)*
            | "grants" ":" name ("," name)*
            | "requires" ":" expr
            | "reveals" ":" expr
            | "ensures" ":" expr
            | "never" ":" expr
            | "error" ":" IDENT "when" expr

expr       := implies
implies    := or ("==>" implies)?              // right-associative
or         := and ("||" and)*
and        := cmp ("&&" cmp)*
cmp        := bitor (("==" | "!=" | "<" | "<=" | ">" | ">=") bitor)?
bitor      := bitxor ("|" bitxor)*             // the five levels of bits exist only in a wrapping op,
bitxor     := bitand ("^" bitand)*             // and bind as they do in Rust
bitand     := shift ("&" shift)*
shift      := sum (("<<" | ">>") sum)*
sum        := prod (("+" | "-") prod)*
prod       := unary (("*" | "/" | "%") unary)*
unary      := ("!" | "-") unary | atom
atom       := INTEGER | DECIMAL | "true" | "false" | "value" | IDENT ("." IDENT)* | "(" expr ")"
            | "truncate" "(" expr "," INTEGER ")"     // DECIMAL: digits "." digits
            | "round" "(" expr "," INTEGER ")"        // to that many decimals, to the nearest
            | "round" "(" expr "/" expr ")"           // a quotient to the nearest whole number
            | "len" "(" name ")"                      // how many values a list holds
            | name "[" expr "]" ("." IDENT)*          // what it holds at a position, or a field of it
            | fold "(" IDENT "in" sum ".." sum ("where" expr)? ":" expr ")"
fold       := "all" | "any" | "sum" | "count"         // over the positions from the first up to, not including, the second
                                               // `account.balance`: a field of a parameter that is an entity
```

## Canonical form

- Clauses go in this order: `uses`, `requires`, `ensures`, `never`, `error`. Any other order is error `E0103`.
- Every output is named, even a single one: `-> (f: u64)`.
- A refinement always names its subject as `value`: `u64 where value > 0`.

## Semantics

**Contract arithmetic.** Inside a contract, integers are mathematical integers: they do not overflow. `a + b == c` means exactly that. The implementation does use machine integers, and the verifier demands a proof that no operation overflows.

**Division.** `/` and `%` truncate toward zero, as in Rust. `round(a / b)` is the same quotient to the nearest whole number instead, and a half goes away from zero: `round(7 / 2)` is 4, `round(-7 / 2)` is -4, `round(1 / 3)` is 0. It takes a division and nothing else; `round` is a word only before `(`. A divisor that may be zero in a contract, rounded or not, is error `E0502`. Rust has no such operator: a body writes it out, `(a + b / 2) / b` for values that are not negative, and the verifier proves it is the same number.

**Wide intermediates.** Contracts have no size. A body has `u128` and `i128` for what is too large for 64 bits on the way to a result that fits, with exactly the values Rust gives them: `u128` up to 2^128-1, so the product of any two `u64` fits.

**Wrapping operations.** Everything above is about mathematical integers. A `wrapping op` is about machine words instead, for the code where overflow is the point: hashes, checksums, generators of numbers.

```
wrapping op next(state: u64 where value != 0) -> (after: u64 where value != 0, number: u64)
  ensures: number == after * 2685821657736338717
```

- In its contract every integer is an unsigned word of the width of its type. `+ - *` wrap at that width; `/` and `%` are unsigned; `^ & | << >>` are the operators on bits. Where two widths meet, the narrower is extended with zeros and the result has the wider one; a shift keeps the width of what is shifted, and by that width or more it gives zero. A literal takes the width of what it meets, or a wider one if it does not fit: `r < 300` on a byte compares with 300, and is always true.
- In its body, plain `+ - *` must still be proved free of overflow, as anywhere (`E0522`): where wrapping is meant the body says `wrapping_add`, `wrapping_sub`, `wrapping_mul`. A shift must be proved to be by less than the width. `as` to a narrower unsigned type keeps the low bits and needs no proof. No loops.
- It is a function of its inputs and nothing else: no effects, no capabilities, no secrets, unsigned integers and booleans only, and it calls only wrapping operations (`E0217`).
- What it asks of its inputs (`where`, `requires`, the condition of an `error`) is written with names, constants, comparisons and logic, nothing that computes (`E0217`). That is what lets an operation over integers call it: such conditions mean the same on both sides.
- An operation over integers that lists one under `uses` knows of its promises only the clauses of that same plain kind. `ensures: pick < n` crosses; `ensures: number == after * 2685821657736338717` is proved, and stays inside. `pacto prompt` shows the caller exactly what crosses.
- The bit operators anywhere else are `E0216`.

The two kinds of operation are proved in different theories of the solver, bit-vectors and integers, and no proof mixes them.

**Decimals.** `type Food = u64 scale 3` is a `u64` that counts thousandths. There is no decimal number underneath: `1.250` at scale 3 is the integer 1250, in the proof, in the prompt and in Rust. The scale is a rule on the text of a contract, checked before anything else (`E0215`):

- A literal with a point has as many decimals as it shows: `1.250` has scale 3, `1.25` scale 2. A whole number has scale 0. Zero fits every scale.
- `+`, `-`, `%` and comparisons need the same scale on both sides.
- `*` gives the sum of the scales and `/` their difference, which cannot be negative.
- `truncate(x, N)` brings `x` to scale N, toward zero: a division by a power of ten when N is smaller, a product when it is larger. It is the only way to change a scale, so every rounding is written down.
- `round(x, N)` does the same to the nearest, a half away from zero. To more decimals the two are the same product.
- At most 18 decimals. A point is part of a number only between two digits; `account.balance` is still a field.

What the generator and the verifier see is the contract after this: `taken == truncate(food * rate, 3)` reaches them as `taken == food * rate / 1000`.

**Refined types.** `type Amount = u64 where value > 0` is `u64` plus a condition. On an input, the condition is an assumption for the implementation and an obligation for the caller. On an output, it is an obligation for the implementation.

**Entities.** An entity is a record: named fields and conditions that hold for every value of it. State is a value: an operation that changes an account takes the account before and returns the account after, and its contract relates the two (`after.balance == account.balance - amount`). There is no mutation, no identity and no storage.

- A parameter whose type is an entity stands for one variable per field, named `parameter.field`. A contract always names fields; an entity as a whole cannot be compared or computed with (`E0214`).
- A field can be another entity, of this module or of another. Its fields are then variables of the outer one, to any depth: `ant.task.kind`. The conditions of the entity inside hold wherever the outer one does, and an invariant of the outer one can name the fields of the one inside (`invariant: carrying ==> task.kind == 2`). In Rust it is a record inside a record, read, assigned and passed as such: `ant.task`, `after.task.left = 0`, `Ant { task: Task { kind: 0, left: 0 }, ..ant }`. An entity cannot hold itself, directly or through others (`E0214`), and a field that is an entity takes no `where` and no `secret`: they go on the fields of the entity inside.
- The conditions of an entity are the `where` of each field and its `invariant` lines. On an input they are assumed. On an output they must be proved, together with `ensures`.
- An entity cannot be refined with `where` at the point of use; say it with `requires`.
- Fields are integers or booleans. Entities do not nest.

**`uses`.** The operations of the module the implementation may call. Calling anything else is error `E0412`. The caller is verified against the contract of the callee and nothing else: it must prove the callee's `requires` and input refinements at every call (`E0524`), and may assume its `ensures`. Recursion, direct or indirect, is error `E0207`.

**`requires`.** A condition on the inputs. Obligation for the caller; assumption for the implementation. It cannot name outputs.

**`error: E when c`.** The operation returns error `E` exactly when `c` holds and no error condition declared before it holds. `c` can only name inputs. If none holds, the operation returns its outputs.

**`ensures`.** A condition on inputs and outputs that holds whenever the operation returns outputs.

**`never`.** A condition on inputs and outputs that holds in no return of outputs. It is equivalent to ensuring its negation; it exists so the intent is written as a prohibition and gets its own error code (`E0521`).

**What is not declared.** Any behaviour the contracts do not fix is freedom for the implementation.

## Projects

A project is a directory with a `pacto.toml` and one module per file under `contracts/`. `pacto init` creates one.

| Path | Owner | Contents |
| --- | --- | --- |
| `pacto.toml` | human | Name, version, generator and limits |
| `contracts/` | human | One module per file. Module names are unique across the project (`E0210`) |
| `contracts/shared/` | human | Modules meant to be used by others |
| `contracts/errors/` | human | The error catalog: the only place where `error Name` may appear (`E0211`) |
| `impl/` | Pacto | The generated Rust crate. Editing it by hand is an error (`E0731`) |
| `impl/src/proved/` | Pacto | What the verifier accepted, as it was proved. Not reachable from outside the crate |
| `impl/src/<module>.rs` | Pacto | The public surface: each operation evaluates its `where` and `requires` on the inputs and answers `Error::Rejected` for a call outside the contract, then runs the proved code |
| `shell/` | human | Ordinary Rust that calls `impl` and implements its hosts. Not verified |
| `pacto.lock` | Pacto | For each operation, the hash of its contract and of its accepted body; for each generated file, its hash. Committed |
| `.pacto/` | Pacto | Attempts and metrics. Not committed |

Rules that hold only in a project:

- **Names across modules are always qualified.** A module names a type or an operation of another module as `module.name`. There is no import statement and no wildcard: every use says where the thing comes from. In the generated Rust the same call is `module::name(..)`.
- **Errors come from the catalog.** An operation may only return errors declared with `error Name` under `contracts/errors/` (`E0209`). The generated crate has one `errors::Error` enum with a stable `code()` for each, and every operation's own error enum converts into it. A lone `.pacto` file outside a project has no catalog and declares its errors where it uses them.
- **Shared definitions are not repeated.** A refined type with the same base and the same refinement as one under `shared/`, or an operation with the same contract as one under `shared/` once parameter names are ignored, is rejected (`E0213`).
- **Contracts have size limits.** Lines per contract file and operations per module, set in `pacto.toml` (`E0611`).
- **A changed contract makes its dependents stale.** The hash of an operation covers the contracts of everything it uses and the shared types it names, so no version numbers are needed: `pacto check --locked` fails (`E0732`) until `pacto build` proves the affected operations again. `--locked` also proves again every implementation in place, so a lock edited by hand together with the code does not pass.
- **No secrets in the repository.** `pacto check` fails on strings shaped like credentials (`E0810`), on values in `.env.example`, and on a `.env` that git does not ignore (`E0811`). This is a lint on shapes, not a proof.

`pacto map` prints the project as an agent should read it: modules, types, the error catalog, and every operation with its signature, its contract, what it uses, what uses it and whether it is implemented. It never shows a body.

## Effects

An operation is pure unless it says otherwise. The outside world enters a project as **external operations**: contracts with no implementation, which the shell provides.

```
extern op now() -> (seconds: u64 where value <= 4_000_000_000)
  effects: time

op is_expired(issued: u64, ttl: u64) -> (expired: bool)
  uses: now
  effects: time
```

- The effects are a fixed list: `time`, `random`, `network`, `files`, `storage`, `secrets`, `log`.
- An external operation declares the effect it stands for. It has no `uses`, no `reveals` and no `error`: a failure is one of its outputs.
- Every other operation declares **exactly** the effects of the operations it uses, no fewer and no more (`E0420`). Since a body can only call what `uses` lists, an operation with no `effects` line touches nothing.
- In Rust, an operation with effects takes the host as its first parameter and passes it on: `now(host)`. Generated code has no other way out.
- Nothing is assumed about an external operation beyond its contract. Two calls are two values.
- The generated crate checks every result the host returns against that contract before proved code sees it, and stops if it does not hold.

## Reading and writing storage

`storage` is used for reading or for writing, and the contract can say which:

```
extern op read_entry(id: u32) -> (found: bool, amount: u64)
  effects: storage(read)

extern op write_entry(id: u32, amount: u64) -> (saved: bool)
  effects: storage(write)
```

- On an external operation, `storage` with nothing after it means `storage(write)`.
- An operation with a body writes if something it uses writes. It may say `storage`, or the one of `storage(read)` and `storage(write)` that is true; the other is `E0420`.
- `quota` and the layers of `pacto.toml` still speak of `storage` as one effect.

An operation that writes is held to two things, proved for every input:

- **At most one write in a call** (`E0570`). With two, the second can fail and leave the first in place. A write in each branch of an `if` is one write. A write inside a loop cannot be counted.
- **No write on a path that returns an error** (`E0571`). The caller would be told the operation failed, and something changed.

A call to an operation that writes counts as one write. A call to one that is `non_atomic` cannot be counted as one.

### Taking the risk on purpose

```
op settle(id: u32, amount: u64) -> (saved: bool)
  uses: write_entry, write_audit
  effects: storage(write)
  non_atomic: several_writes "the audit record is advisory; an entry without one is repaired by the nightly job"
```

- Each of the two rules has its own exception: `several_writes` leaves `E0570` aside and `write_before_error` leaves `E0571` aside. Leaving one aside says nothing about the other; both can be written, separated by a comma.
- The reason is required (`E0450`), and so is something to excuse: an operation that does not write cannot say it.
- It is a clause of the contract. Nothing in a body can silence the two rules.
- `pacto check` lists every `non_atomic` with its reason: the one place to read what was left without the guarantee, and why.
- If the accepted body does nothing an exception would excuse, the proof says that exception is not needed (`W0572`, a note). `pacto check --locked` repeats it.
- The reason is part of the prompt, so whoever writes the body knows there is no guarantee to keep.

A project can lower the two rules from errors to notes:

```toml
[atomicity]
level = "warn"    # "deny" is the default
```

With `warn` the body is accepted and the finding is reported as a note with its counterexample.

### The result of a write

A call that writes returns something, and the operation has to listen to it (`E0574`). This is proved, not read off the shape of the body: the body is run twice in one formula with two different answers from that call and everything else equal. If how the call ends, what it returns, and which operations with effects it then calls and with what are the same in both runs, the answer was thrown away. `let _ok = write(..)` is refused, and so is `let ok = write(..); ok || true`.

- A callee whose contract leaves one possible result has nothing to listen to, and is not asked about.
- A call inside a loop is not asked about: what a loop assigns is replaced by "any turn of the loop", so nothing can be followed from it. Such a write is `E0570` unless `several_writes` is left aside.
- Listening is not the same as doing the right thing with the answer. `!ok` passes.

### What the outside answered

A contract can give a name to the answer of one call to an external operation, and then say what the operation does with it:

```
op is_expired(issued: u64 where value <= 4_000_000_000, ttl: u64 where value <= 86_400) -> (expired: bool)
  uses: now
  effects: time
  observes: at = now()
  ensures: expired == (at - issued > ttl)

op withdraw(account: u32, amount: u64 where value > 0 && value <= 1_000_000_000) -> (done: bool, left: u64 where value <= 1_000_000_000)
  uses: read_balance, write_balance
  effects: storage
  observes: found, balance = read_balance(account)
  observes: saved = write_balance(account, balance - amount)
  ensures: done == (found && balance >= amount && saved)
```

- One name per result of the external operation, in order. The names can be used in `ensures`, `never` and `error ... when`, and in the arguments of a later `observes`. Not in `requires`: nothing was answered before the call.
- The names carry the types and the `where` of the external operation's outputs, which are assumed. That is the trust placed in the shell, the same as for any `extern`.
- The body may call the observed operation at most once on any path, with exactly the arguments written in the contract, and not inside a loop (`E0580`).
- An operation can be observed more than once. The first `observes` of it names its first call on a path, the second its second, and so on; the body may make as many calls as the contract names, each with the arguments of its own line. `observes: start = now()` and `observes: end = now()` name two readings of the clock, in the order they are made.
- Where the body makes the call, the name is its answer. On a path where it does not, the name stands for any value: a clause that depends on it there cannot be proved, and one that does not is unaffected. In `withdraw`, a path that returns before writing proves `done == (... && saved)` only because the rest of the conjunction is already false.
- A caller of `is_expired` knows the same contract with `at` standing for some answer of `now`: only what the contract of `now` promises about it.
- What is observed is public. A secret result cannot be named, and neither can an entity (`E0470`).
- Only external operations can be observed: the answer of an operation with a body cannot be named.

What none of this gives: a transaction. One write that fails is still a failed write, two operations called one after the other by the shell are two writes, and nothing is said about two callers at once.

## Stores and atomic operations

A store is a collection of entities, each found by its key. The shell keeps it; the contract says what it holds and who may open a transaction on it.

```
store      := "store" IDENT "(" params ")" "->" name "needs" ":" name ("," name)*
atomic_op  := "atomic" "op" IDENT "(" params? ")" "->" "(" params? ")" atomic_clause*
atomic_clause := "needs" ":" name ("," name)*
               | "requires" ":" expr
               | "loads" ":" IDENT "=" IDENT "(" IDENT ("," IDENT)* ")" ("," ...)*
               | "runs" ":" name "(" IDENT ("," IDENT)* ")" "->" "(" IDENT ("," IDENT)* ")"
               | "saves" ":" IDENT "=" IDENT ("," ...)*          // what was loaded = a result of `runs`
               | "error" ":" IDENT "when" "missing" IDENT
```

`store`, `atomic`, `loads`, `runs`, `saves` and `missing` are words only in these positions; elsewhere they are ordinary names.

```
store accounts(branch: u16, number: u32) -> Account
  needs: Teller

atomic op transfer(branch: u16, from: u32, to: u32, amount: u64) -> (left: u64)
  needs: Teller
  requires: amount > 0
  requires: from != to
  loads: source = accounts(branch, from), target = accounts(branch, to)
  runs: move_money(source, target, amount) -> (debited, credited, left)
  saves: source = debited, target = credited
  error: UnknownAccount when missing source
  error: UnknownAccount when missing target
```

An atomic operation has no body and no generator writes one: Pacto writes it whole. It opens a transaction, loads, runs one proved operation, saves, and commits. Every error is returned before the first save, so there is nothing to prove about its shape.

A save names what was loaded, not a key: `source = debited` puts `debited` where `source` came from. There is no key to get wrong and no entry is written that was not read first. Which result replaces which entry is still what the contract states: `source = credited` is accepted, and reads as what it is.

Entries of one store are asked for, and saved, in the order of their keys, whatever the order of the arguments; stores are taken in the order of their names. Two transfers between the same two accounts in opposite directions ask for the same entry first.

Checked on the contract (`E0460`, `E0430`):

- The key of a store is one or more plain values. Keys and arguments are inputs of the atomic operation.
- `runs` names exactly one operation with a body, no effects and no `grants`.
- Everything loaded has exactly one `error: Name when missing it`. The error is in the project's catalog.
- Every entity `runs` returns is saved exactly once, in place of something loaded from a store of that entity, and nothing loaded is replaced twice. Its plain results may be returned as outputs.
- A store declares `needs`, and an atomic operation holds what its stores and the operation it runs need.
- In a layer that lists its effects, an atomic operation counts as `storage` (`E0440`).

Proved for every input, with a counterexample:

| What | Code |
| --- | --- |
| Two loads of one store never have equal keys | `E0573` |
| The operation it runs is called inside its `requires` and refined types, given the inputs and the invariants of what was loaded | `E0524` |
| Some input satisfies the contract | `E0501` |

The shell implements, per module with stores, `Stores` (`begin`) and `Transaction`:

| Method | Answers | Becomes |
| --- | --- | --- |
| `load_<store>(key..)` | `Ok(Some(entity))`, `Ok(None)` when nothing is there, `Err(StoreFailure)` when the store could not answer | the declared `missing` error for `Ok(None)`; `Unavailable` for `Err` |
| `save_<store>(key.., value)` | `Ok(())` or `Err(StoreFailure)` | `Unavailable` for `Err` |
| `commit()` | `Ok(())` or `Err(StoreFailure)` | `Aborted` for `Err` |

A transaction dropped without `commit` leaves the stores as they were. `Unavailable` and `Aborted` are errors the surface adds; neither can be mistaken for an entry that is not there.

Not covered: what two transactions do to each other is the store's isolation, not something a contract states, and the order of keys only helps a store that locks in the order it is asked; an entry cannot be created or deleted, only replaced; an atomic operation runs one operation and cannot call a host.

## Quotas

`quota: storage <= 2` says that one call of the operation uses the effect at most that many times. `quota: log >= 1` says that it uses it at least that many times, however the call ends: with outputs or with an error. Both can be given for one effect. The verifier proves them for every input (`E0560`), counting along each path: two branches with one call each use one.

```
op login(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  uses: check_pin, now, audit
  effects: time, log
  quota: log >= 1, log <= 1       // every attempt is audited, once
```

For the most:

- A call to an external operation with the effect counts one.
- A call to another operation with the effect counts its whole quota. If it has none, the caller's quota cannot be proved.
- A call inside a loop cannot be counted.

For the least, what is not known counts as none: a call inside a loop, and a call to an operation that promises no least. A call to an external operation counts one, and a call to an operation with `>= N` counts N.

This is the only budget Pacto proves. Time and memory are not modelled.

## Capabilities

```
capability Session

op login(pin: secret u32, stored: secret u32) -> (attempts_left: u8)
  grants: Session
  error: WrongPin when pin != stored

op withdraw(account: u32, amount: u64) -> (done: bool)
  needs: Session
```

- `needs` says what a caller must hold. An operation that uses one that needs a capability declares the same `needs` (`E0430`), so there is no way around it through another operation.
- `grants` says the capability is handed out when the operation returns outputs, never when it returns an error. An operation that grants one has an `error` clause or needs a capability itself; otherwise it would hand it to every caller (`E0430`).
- In the generated crate a capability is a type whose only constructor is private to the crate. The public entry of an operation that needs it takes a reference to it; the entry of one that grants it returns it next to the outputs. Hand-written code that never got one cannot call the operation: it does not compile.
- A capability is not tied to a subject or to a time. Whoever holds it can use it as often as they like.

## Layers

`pacto.toml` may declare the architecture of a project:

```toml
[[layer]]
name = "core"
modules = ["money", "auth"]
effects = []                  # what its operations may touch; leave out to allow anything

[[layer]]
name = "services"
modules = ["teller"]
uses = ["core", "ports"]      # the layers it may depend on
effects = ["storage"]
```

- Once a layer is declared, every module with code belongs to exactly one.
- A module depends on another when it names one of its operations, types, entities or capabilities. That is allowed inside a layer and towards the layers listed under `uses`; anything else is `E0440`, reported on the name in the contract.
- An operation may only have the effects its layer allows.
- Layers may not depend on each other in a circle.
- With or without layers, a module under `shared/` depends only on modules under `shared/`.

## Secrets

`secret` marks a value that must not influence anything public. `reveals` states what may be learned about the secrets anyway.

```
op check_pin(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  reveals: pin == stored
  ensures: left == 2 - tries
  error: WrongPin when pin != stored
```

The verifier proves, for every implementation (`E0550`): take two runs with the same public inputs, different secrets, and the same value for every `reveals` expression. Then

- every output not marked `secret` is the same,
- the same error is returned, or none in both,
- every external operation is called in both runs or in neither, with the same public arguments.

What this does and does not cover:

- It covers values, including what leaks through control flow (`if secret { 3 } else { 4 }`).
- A public result of an external operation is taken to be public, whatever was passed to it. Marking it is the author's decision.
- It does not cover time, memory or anything else outside the values of the program.
- An operation that handles secrets may not contain loops.
- A caller is proved from what its callee may reveal; to pass that on, the caller declares it too.

In a project a secret crosses the public surface as `Secret<T>`: no `Display`, a `Debug` that prints `[secret]`, and one method, `expose`, to read it from hand-written code.

What the proof of a body cannot see is decided on the contract (`E0550`):

- A secret input has no `where`, by itself or through its type, and no `requires` mentions it. A call that breaks a precondition is refused before proved code runs, and the refusal is public. State the condition as an `error` and name it in `reveals`.
- An external operation that receives a secret and returns something public says with `reveals` what that may show, or marks the output `secret`. Nothing can prove what a host does with a secret; the contract makes the trust visible, and every caller then has to declare the same `reveals`.
- A secret is a secret wherever it comes from: an operation with no secret input that gets one back from a call is held to the same proof.
- A call to any operation with effects counts as reaching the outside, not only a call to an external one: whether it is made, and every argument not marked secret, must not depend on a secret.

Still trusted, not proved: that a host does not keep a secret it was handed and return it later through another operation, and how many times a caller asks for what `reveals` allows.

## Lists

```
entity Batch
  age: u64
  count: u32

type Brood = list of Batch max 16

op how_many(brood: Brood) -> (total: u64)
  ensures: total == sum(i in 0 .. len(brood): brood[i].count)

op leave(brood: Brood, n: u64) -> (after: Brood, gone: u64)
  requires: n <= len(brood)
  ensures: len(after) == len(brood) - n
  ensures: all(i in 0 .. len(after): after[i].age == brood[i + n].age && after[i].count == brood[i + n].count)
  ensures: gone == sum(i in 0 .. n: brood[i].count)
```

- `list of T max N` is up to N values of `T`, in order; `T` is an integer or boolean type, with its `where`, or an entity. N is between 1 and 1024. `list`, `of`, `max`, `len`, `in`, `all`, `any`, `sum` and `count` are words only where the grammar expects them.
- A contract reads a list with `len(x)`, with a position `x[i]` or `x[i].field`, and with the four bounded forms. `all` and `any` are conditions; `sum` adds a number and `count` counts a condition, over the positions of the range that pass the `where`. The name of the position exists only inside the form, and the form has to read some list at it. There is no quantifier over anything else.
- **A list is not one value to the verifier.** It is a length and, for each plain value it holds, one array: every position at once. Reading at a position is one read and writing is one write, whatever the position and whatever N. `all` and `any` are one formula with a quantifier over the position; `sum` and `count` are a total the solver knows by its definition, one position at a time, and by a few facts true of every total that it is told. Nothing in a proof is as long as the list.
- What the type says of a value (`where`, the invariants of an entity) holds at the positions below the length. **A position at or past the length reads as zero, or false**, in a contract; reading it is not an error there. In a body it is: every position read or written must be proved to be below the length, and every `push` to find room (`E0522`).
- A list is a parameter or a result of an ordinary operation. It is not a field of an entity, it is not held in a store, and `extern`, `wrapping` and `atomic` operations do not take one. Two lists are not compared with `==`: say `len(a) == len(b)` and `all`. All of these are `E0218`.
- In Rust a list is a type Pacto generates, with a fixed number of places and no allocation: `Name::new()`, `.len()`, `x[i]` to read and to write, and `.push(value)`. It is copied like a number, so "the list before" and "the list after" are two values, as with entities.
- A loop over a list says in its invariant, with the same forms, what holds of the positions already visited. A loop that changes a list in place also says that the others are as they were.
- **Cost.** It does not depend on N: the brood example is proved in the same time at 16, at 1024 and, with the limit lifted in a test, at a million. What is paid instead is that a question about every position is not always settled. A wrong body gets a counterexample when the solver can build one, and "did not conclude" (`E0530`) when it cannot, naming the conditions of the invariant or guarantee that were left open when it was asked them one at a time; a right body may also get it, if what it relies on is none of the facts the solver was told. Questions that add up a list are asked in turns, with more said each time, each query in a solver process of its own after the first turn, so one that is left open costs about eleven seconds.
- **Why 1024.** The limit is the Rust a list becomes, not the proof: its values are held in place and it is copied like a number, and at 4096 a call chain three deep overflows the stack of a debug build.

## Loops in generated bodies

A body may use `while` loops. The generator states, in doc comments right above the loop, what the verifier may assume about it:

```rust
let mut side: u64 = 0;
/// invariant: side * side <= area && side <= 1000
/// decreases: area - side * side
while (side + 1) * (side + 1) <= area {
    side += 1;
}
side
```

Annotations are contract expressions (mathematical integers) over the inputs and the local variables in scope. The invariant must hold when the loop is reached (`E0525`) and after every turn (`E0526`). `decreases` must be non-negative while the loop runs and strictly smaller after every turn (`E0527`). After the loop the verifier knows only the invariant and that the condition is false.

### A step for the solver

```rust
/// assert: start + j == len(brood)
let last: usize = j;
```

`/// assert: <condition>`, in the same syntax, is proved from what is known at that point (`E0528`, with a counterexample) and known from there on. It changes nothing the code does and cannot make a wrong body pass: it only gives the solver a fact it did not go looking for. It goes above a `let`, a `while`, an `if`, a `return` or a final value that is a name or a tuple; above an assignment or a call Rust does not take a doc comment, and Pacto says so (`E0802`).

## Mapping to Rust

| Pacto | Rust |
| --- | --- |
| `op f(a: u64) -> (r: u64)` | `fn f(a: u64) -> u64` |
| `op f(a: u64) -> (q: u64, r: u64)` | `fn f(a: u64) -> (u64, u64)` |
| operation with `error` clauses | `fn f(..) -> Result<T, FError>`, with a generated `enum FError` |
| `type Amount = u64 where ...` | `u64`; the refinement lives only in the verifier |
| `entity Account` with fields | `struct Account`, `Copy`; a parameter of that type is passed by value |

In a project, the fields of the generated struct are private to the generated crate. Code outside it reads them through one method per field and builds a value only through `Account::new(..) -> Option<Account>`, which evaluates the conditions of the entity at run time. The proof covers the generated code; the constructor covers the values that code receives from outside.

A body reads a field as `account.balance`, builds a value with `Account { balance: .., ..account }`, and may assign to a field of a `let mut` record. A record can be the value of an `if`, a `match` or a block. It has no methods.

The error enum is named after the operation in PascalCase followed by `Error`.

## Stable identifiers

Every node of the specification has an identifier that does not depend on its position in the file:

```
payments                       module
payments.fee                   operation
payments.fee.amount            parameter
payments.fee.amount.where.0    first refinement of the parameter
accounts.Account               entity
accounts.Account.invariant.0   first invariant of the entity
accounts.debit.account.balance field of a parameter that is an entity
accounts.debit.account.invariant.0   the invariant, as it applies to that parameter
payments.fee.requires.0        first `requires` clause
payments.fee.ensures.1         second `ensures` clause
payments.debit.error.InsufficientBalance
```

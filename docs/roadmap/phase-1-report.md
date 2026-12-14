# Phase 1 report: projects

Pacto understood one file. It now understands a project: several modules that name each other, a single error catalog, generated code with an owner, a lock that says what was proved, and a map for an agent to read. A real agent extended a project using only the MCP tools.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment.

## What was done

### In the language

| Addition | Example | Error when broken |
| --- | --- | --- |
| Names qualified by module, for types and for `uses` | `balance: money.Amount`, `uses: money.fee` | `E0206`, `E0201` |
| Error catalog entries | `error InsufficientBalance` | `E0209` not in the catalog, `E0211` declared outside `errors/` |
| Dependency cycles across modules | `a.first` uses `b.second` uses `a.first` | `E0207` |
| Unique module names | two files with `module money` | `E0210` |
| No repeating a shared definition | a type or contract identical to one under `shared/` | `E0213` |
| Size limits on contracts | lines per file, operations per module | `E0611` |

There is no import statement. A name from another module is always written in full.

### In the toolchain

| Addition | What it does |
| --- | --- |
| `pacto.toml` | Name, version, generator, and every limit. Unknown keys are an error |
| `pacto init <dir>` | Creates the skeleton and builds it: a new project passes `check --locked` and runs |
| `pacto check <dir>` | Contracts, generated files against the lock, secrets. `--locked` also requires every implementation to be present, current, and to pass its proof again |
| `pacto build <dir>` | Keeps what is still valid, generates what is not, writes `impl/` and `pacto.lock` only if every operation is accepted, then runs `cargo check` on the generated crate |
| `pacto map <dir>` | Modules, types, errors, each operation with contract, `uses`, `used by` and status. No bodies |
| `pacto.lock` | Per operation: contract hash, body hash, generator, attempts. Per generated file: hash |
| Generated crate | One Rust module per contract module, `errors::Error` with a stable `code()`, a conversion from each operation's own error enum |
| Secrets lint | Credential shapes, values in `.env.example`, a `.env` git does not ignore |
| MCP | New tool `map`; the others accept a project directory and operation ids of the form `module.operation` |

The pure parts are in the core (`world.rs`, `project.rs`, `map.rs`, additions to `rustgen.rs`): compiling a project takes texts and returns an IR, with no file access. Reading the tree, the lock, cargo and the lint are in the adapter.

## How it was verified

### Checks [verified]

```
fmt ok
clippy --workspace --all-targets -D warnings: Finished
build -p pacto-core --target wasm32-unknown-unknown: Finished
tests\compose.rs   ok. 10 passed; 0 failed
tests\cycle.rs     ok. 12 passed; 0 failed
tests\hygiene.rs   ok. 2 passed; 0 failed
tests\judge.rs     ok. 14 passed; 0 failed
tests\loops.rs     ok. 8 passed; 0 failed
tests\project.rs   ok. 12 passed; 0 failed     (toolchain, on disk)
tests\verify.rs    ok. 14 passed; 0 failed
tests\frontend.rs  ok. 7 passed; 0 failed
tests\golden.rs    ok. 5 passed; 0 failed
tests\ir.rs        ok. 6 passed; 0 failed
tests\project.rs   ok. 13 passed; 0 failed     (core, pure)
```

103 tests, 25 of them new. The new code stays inside the limits of phase 0: clippy reports no function over 40 lines and the file-length test passes.

### What the new tests establish [verified]

Each line is a test that passes; the name of the test is the claim.

Core, without a solver or a disk:

- A type and an operation of another module are resolved, and the alias is inlined in the operation that uses it.
- A name from a module that does not exist is rejected, and the error names the file it is in.
- A cycle across two modules is rejected in both files.
- An operation can only return errors of the catalog; a lone file outside a project is not restricted.
- `error Name` is accepted only under `errors/`, and only once across the project.
- `error Name` after an operation is parsed as a declaration, not as a clause of that operation.
- A refined type identical to a shared one is rejected; the same type with a different bound is not.
- A contract identical to a shared one is rejected even when the operation and its parameters have other names; the same contract with a different constant is not.
- Changing the contract of a dependency, or a shared type, changes the IR of the dependent.

Toolchain, on disk, with Z3 and cargo:

- A project created by `init` passes `check --locked`; `cargo run -p shop-shell -- 1000 300 250` prints `693`; with a balance of 100 it exits with `error code=InsufficientBalance`.
- `init` refuses to write when a file is in the way.
- An edit to a generated file is reported as `E0731` with the file's path. `build` restores the proved body byte for byte. Without a recorded attempt to restore from, `build` stops with `E0730` instead of adopting the edited body.
- Editing the lock together with the code passes the plain check and fails `check --locked`, first as `E0731` (the body is not the recorded one), and with the body hash forged as well, as `E0520` on `money.fee.ensures.0`: the proof fails.
- A file in `impl/src` that Pacto did not write is reported.
- Tightening a shared type makes both operations that name it stale; changing one operation's own input leaves the other implemented.
- A build with one stale operation regenerates that one and keeps the other: the lock still records `template` as the generator of the untouched operation.
- A string shaped like an API key fails the check with file, line and column, and the key appears in neither the text nor the JSON output.
- A value in `.env.example` fails; a `.env` is accepted only while `.gitignore` lists it, and its contents are not read.
- A misspelt key in `pacto.toml` is an error that names the key.

### A real agent over MCP [verified, one run]

Setup: a project made by `pacto init`, to which I added six operations with no implementation, across three modules. Two call into another module; one returns two different errors. The agent was Claude Haiku through `claude -p`, with every built-in tool removed and only the Pacto MCP server allowed. Its instruction was to read the map, ask for the prompt of each missing operation, submit bodies, then build and check.

What the agent reported: six operations, one submission each. I did not take its word; this is what the project said afterwards:

```
$ pacto check ledger --locked
ok: ledger: 4 modules, 8 operations (8 implemented)

operation               generator  attempts
billing.charge          mcp        1
billing.invoice_total   mcp        1
billing.monthly         mcp        1
billing.split_in_three  mcp        1
money.fee               template   1
money.round_up_to       mcp        1
payments.debit          template   1
payments.transfer       mcp        1
```

The recorded bodies are short and correct, for example `(total + months - 1) / months` for the smallest monthly payment and, across modules:

```rust
let t = money::fee(net, tax);
let d = money::fee(net, discount);
net + t - d
```

The generated workspace then compiled and ran with `cargo`. The CLI reported 16 turns, 21.8 seconds and a cost of $0.0066; I did not check those numbers against anything else.

**What this run shows:** the tools are sufficient. An agent with no file access built a multi-module project from the map and the prompts alone.

**What it does not show:** correction from a counterexample. No submission was rejected, as in every earlier run with a real model. That criterion of the original design is still demonstrated only with recorded attempts.

**What the agent found.** It ended with a remark: when both error conditions of `payments.transfer` hold, the contract does not say which one wins. The language does say it (the first one declared), and the verifier enforces it, but the prompt did not. The agent guessed right. I added one sentence to the prompt for operations with more than one error; the golden tests showed exactly the two prompts that have such operations changing, and nothing else.

### Not verified

- Linux and macOS. Everything ran on Windows.
- `init` and `build` on a machine without cargo or without Z3.
- Projects larger than eight operations. Every command opens the project from scratch: it reads every contract and asks Z3 to check each operation's well-formedness. With eight operations that is instant; I did not measure where it stops being so.
- More than one agent run. One run is an existence proof, not a rate.

## Decisions: pros and cons

### Qualified names instead of imports

- For: a contract is readable alone. The map and the prompt can show a dependency without showing a header of imports.
- Against: verbose when one module leans heavily on another. No aliasing, no re-export. Module names are a single flat namespace across the project, so `shared/money.pacto` and `billing/money.pacto` cannot coexist.

### The catalog restricts names, not conditions

Every error name must be declared once, centrally. Each operation still states its own condition for returning it, and still gets its own Rust enum that lists only the errors it can return.

- For: a caller gets one `Error` type and one stable code to log, and exhaustive matching on a single operation stays precise.
- Against: the catalog carries no message, no severity and no documentation, only a name. Two operations can use `InsufficientBalance` for unrelated situations and nothing objects. [opinion: a message per entry is the obvious next step; I left it out because nothing consumes it yet]

### Hashes instead of versions for shared code

The agreed plan asked for versions in `shared/` with a notice to dependents. I used the contract hash, which already existed.

- For: nothing to keep in step by hand. A dependent is stale exactly when something it depends on changed, including a shared type it names.
- Against: a hash says *that* something changed, not *whether it is compatible*. Loosening a precondition of a shared operation is safe for every caller, and still marks them all stale. The cost is a repeated proof, which takes milliseconds; with a slow generator in the loop it would cost nothing extra, because the kept body is tried first.

### Duplicate detection is exact

A type is a duplicate when base and refinement text are identical. A contract is a duplicate when it is identical after renaming parameters by position.

- For: no false positives.
- Against: `value <= 1000` and `value < 1001` are different to it. Two contracts that say the same thing in a different order of clauses are different to it. Z3 could decide equivalence of two contracts; that was left out, and it is the natural extension. [opinion]
- Not done: the plan mentioned duplicates only against `shared/`. Two feature modules that repeat each other are not reported, although that is exactly the signal that something belongs in `shared/`.

### `build` discards a hand edit; `check --locked` proves again

- For: the working tree is never the authority. The first version of `check --locked` compared hashes only, so editing the code and the lock together passed. It now re-runs the proof of every body in place, and the test above forges both hashes to show the proof is what catches it.
- Against: the plain `check` still trusts the lock, to stay fast and to be usable before a first build. Which one runs in CI matters, and the README of a new project shows only the plain one. [this is a gap in the template, not a design choice]
- Against: `--fresh` on a build with no generator forgets the recorded attempts and then has nothing to build from. I hit this while writing a test. It does what its description says, and it is still a trap.

### The shell is not verified, and the boundary is checked by hand

The generated functions are proved for inputs that satisfy their `where` and `requires` clauses. The shell is ordinary Rust, and nothing proves it passes such inputs. The template's handler checks the ranges by hand, with a comment saying so.

- This is the largest hole in the project layout. A handler that forgets the check calls proved code outside its proof, and the proof says nothing about what happens then.
- The fix belongs to the generated crate: for every operation, a generated function that evaluates the precondition, so the shell calls it instead of repeating the contract by hand. That is planned for phase 3 together with effects.

### The secrets lint knows shapes

- For: it catches the common accident today, and it never echoes what it found.
- Against: eight prefixes and one private-key pattern. A credential with no recognisable prefix passes. A long random test fixture with a matching prefix fails. It reads file contents, not git history.

### `impl/` is a crate, and `cargo check` is part of `build`

- For: cross-module calls are compiled for real, not against stubs, before the lock is written. The human's `shell/` depends on it like on any crate.
- Against: `build` now needs cargo and takes seconds instead of milliseconds the first time. If `cargo check` fails after the files are written, the files stay and the lock is not updated, so the next `check` reports them as edited. That state is recoverable by building again, and it is still confusing.

## How others solve the same problems

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| A project file for a verifier | Dafny: `dfyconfig.toml` [R10]. Lean: Lake, configured in Lean or TOML [R11] | `pacto.toml`, TOML, unknown keys rejected |
| Fitting into the host language's build | Verus: `cargo verus` [R12]. Kani: `cargo kani` and `#[kani::proof]` harnesses [R13] | The opposite direction: Pacto generates a crate that plain cargo builds; cargo knows nothing about Pacto |
| Marking generated code | Go: a comment line of a fixed form, "to convey to humans and machine tools that code is generated" [R14] | A header comment, plus a hash in the lock that makes the mark enforceable |
| Detecting that a locked artifact changed | Cargo's lockfile stores a checksum per package [R15, with caveat] | Same idea applied to generated source files and to accepted bodies |
| Refined types reused by name | Dafny subset types and newtypes [R17]; Lean `Subtype` [R25] | `type Amount = u64 where ...`, named across modules, inlined into each operation |
| Editor integration | Dafny, Verus and Lean ship language servers [R42] | None. The map and MCP are the integration, aimed at agents rather than editors |
| Agent integration | MCP: `tools/list`, `tools/call`, newline-delimited JSON-RPC on stdio [R41] | Implemented by hand, seven tools |

Two comparisons I did not verify and therefore state as opinion: I know of no verifier that refuses a definition because it duplicates a shared one, and none whose lock re-runs proofs. Absence was not checked against any source.

## Possibilities and evolution

- **Generated boundary checks**, so the shell cannot call proved code outside its precondition. Phase 3.
- **Equivalence-based duplicate detection** with Z3, and across feature modules.
- **A catalog with messages**, and codes that survive a rename.
- **Incremental opening.** Cache the well-formedness check per contract hash, so a command on a large project does not start from zero.
- **`pacto status`**, the status half of `check` on its own, and a default `check` in the new-project README that uses `--locked`.
- **Nested module namespaces**, when a flat one stops being enough.
- **Layers.** `shared/` may be used by anyone, and nothing yet stops a shared module from depending on a feature module. Phase 4.

## What only an AI can exploit

Opinion throughout, with the one run above as its only evidence.

- **The map replaces reading the repository.** A person explores a codebase by opening files. An agent that does the same spends its context on text it does not need. The map gives it every contract and every dependency of an eight-operation project in 64 lines, and the agent in the run above never asked for more. This only works because a contract is a sufficient description of an operation, which is true here by construction and false in ordinary code.
- **Fully qualified names cost a person keystrokes and cost a model nothing.** They are the reason a prompt for one operation can be assembled mechanically from that operation's IR, with no resolution step and no risk of pulling in the wrong `fee`.
- **The lock makes "is this still valid?" a lookup.** A person relies on memory and code review to know which implementations a contract change invalidates. Here it is a hash comparison, and the answer is exact. An agent arriving with no memory of the project gets the same answer as one that wrote it.
- **Rules a person would find pedantic are cheap to obey for a generator.** Rejecting a duplicated shared type, capping a contract file at 200 lines, forbidding any file in `impl/` that the tool did not write: each would cause friction in a human team. A generator simply complies, and the project stays in a shape the next generator can read.
- **A limit that is real:** the agent never needed the feature this project exists to demonstrate. Six out of six first-attempt successes say the contracts in reach of the current subset are easy for a current model. The value shown so far is that the code is *proved*, not that the loop *corrects*.

## State at the end of the phase

- 103 tests passing; clippy and formatting clean.
- Commits local only; nothing pushed.
- New commands: `init`, `map`, `check --locked`, project mode for `check`, `build`, `prompt`, `submit`, `verify`.
- Open, carried forward: the unverified boundary between `shell/` and `impl/`; correction from a counterexample by a real model, still unobserved.

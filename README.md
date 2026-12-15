# Pacto

A specification language for code written by AI. You write the contract, a model writes the implementation, and a verifier decides whether it is accepted. Pacto compiles to Rust.

> **Status: experimental.** The language and the tools work end to end on small, pure functions. Nothing here is stable yet.

## Example

You write what the operation must do. There is no body:

```
module payments

op debit(balance: u64, amount: u64 where value > 0) -> (updated: u64)
  ensures: updated == balance - amount
  error: InsufficientBalance when balance < amount
```

A model proposes a body in Rust. Pacto proves it against the contract with Z3. A wrong body is rejected with a concrete input that breaks it:

```rust
Ok(balance - amount)
```

```
error[E0522]: possible runtime failure
  → `balance - amount` may overflow u64
  → counterexample: amount = 1, balance = 0
```

The model receives that error as JSON and writes a new body. This one is proved correct and compiled:

```rust
if balance < amount {
    return Err(DebitError::InsufficientBalance);
}
Ok(balance - amount)
```

```
accepted: payments.debit (4 obligations proved in 14 ms)
```

No library is produced unless every operation passes.

## Quick start

You need [Rust](https://rustup.rs) and Z3. Pacto installs Z3 itself:

```sh
cargo install pacto
pacto setup     # downloads Z3 5.1.0, checks it against a known hash, keeps 26 MB of it
pacto doctor    # which Z3 and which rustc Pacto would use, and whether they are sound
```

`pacto setup` puts Z3 under `~/.pacto` (or `PACTO_HOME`) and touches nothing else on the system.
A release from the [releases page](https://github.com/edinsonjohender/pacto-lang/releases) carries
Z3 already and needs no setup at all.

To use a Z3 that is already installed, put it on your `PATH` or point `PACTO_Z3` at it. Pacto pins
[5.1.0](https://github.com/Z3Prover/z3/releases/tag/z3-5.1.0), the version the proofs and the
recorded counterexamples were produced with, and accepts a newer one: 5.5.0 was measured against
the whole suite and proves the same bodies, faster. Older than 5.1.0 has never been tried, and
`pacto doctor` says so.

`pacto check` also needs `rustc` on the `PATH`: it compiles what it proved. `pacto doctor` reports
both.

From source instead:

```sh
git clone https://github.com/edinsonjohender/pacto-lang
cd pacto-lang
cargo build --release
```

Check a specification:

```sh
cargo run --release -- check specs/valid/05_debit.pacto
```

Build one without calling a model, by replaying recorded attempts (the first one has a bug, the second is accepted):

```sh
cargo run --release -- build specs/valid/07_transfer.pacto --fixtures fixtures
```

This writes `payments.rs`, `libpayments.rlib` and `payments.trace.json` to `specs/valid/out/`.

## Projects

A single `.pacto` file is enough to try the language. Real work goes in a project:

```sh
pacto init shop
cd shop
pacto check .       # contracts, generated code untouched, no secrets in the repository
pacto map .         # what exists and what depends on what, without implementations
pacto build .       # write or refresh impl/
cargo run -p shop-shell -- 1000 300 250
```

| Path | Owner | Contents |
| --- | --- | --- |
| `contracts/` | you | One module per file. `shared/` holds what other modules reuse; `errors/` holds the single list of errors |
| `impl/` | Pacto | Generated Rust, proved against the contracts. Never edited by hand |
| `shell/` | you | Ordinary Rust: input, output, logging. It can call an operation with anything: a call outside the contract is refused |
| `pacto.lock` | Pacto | What was accepted for each operation. Committed |

A module names things from another module in full, as `money.Amount` or `money.fee`. `pacto check` rejects an edit to `impl/`, a type or contract that repeats a shared one, an error that is not in the catalog, and anything shaped like a credential. Changing a contract makes every operation that depends on it stale until it is proved again.

## Using a model

Pacto does not depend on a particular model. There are two ways to connect one:

- **A command.** Anything that reads a prompt on stdin and prints `{"body": "..."}`:

  ```sh
  pacto build spec.pacto --generator "my-model-command"
  ```

  `scripts/generator.sh` is one for Claude, needing `ANTHROPIC_API_KEY` and `jq`:

  ```sh
  pacto bench specs/valid --generator scripts/generator.sh --state /tmp/run --fresh
  ```

- **An agent, over MCP.** `pacto mcp` serves the tools `check`, `map`, `prompt`, `submit`, `verify`, `build` and `explain` over stdio. The agent asks for the contract, submits a body, reads the errors, and repeats.

Either way the model sees only the contract of the operation it is implementing and the contracts of the operations it may call. It has five attempts; after that the case goes back to a human.

## What a contract can say

| Clause | Meaning |
| --- | --- |
| `where` | A condition on a type: `u64 where value > 0` |
| `requires` | What the caller must guarantee |
| `ensures` | What holds whenever outputs are returned |
| `never` | What must not hold when outputs are returned |
| `error: E when c` | The operation returns error `E` exactly when `c` holds |
| `uses` | The other operations the implementation may call |
| `entity` / `invariant` | A record with named fields, and conditions that hold for every value of it |
| `extern op` / `effects` | The outside world as contracts the shell implements; every operation declares exactly the effects it has |
| `secret` / `reveals` | Values that must not influence anything public, and the one thing that may be learned about them |
| `quota` | Proved bounds on how many times one call uses an effect: at most, and at least |
| `storage(read)` / `storage(write)`, `non_atomic` | An operation that writes does it at most once and never before an error, unless the contract leaves that rule aside with a reason. The result of a write must be used |
| `observes` | A name for what the outside answered (the clock, a read, a write), so `ensures` and `error` can say what the operation does with it |
| `store` / `atomic op` | Entities found by key, and operations with no body that Pacto writes around one proved operation: load, run, save, in one transaction |
| `capability` / `needs` / `grants` | Something a caller has to hold to invoke an operation, and the operations that hand it out |

Arithmetic in a contract is over mathematical integers. The implementation uses machine integers, so the verifier also proves that it never overflows and never divides by zero.

The full grammar and semantics are in [docs/grammar.md](docs/grammar.md).

## What works today

- Pure functions over integers and booleans.
- Calls between operations, verified against the callee's contract alone.
- `while` loops, verified by an invariant and a termination measure that the model writes above the loop.
- Entities: records with invariants. State is a value that an operation takes and returns.
- Effects: time, storage, network and the rest reach an operation only through a host the shell provides, and each result is checked against its contract.
- Secrets: a proof that public outputs, errors and what is sent outside do not depend on them.
- In a project, a public surface that refuses any call outside the contract before proved code runs.
- Architecture: layers in `pacto.toml`, with the dependencies and effects each may have, checked on every `pacto check`.
- Limits on generated code: 40 lines and cyclomatic complexity 10 per function.

Not supported yet: collections, strings, recursion, concurrency. Timing and other side channels are outside what is proved.

## Commands

```
pacto check <spec>                     validate a specification
pacto build <spec>                     generate, verify and compile
pacto verify <spec> <op> <body.rs>     verify an existing implementation
pacto explain <code>                   explain an error code
pacto prompt <spec> <op>               show what the model receives
pacto submit <spec> <op> <body.rs>     judge a body and record the attempt
pacto bench <dir>                      run every spec in a directory and report metrics
pacto mcp                              serve these commands to an agent
pacto setup                            download the pinned Z3 into Pacto's own directory
pacto doctor                           which Z3 and rustc Pacto would use, and whether they work
```

Every command accepts `--json`.

## Tests and benchmark

```sh
cargo test
cargo run --release -- bench specs/valid --fixtures fixtures
```

The benchmark runs 40 specifications (46 operations) against recorded attempts and reports how many were accepted, on which attempt, and how long verification took.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/pacto-core` | The language: parser, checker, IR, proof obligations, Rust generation. Pure: no files, no processes, no clock. Builds for WebAssembly |
| `crates/pacto` | The toolchain around it: Z3, rustc, generators, state on disk, the command line and the MCP server |
| `specs`, `fixtures` | Example specifications and recorded attempts; also the test data and the benchmark |
| `docs` | Grammar, comparison, decisions, and the roadmap reports |

The checks CI runs, in order:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p pacto-core --target wasm32-unknown-unknown
cargo test --workspace
```

Clippy enforces on Pacto's own code the limit Pacto puts on generated code: 40 lines per function. Golden tests under `crates/pacto-core/tests/golden` pin the IR, the diagnostics, the prompts and the proof scripts of every example; after an intended change, review the diff and run `PACTO_BLESS=1 cargo test -p pacto-core --test golden`.

## Documentation

- [Grammar and semantics](docs/grammar.md)
- [How Pacto compares to Dafny and Verus](docs/comparison.md)
- [Design decisions](docs/decisions.md)

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

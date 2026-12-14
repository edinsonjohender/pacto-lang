# Decisions taken while building the MVP

What was decided while building the MVP, and why.

| Topic | Decision | Why |
| --- | --- | --- |
| MVP domain | Payments: pure monetary arithmetic | Integer arithmetic is where Z3 is strongest, and a transfer between two balances is a small example with a real bug to catch |
| Prior research | See `comparison.md` | Pacto's value is the layer above the verifier, not the verifier |
| Language of the project | English: keywords, diagnostics, docs, examples | Requested by the project owner |
| Refinement subject | Always written as `value` | One canonical form; nothing implicit |
| Error clauses | `error: Name when condition`, checked in declared order | An error without a condition cannot be verified |
| Contract arithmetic | Mathematical integers; `/` and `%` truncate toward zero | Contracts say what is meant; the implementation must prove it never overflows |
| IR format | JSON tree; aliases inlined per operation; ids are paths such as `payments.debit.ensures.0` | Locality: an operation is understood without the rest of the module. Source positions are not part of the IR, so moving a contract does not change its hash |
| How a body is verified | The generator writes a Rust body in a loop-free subset; Pacto parses it with `syn`, executes it symbolically and sends the obligations to Z3 | Keeps the output as real Rust, and anything outside the subset is rejected mechanically |
| Solver integration | Z3 as an external process speaking SMT-LIB | No native build dependency, and CVC5 can be swapped in |
| Second verifier | Every accepted body is also compiled alone by rustc with warnings denied | Types, lints and anything the symbolic executor does not model |
| 128-bit intermediates | `u128` and `i128` are allowed inside bodies, modelled up to 2^127-1 | It is what a model writes to avoid overflow. The tighter bound for `u128` rejects more than Rust would, never less |
| Composition | An operation lists what it may call under `uses`; each call proves the callee's precondition and assumes only its postcondition. A fallible callee is handled with `match` | Dependencies are declared by the human. The IR of an operation embeds the contracts of what it uses, so a change in a callee's contract invalidates the caller's accepted body |
| Loops | `while` only, verified by an invariant and a `decreases` measure the generator writes as doc comments above the loop, in contract syntax over mathematical integers. Checked on entry (E0525), after every turn (E0526) and for termination (E0527). No `for`, `loop`, `break` or `continue` | Own verifier, small scope. The hint lives in the body, so the emitted Rust documents why the loop is correct. Collections and recursion still point to Verus |
| rustc lints | Warnings are errors, except redundant parentheses | A style nit is not worth an attempt |
| Attempt limit | 5 per operation and contract version | Initial value; to be tuned with benchmark metrics |
| "Fix without a prior diagnosis" (E0710) | An accepted body cannot be replaced while the contract is unchanged | The only mechanical reading available without tests: no failure on record, no fix |
| "Regenerate, never patch" | The retry prompt carries the errors and counterexamples but not the previous body; E0711 rejects a body more than 15 lines longer than the previous attempt | The generator cannot patch what it is not shown |
| Trust in stored state | `build` re-verifies every accepted body before emitting anything | No library exists without passing verification, even if the record on disk was edited |
| Generators | External command, recorded fixtures, or an agent over MCP | The model is a component, not a dependency |
| Crate split | `pacto-core` is pure (no files, processes, environment or clock) and reaches Z3 through a `Prover` trait. `pacto` holds Z3, rustc, generators, state, the CLI and the MCP server | The core can be reused by another front end (a web playground, an editor) and is testable without a solver. Enforced by clippy `disallowed-types`/`disallowed-methods` and by building for `wasm32-unknown-unknown` |
| Limits on Pacto's own code | Clippy `too_many_lines` at 40 (the limit for generated code), a test for 400 lines per file, one workspace version, a pinned toolchain | A project that limits generated code should meet the limits itself, and the check must not depend on a person remembering to run it |
| Golden tests | AST, IR, diagnostics, prompts and proof scripts of every example are stored and compared; `PACTO_BLESS=1` accepts a change | Any change in what the generator is told or what the solver is asked becomes a reviewable diff. Counterexamples are not stored: they depend on the solver version |
| Solver version | CI pins Z3 5.1.0, the version the examples were developed with | Proofs near the timeout and concrete counterexamples can change between solver versions |
| Projects | A directory with `pacto.toml`, `contracts/`, `impl/`, `shell/` and `pacto.lock`; one owner per directory. `pacto init` creates one that already builds | Ownership by directory is a rule a tool can check: generated code that was edited, a stray file in `impl/`, an error declared outside the catalog |
| Names across modules | Always qualified (`money.Amount`, `money.fee`); no imports | Every use says where the thing comes from, so a reader, human or model, needs no other file to resolve a name |
| Reuse | `contracts/shared/`, and `E0213` when a module repeats a shared type or contract | Reuse is enforced where it can be decided exactly: identical refinements, and contracts identical up to parameter names. Contracts that are equivalent but written differently are not detected |
| Versions of shared code | None. The hash of an operation includes the contracts it uses and the types it names | A version number kept by hand can go out of step with what it describes; a hash cannot |
| Error catalog | One list under `contracts/errors/`; one generated `errors::Error` with a stable `code()`; per-operation enums convert into it | A caller handles one error type and logs one stable code, and an operation's own enum still lists exactly what it can return |
| Edits to generated code | Detected by file hash against `pacto.lock` (`E0731`). `pacto build` discards the edit: it never adopts a body from an edited file. `pacto check --locked` does not take the lock's word either: it proves every body in place again | The lock says what was proved, but it is a file someone can edit along with the code; only running the proof again settles it |
| Secrets | A lint on credential shapes, `.env.example` and `.gitignore`; the finding never prints the secret | Cheap and useful now. It is the weak layer: the proof that code cannot leak a secret belongs to effects, in a later phase |
| Project map | `pacto map` and the MCP tool `map`: contracts and dependencies, never bodies | What an agent needs to work on a project without reading its sources |
| Error precedence in the prompt | When an operation declares several errors, the prompt says the first one declared wins | A real agent pointed out the prompt did not say it, although the verifier enforces it |
| State | A value, not a place: an operation takes an entity and returns the entity after it. No mutation, identity or storage in the language | The whole verifier works on pure functions over values; state as a value needs no new proof machinery, and keeps every operation a function one can prove on its own |
| Entities in the verifier | Flattened in the IR: a parameter that is an entity is one variable per field, named `parameter.field`, with the invariants attached as refinements | The prover, the proof scripts and every existing contract are untouched. The IR and proof-script golden files of the 40 earlier specifications did not change |
| Entities across types | The proof matches fields by name and does not know which entity a record belongs to; rustc rejects a record of the wrong entity | rustc is already the second verifier and already does this exactly. A test pins it: the proof accepts, rustc refuses |
| Values built outside the proof | In a project the generated struct has private fields and a constructor that evaluates the entity's conditions at run time, in 128-bit checked arithmetic where failure to evaluate counts as false | Hand-written code cannot hand proved code a value that breaks an invariant. The check can refuse a valid value (a contract whose arithmetic exceeds 128 bits); it cannot accept an invalid one |
| Generated code behind its contracts | `check --locked` also compares every generated file with what the contracts and accepted bodies produce today (`E0732`) | A new entity or catalog entry leaves every implementation valid and the generated file out of date; hashes of the operations alone do not see it |
| Syntax-tree golden files | Removed | They changed with every field added to the tree and never caught anything the IR golden files did not |

## Still open

| Topic | State |
| --- | --- |
| Structured generator output | Only `body` and an optional `spec_change`. Proof hints travel inside the body as loop annotations. Extra property tests are not used |
| Spec-level limits | Contracts per operation, operations per module, tokens per unit, verification time: not enforced yet; no data to set them |
| Benchmark with a real model | Two runs on 2026-12-14 with Claude Sonnet through `claude -p`. First 22 specifications: 22 accepted, 19 on the first attempt; the 3 retries were `u128` intermediates, then outside the subset. Eight harder specifications added afterwards (sign, rounding, error priority, full-range products): 8 accepted, all on the first attempt. A third run of all 30 with Claude Haiku: 30 accepted, all on the first attempt. Six modules outside payments with calls between operations (12 operations), with Haiku: 12 accepted, 10 on the first attempt; both retries were tool rejections (signed `abs_diff`, a parentheses lint), since fixed. Four specifications that need loops, with Haiku: 4 accepted on the first attempt, three with a correct invariant and measure, one solved without a loop. No attempt by a real model has failed a proof yet, so correction from a counterexample is demonstrated only with recorded attempts |
| Unimplementable contracts | `check` rejects contradictory `requires`, but a contract whose `ensures` no output can satisfy is only discovered when the attempts run out |

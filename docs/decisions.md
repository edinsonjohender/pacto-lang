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

## Still open

| Topic | State |
| --- | --- |
| Structured generator output | Only `body` and an optional `spec_change`. Proof hints travel inside the body as loop annotations. Extra property tests are not used |
| Spec-level limits | Contracts per operation, operations per module, tokens per unit, verification time: not enforced yet; no data to set them |
| Benchmark with a real model | Two runs on 2026-12-14 with Claude Sonnet through `claude -p`. First 22 specifications: 22 accepted, 19 on the first attempt; the 3 retries were `u128` intermediates, then outside the subset. Eight harder specifications added afterwards (sign, rounding, error priority, full-range products): 8 accepted, all on the first attempt. A third run of all 30 with Claude Haiku: 30 accepted, all on the first attempt. Six modules outside payments with calls between operations (12 operations), with Haiku: 12 accepted, 10 on the first attempt; both retries were tool rejections (signed `abs_diff`, a parentheses lint), since fixed. Four specifications that need loops, with Haiku: 4 accepted on the first attempt, three with a correct invariant and measure, one solved without a loop. No attempt by a real model has failed a proof yet, so correction from a counterexample is demonstrated only with recorded attempts |
| Unimplementable contracts | `check` rejects contradictory `requires`, but a contract whose `ensures` no output can satisfy is only discovered when the attempts run out |

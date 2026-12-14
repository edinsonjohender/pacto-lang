# Phase 0 report: foundations of the repository

No change to the language. The repository became a workspace with a pure core, the limits Pacto puts on generated code are now enforced on Pacto itself, and every output of the core is pinned by golden tests.

How to read this report: each claim is marked **[verified]** (I ran it and the output is quoted), **[reference Rn]** (an external fact, checked against a primary source and listed in [references.md](references.md)), or **[opinion]** (my judgment, not evidence).

## What was done

| Change | Where |
| --- | --- |
| Workspace with two crates: `pacto-core` (the language) and `pacto` (the toolchain, the CLI and the MCP server) | `Cargo.toml`, `crates/` |
| The core no longer starts Z3: it builds the script and reads the answer; a `Prover` trait stands between them | `crates/pacto-core/src/smt.rs`, `crates/pacto/src/z3.rs` |
| The acceptance pipeline is split: limits and proof in the core, rustc and the clock in the adapter | `crates/pacto-core/src/judge.rs`, `crates/pacto/src/judge.rs` |
| The prompt and the generator interface are in the core; the generators that spawn processes or read files are in the adapter | `crates/pacto-core/src/prompt.rs`, `crates/pacto/src/generate.rs` |
| Purity of the core is a lint, not a convention | `crates/pacto-core/clippy.toml` |
| 40 lines per function, enforced by clippy | `clippy.toml`, `[workspace.lints.clippy]` |
| 400 lines per file, enforced by a test; the 806-line symbolic executor became four modules | `crates/pacto/tests/hygiene.rs`, `crates/pacto-core/src/body/` |
| One version, one set of lints, one dependency list for the workspace | `[workspace.package]`, `[workspace.lints]`, `[workspace.dependencies]` |
| Pinned toolchain: Rust 1.92.0 with rustfmt, clippy and the wasm target | `rust-toolchain.toml` |
| Golden tests for the AST, the IR, the diagnostics, the prompts and the proof scripts: 182 files | `crates/pacto-core/tests/golden.rs`, `tests/golden/` |
| CI workflow with a pinned Z3 | `.github/workflows/ci.yml` |
| Line endings normalised to LF | `.gitattributes` |

## How it was verified

### The four checks CI runs, run locally [verified]

Windows 11, Rust 1.92.0, Z3 5.1.0. Output trimmed to the lines that carry the result:

```
$ cargo fmt --all --check
exit 0
$ cargo clippy --workspace --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.96s
$ cargo build -p pacto-core --target wasm32-unknown-unknown
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.10s
$ cargo test --workspace
     Running tests\compose.rs   test result: ok. 10 passed; 0 failed
     Running tests\cycle.rs     test result: ok. 12 passed; 0 failed
     Running tests\hygiene.rs   test result: ok. 2 passed; 0 failed
     Running tests\judge.rs     test result: ok. 14 passed; 0 failed
     Running tests\loops.rs     test result: ok. 8 passed; 0 failed
     Running tests\verify.rs    test result: ok. 14 passed; 0 failed
     Running tests\frontend.rs  test result: ok. 7 passed; 0 failed
     Running tests\golden.rs    test result: ok. 5 passed; 0 failed
     Running tests\ir.rs        test result: ok. 6 passed; 0 failed
```

78 tests: the 71 that existed before the phase, plus 5 golden tests and 2 hygiene tests. The 71 were moved, not rewritten: the only edits were import paths and the path to the example files.

### The CI workflow itself [NOT verified]

`.github/workflows/ci.yml` has never run: nothing was pushed, by instruction. What is verified is that its four commands pass locally and that the Z3 asset it downloads exists: the GitHub API lists `z3-5.1.0-x64-glibc-2.39.zip` under the release tag `z3-5.1.0`. What is not verified: that the runner unpacks it to the path the workflow assumes, that `rustup` on the runner installs the pinned toolchain from `rust-toolchain.toml` without an explicit step, and that the tests pass on Linux at all. Every test so far ran on Windows only.

### Each new control fails when it should [verified]

A control that has never failed proves nothing, so each one was seen failing.

**Purity lint.** After the lint was configured, the core's own test files (which read the examples from disk) were rejected until they opted out explicitly:

```
error: use of a disallowed method `std::fs::read_to_string`
 --> crates\pacto-core\tests\ir.rs:6:5
  |
6 |     std::fs::read_to_string(path).unwrap()
  |     ^^^^^^^^^^^^^^^^^^^^^^^
  |
  = note: the core touches no file
```

The library sources produced no such error, so the core was already free of file access once Z3, rustc and the generators had moved out.

**Function length.** With the threshold temporarily lowered from 40 to 25, clippy reported four functions, which shows the lint is active and that the configured threshold is the one applied:

```
error: this function has too many lines (27/25)   crates\pacto\src\commands.rs:307
error: this function has too many lines (40/25)   crates\pacto\src\judge.rs:16
error: this function has too many lines (26/25)   crates\pacto\src\session.rs:94
error: this function has too many lines (30/25)   crates\pacto\src\session.rs:135
```

At 40 it reports nothing. The longest function is exactly at the limit.

**File length.** Before the split, `body.rs` had 806 lines. After it, `wc -l` gives 153, 227, 130 and 318 for the four modules, and the test passes with the limit at 400.

**Golden tests.** Before the golden files existed the run was `0 passed; 5 failed`. A real change then exercised them: the first edit of phase 1 added a field to the syntax tree, and the next run was

```
test diagnostics_of_every_invalid_example ... ok
test prompt_of_every_operation ... ok
test ir_of_every_valid_example ... ok
test ast_of_every_valid_example ... FAILED
test proof_script_of_every_accepted_body ... ok
```

That is the intended behaviour: the syntax tree changed, and the test showed that nothing downstream of it did (same IR, same prompts, same proof scripts). The diff was one added line per file, `errors: [],`.

**Not done:** I did not run a deliberate mutation of each golden category and of the purity lint inside the library sources. The automated check that reviews my commands refused the command that would have edited and then restored tracked files, because restoring with `git checkout` could have discarded uncommitted work. The evidence above is from changes that happened anyway.

### The core builds without an operating system [verified]

`cargo build -p pacto-core --target wasm32-unknown-unknown` succeeds and produces `libpacto_core.rlib`. This is a build, not a run: no WebAssembly module was executed, and there is no wasm prover behind the `Prover` trait.

## Decisions: pros and cons

### Two crates, not three

The plan named the CLI, the MCP server and the web as adapters. The CLI and the MCP server are two modules of one crate, because both are thin layers over the same `commands` module.

- For: one place for the logic that both expose; a third crate would hold a hundred lines.
- Against: an MCP-only consumer still compiles the CLI. If a second transport appears, `commands` should move to its own crate. [opinion]

### A trait for the solver, nothing for the compiler

The core proves through `Prover`. Calling rustc stays entirely outside the core, with no trait.

- For: the proof is part of the language's meaning, so the core must be able to ask for it; compiling is a property of the toolchain.
- Against: `judge::prove` in the core and `judge::judge` in the adapter are two functions with similar names, and "accepted" means "proved and compiled", which only the adapter can say. A reader of the core alone could take a proof for an acceptance.

### Purity enforced by lint and by a wasm build, not by `#![no_std]`

- For: the lint names exactly what is forbidden and why.
- Correction: an earlier version of this report said `no_std` would cost the standard collections. That is wrong. `alloc` works under `#![no_std]` and provides `Vec`, `String` and `BTreeMap` (`BTreeMap` and `BTreeSet` verified on the `alloc::collections` page; only `HashMap` is missing). `#![no_std]` with `alloc` would close at compile time the gap the next point admits. Whether the core builds that way has not been tried.
- Against: a deny-list is incomplete by construction. It lists the file, process, clock, environment and socket entry points I thought of; a new way to reach the system would pass. The wasm build does not close the gap, because `std` compiles for that target and fails at run time, not at build time. [opinion: the combination is adequate for now, not airtight]

### Clippy's line count, not a script

Before this phase the 40-line rule was checked by a script I ran by hand.

- For: clippy runs in CI and in every editor.
- Against: clippy does not count blank lines or comment-only lines [reference R3], so "40 lines" is now 40 lines of code. The limit Pacto applies to *generated* bodies still counts every line. The two limits share a number and differ in definition.

### Golden tests written by hand, no snapshot library

About 40 lines of test code instead of a dependency.

- For: no new dependency; the files are plain text that a reviewer reads in a diff.
- Against: no interactive review and no inline snapshots. 182 files, 1.3 MB, most of it `{:#?}` dumps of syntax trees that are verbose and that change whenever a field is added, as the first edit of phase 1 showed. [opinion: the AST goldens have the worst ratio of noise to signal and are the first candidate for removal]

### Counterexamples are not golden

The proof *scripts* are stored; what Z3 answers is not.

- For: a counterexample is a model the solver picks, and another version may pick another.
- Against: the text the generator reads when a proof fails is therefore not pinned. Tests in `crates/pacto/tests` assert some counterexamples exactly, which makes them sensitive to the solver version; this is why CI pins it.

### Z3 pinned to the version used in development

CI downloads Z3 5.1.0. Dafny and Verus both pin their solver; Verus refuses any other version unless told otherwise [references R6, R7].

- Against: users are not pinned. `Solver::locate` accepts whatever `z3` it finds, so a result can differ between a user's machine and CI. Verus's choice (check the version, fail loudly) is stricter than what Pacto does. [opinion: Pacto should at least warn]

## How others solve the same problems

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| One version and one lint policy across crates | Cargo workspace inheritance [R1] | Used as documented |
| Reproducible compiler | `rust-toolchain.toml` [R2] | Used as documented |
| Keeping analysis code free of I/O | rust-analyzer states it as an architecture invariant: "core parts ... don't interact with the outside world ... Only parts touching LSP are allowed to do IO" [R8] | Same invariant, enforced by `disallowed-types` and `disallowed-methods` [R4] |
| Limiting function size | Clippy `too_many_lines`, default 100, off unless the pedantic group is enabled [R3] | Enabled, threshold 40 |
| Pinning what the compiler prints | rustc's UI tests with `--bless` [R5]; Lean's `.out.expected` files [R9] | Same idea, `PACTO_BLESS=1` |
| Solver version drift | Dafny bundles a Z3; Verus requires an exact one [R6, R7] | Pinned in CI only |

Whether rust-analyzer enforces its invariant mechanically or by review was not checked; the document states the invariant, not the mechanism.

## Possibilities and evolution

- **A prover that is not a process.** The `Prover` trait is the seam for Z3 compiled to WebAssembly, which would let a web page check a contract with no server. Not attempted. [opinion on feasibility: unknown until tried]
- **A version check for the solver**, following Verus.
- **Limits on the tests' run time.** The suite takes about 30 seconds, almost all of it starting Z3 and rustc once per case.
- **CI on Windows as well as Linux**, since development happens on Windows and CI is written for Linux.
- **Cognitive complexity.** Clippy has a lint for it; Pacto limits cyclomatic complexity on generated code and nothing on its own.

## What only an AI can exploit

This section is opinion throughout.

- **Limits that a person would resent are free for a generator.** Forty lines per function and four hundred per file are below what most human teams accept, because splitting code costs a person attention. A generator pays nothing to split, and a reviewer that is also a model benefits directly: a unit that fits in a small context can be regenerated whole instead of patched. This phase applies to Pacto's own sources the constraint Pacto applies to generated code, which is only practical because these sources were also written by a model.
- **Golden files are a diff a model can read exhaustively.** A person skims 182 files; a model reads every changed line and can be asked whether each change was intended. The cost of verbose snapshots falls on the reader, and for this reader it is small.
- **Machine-checked architecture replaces remembered architecture.** "The core does no I/O" is the kind of rule a person keeps in their head and a model does not carry between sessions. Stated as a lint with a reason string, the rule reaches the model as an error message at the moment it is broken, which is the only moment it can act on it.
- **What a model does not gain:** none of this makes the verification stronger. It makes the repository harder to degrade, which matters more when the author has no memory of yesterday.

## State at the end of the phase

- Commit `eb0d8d1` on `main`, local only.
- 78 tests passing, clippy clean with warnings denied, formatting clean.
- Not verified: the CI workflow on a real runner, and anything on Linux or macOS.

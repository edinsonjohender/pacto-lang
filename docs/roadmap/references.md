# References

The external claims the phase reports rely on. Each was checked against a primary source fetched on 2026-12-14 by a research agent; quotes are verbatim from the fetched page. `raw/` stands for `https://raw.githubusercontent.com/`.

Status values: **confirmed** (the page says it), **confirmed with caveat** (true, but read the note), **not verified** (no page was found that says it; treat as opinion).

Nothing here was checked by a person. Links can move.

## Tooling and repository hygiene

**R1. Cargo workspaces share package keys, dependencies and lints.** Confirmed.
<https://doc.rust-lang.org/cargo/reference/workspaces.html>
> The workspace.package table is where you define keys that can be inherited by members of a workspace. These keys can be inherited by defining them in the member package with {key}.workspace = true.

> The workspace.lints table is where you define lint configuration to be inherited by members of a workspace.

**R2. `rust-toolchain.toml` sets `channel`, `components` and `targets`.** Confirmed.
`raw/rust-lang/rustup/master/doc/user-guide/src/overrides.md`
> The `[toolchain]` section is mandatory, and at least one property must be specified. `channel` and `path` are mutually exclusive.

The page's example sets `channel`, `components`, `targets` and `profile`.

**R3. Clippy `too_many_lines`: pedantic group, default threshold 100, key `too-many-lines-threshold`.** Confirmed with caveat.
`raw/rust-lang/rust-clippy/master/book/src/lint_configuration.md`
> `too-many-lines-threshold` The maximum number of lines a function or method can have **Default Value:** `100`

The group comes from the lint declaration (`pub TOO_MANY_LINES, pedantic, "functions with too many lines"` in `clippy_lints/src/functions/mod.rs`). Caveat: that blank lines and comment-only lines are not counted is in the lint's source (`too_many_lines.rs`: `if code_in_line { line_count += 1; }`), not in its documentation.

**R4. Clippy `disallowed-methods` and `disallowed-types` take `path` and `reason`.** Confirmed. Same page as R3.
> The list of disallowed methods, written as fully qualified paths. ... `path` (required): the fully qualified path to the method that should be disallowed - `reason` (optional): explanation why this method is disallowed

**R5. rustc's UI tests compare compiler output with stored snapshots and have `--bless`.** Confirmed.
`raw/rust-lang/rustc-dev-guide/master/src/tests/ui.md`
> UI tests store the expected output from the compiler in `.stderr` and `.stdout` snapshots next to the test. You normally generate these files with the `--bless` CLI option, and then inspect them manually to verify they contain what you expect.

**R6. Dafny pins a Z3 version.** Confirmed with caveat: the version depends on which Dafny you cite.
`raw/dafny-lang/dafny/v4.11.0/Source/DafnyCore/DafnyOptions.cs` has `DefaultZ3Version = "4.12.1"` (v4.11.0 was the latest release when checked). `raw/dafny-lang/dafny/master/docs/Installation.md`:
> the host OS must also be able to run the Z3 executable that is bundled with dafny.

Unreleased `master` had `DefaultZ3Version = "4.16.0"`.

**R7. Verus requires one exact Z3 version and refuses others by default.** Confirmed.
`raw/verus-lang/verus/main/BUILD.md`
> Make sure you get Z3 4.16.0.

`source/tools/get-z3.sh` sets `z3_version="4.16.0"`; `source/air/src/smt_verify.rs` panics with `"The verifier expects {} version \"{}\", found version \"{}\", ..."`. An opt-out exists (`no-solver-version-check`); its exact spelling on the command line was not verified.

**R8. rust-analyzer keeps its core free of I/O as a stated architecture invariant.** Confirmed.
`raw/rust-lang/rust-analyzer/master/docs/book/src/contributing/architecture.md`
> **Architecture Invariant:** core parts of rust-analyzer (`ide`/`hir`) don't interact with the outside world and thus can't fail. Only parts touching LSP are allowed to do IO.

**R9. Lean 4's test suite compares output with stored files.** Confirmed with caveat: the suffix is `.out.expected`.
`raw/leanprover/lean4/master/tests/README.md`
> `<file>.out.expected`: The test fails if its stdout and stderr doesn't match this file's contents. If this file isn't present, the test's output must be empty.

## Projects and build

**R10. Dafny has a project file named `dfyconfig.toml`.** Confirmed.
`raw/dafny-lang/dafny/master/docs/DafnyRef/UserGuide.md`
> The project file must be a [TOML] file named `dfyconfig.toml` for it to work on both the CLI and in the Dafny IDE, although the CLI will accept any `.toml` file.

**R11. Lean 4 uses Lake, configured in Lean or TOML.** Confirmed.
`raw/leanprover/lean4/master/src/lake/README.md`
> Lake configurations can be written in Lean or TOML and are conventionally stored in a `lakefile` in the root directory of package.

**R12. Verus integrates with Cargo through `cargo verus`.** Confirmed.
`raw/verus-lang/verus/main/source/docs/guide/src/cargo_verus.md`
> For projects with multiple crates, Verus provides a `cargo verus` subcommand that integrates verification into the normal Rust Cargo workflow.

**R13. Kani runs as `cargo kani`; harnesses are marked `#[kani::proof]`.** Confirmed.
`raw/model-checking/kani/main/docs/src/usage.md`
> A proof harness ... is a function annotated with `#[kani::proof]` much like a test is annotated with `#[test]`.

**R14. Go's convention for marking generated files.** Confirmed.
<https://pkg.go.dev/cmd/go>
> To convey to humans and machine tools that code is generated, generated source should have a line that matches the following regular expression (in Go syntax): ^// Code generated .* DO NOT EDIT\.$

**R15. `Cargo.lock` stores a checksum per package.** Confirmed with caveat: found in the cargo source, not in the Cargo Book.
`raw/rust-lang/cargo/master/crates/cargo-util-schemas/src/lockfile.rs` documents `pub checksum: Option<String>` as "The checksum of the dependency." The registry index documentation (<https://doc.rust-lang.org/cargo/reference/registry-index.html>) says its `cksum` field is "A SHA256 checksum of the `.crate` file." No page was fetched that states the two values are the same.

## State and invariants

**R16. Dafny's idiom for object invariants is a `Valid()` predicate.** Confirmed with caveat: no sentence was found that says "Dafny has no built-in class invariant".
`raw/dafny-lang/dafny/master/docs/DafnyRef/Introduction.md`
> the standard idiom in Dafny is to declare a predicate 'Valid()' that is true of an object when the data structure representing that object's abstract value is properly formed. The definition of 'Valid()' is what one intuitively would think of as the ''object invariant'', and it is mentioned explicitly in method pre- and postconditions.

**R17. Dafny has subset types and newtypes with a constraint.** Confirmed.
`raw/dafny-lang/dafny/master/docs/DafnyRef/Types.md`: `type Pos = i: int | i > 0 witness 1`, `newtype D = i: int | 0 <= i < 10`.
> A _subset type_ is a restricted use of an existing type, called the _base type_ of the subset type.

**R18. Verus has type invariants.** Confirmed.
`raw/verus-lang/verus/main/source/docs/guide/src/reference-type-invariants.md`
> Structs and enums may be augmented with a _type invariant_, a boolean predicate indicating well-formedness of a value. ... A type invariant may be declared with the `#[verifier::type_invariant]` attribute.

**R19. Verus names the pre-state of a `&mut` parameter `old(x)`.** Confirmed. The same page now writes the post-state as `final(x)`.
`raw/verus-lang/verus/main/source/docs/guide/src/mutable-references.md`
> Thus, Verus currently requires the developer to disambiguate by writing `old(x)`.

**R20. Creusot has type invariants through an `Invariant` trait.** Confirmed.
`raw/creusot-rs/creusot/master/guide/src/type_invariants.md`
> To attach an invariant to a type, you implement the `Invariant` trait provided by Creusot.

> During verification, Creusot enforces that all type invariants are preserved across functions.

**R21. Prusti has `#[invariant(...)]` on types.** Confirmed with caveat: behind a flag that is off by default (`ENABLE_TYPE_INVARIANTS`, default `false`).
`raw/viperproject/prusti-dev/master/docs/dev-guide/src/config/flags.md`

**R22. Kani has function contracts and a type invariant trait.** Confirmed. Contracts are documented under "experimental".
`raw/model-checking/kani/main/docs/src/reference/experimental/contracts.md` shows `#[kani::requires(...)]` and `#[kani::ensures(|result| ...)]`. `library/kani_core/src/invariant.rs`:
> This trait should be used to specify and check type safety invariants for a type.

**R23. SPARK/Ada `Type_Invariant`.** Confirmed.
<https://docs.adacore.com/spark2014-docs/html/ug/en/source/type_contracts.html>
> In SPARK, type invariants can only be specified on completions of private types ... Aspect Type_Invariant is defined in Ada to associate an invariant with a type.

**R24. Eiffel class invariants.** Confirmed.
<https://www.eiffel.org/doc/eiffel/ET-_Design_by_Contract_%28tm%29%2C_Assertions_and_Exceptions>
> a class invariant must be ensured by every creation procedure (or by the default initialization if there is no creation procedure), and maintained by every exported routine of the class.

**R25. Lean 4 `Subtype` and structures with proof fields.** Confirmed.
`raw/leanprover/lean4/master/src/Init/Prelude.lean`
> `Subtype p`, usually written `{ x : α // p x }` or `{ x // p x }`, contains all elements `x : α` for which `p x` is true. Its constructor is a pair of the value and the proof that it satisfies the predicate.

## Effects, secrets and information flow

**R26. Koka tracks effects in function types.** Confirmed.
<https://koka-lang.github.io/koka/doc/book.html>
> Koka infers and tracks the effect of every function in its type – and a function type has 3 parts: the argument types, the effect type, and the type of the result.

**R27. The Rust crate `secrecy` makes access explicit and redacts `Debug`.** Confirmed (version 0.10.3).
<https://docs.rs/secrecy/latest/secrecy/>
> Make secret access explicit and easy-to-audit via the ExposeSecret and ExposeSecretMut traits. Prevent accidental leakage of secrets via channels like debug logging

Its `Debug` implementation writes `SecretBox<{}>([REDACTED])`.

**R28. Barthe, D'Argenio and Rezk, "Secure information flow by self-composition", 17th IEEE Computer Security Foundations Workshop, 2004.** Bibliographic data confirmed (DOI 10.1109/CSFW.2004.1310735). **Not verified:** the characterisation of the technique; neither paper's body was read.

**R29. Terauchi and Aiken, "Secure Information Flow as a Safety Problem", Static Analysis Symposium 2005, pp. 352-367.** Bibliographic data confirmed (<https://link.springer.com/chapter/10.1007/11547662_24>). Same caveat as R28.

**R30. Cocoon: static information flow control as a Rust library.** Confirmed.
<https://arxiv.org/abs/2311.00097> — "Cocoon: Static Information Flow Control in Rust", Lamba, Taylor, Beardsley, Bambeck, Bond, Lin; PACMPL (OOPSLA) 2024, DOI 10.1145/3649817.

**R31. cap-std is a capability-based version of the Rust standard library.** Confirmed.
`raw/bytecodealliance/cap-std/main/README.md`
> Capability-based security seeks to avoid ambient authority

**R32. WASI is designed around capabilities.** Confirmed.
`raw/WebAssembly/WASI/main/docs/DesignPrinciples.md`
> WASI is designed with capability-based security principles, using the facilities provided by the Wasm [component model]. All access to external resources is provided by capabilities.

**R33. Deno is sandboxed by default; permissions are flags.** Confirmed.
<https://docs.deno.com/runtime/fundamentals/security/>
> Deno is sandboxed by default: code cannot touch the file system, network, environment, or run subprocesses unless you allow it.

**R34. Austral combines linear types with capability-based security.** Confirmed.
<https://austral-lang.org/spec/spec.html>
> The solution is capability-based security. Code shoud be permissioned. To access the console, or the filesystem, or the network, libraries should require the capability to do so.

(The typo is in the original.)

## Architecture, budgets and capabilities

**R35. ArchUnit checks architecture rules as unit tests.** Confirmed.
<https://www.archunit.org/>
> ArchUnit can check dependencies between packages and classes, layers and slices, check for cyclic dependencies and more.

**R36. cargo-deny `bans`.** Confirmed.
`raw/EmbarkStudios/cargo-deny/main/docs/src/checks/bans/README.md`
> The bans check is used to deny (or allow) specific crates, as well as detect and handle multiple versions of the same crate.

**R37. Bazel `visibility`.** Confirmed.
<https://bazel.build/concepts/visibility>
> Target visibility controls who may depend on your target — that is, who may use your target's label inside an attribute such as deps. A target will fail to build during the analysis phase if it violates the visibility of one of its dependencies.

**R38. Verifiers bound the solver per function.** Confirmed.
- Dafny, `raw/dafny-lang/dafny/master/docs/DafnyRef/Attributes.md`: "`{:resource_limit N}` limits the verifier resource usage to verify the method or function to `N`."
- Verus, `raw/verus-lang/verus/main/source/docs/guide/src/reference-attributes.md`: "The `rlimit` option can be applied to any function to configure the computation limit applied to the solver for that function. The default `rlimit` is 10."
- Lean, `raw/leanprover/lean4/master/src/Lean/CoreM.lean`: option `maxHeartbeats`, default 200000, "maximum amount of heartbeats per command".
- Kani, `raw/model-checking/kani/main/docs/src/reference/attributes.md`: "The `#[kani::unwind(<number>)]` attribute specifies that all loops must be unwound up to `<number>` times."

**R39. Resource Aware ML derives worst-case resource bounds automatically.** Confirmed.
<https://www.raml.co/>
> Resource Aware ML (RaML) is a tool that automatically and statically computes resource-use bounds for OCaml programs.

Hoffmann, Das, Weng, "Towards Automatic Resource Bound Analysis for OCaml", <https://arxiv.org/abs/1611.00692>.

**R40. Pony has six reference capabilities.** Confirmed.
`raw/ponylang/pony-tutorial/main/docs/reference-capabilities/reference-capabilities.md`
> There are six reference capabilities in Pony and they all have strict definitions and rules on how they can be used.

**R41. MCP's stdio transport is newline-delimited JSON-RPC; tools are listed and called with `tools/list` and `tools/call`.** Confirmed (specification version 2026-07-28; the first sentence is identical in 2025-11-25).
`raw/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/basic/transports/stdio.mdx`
> Messages are delimited by newlines, and **MUST NOT** contain embedded newlines.

**R42. Dafny, Verus and Lean each ship a language server.** Confirmed. verus-analyzer's README calls it experimental.

**R43. Z3 flags and SMT-LIB commands Pacto uses.** Confirmed.
`raw/Z3Prover/z3/master/src/shell/main.cpp`
> -t:timeout set the soft timeout (in milli seconds). It only kills the current query.

`(check-sat)`, `(get-value (term+))`, `(push)` and `(pop)` are in the SMT-LIB 2.7 reference (<https://smt-lib.org/papers/smt-lib-reference-v2.7-r2026-09-09.pdf>).

## Checking the verifier

**R44. Kani verifies function contracts with a harness per function; the feature is experimental.** Confirmed (page read on 2026-12-14).
<https://model-checking.github.io/kani/reference/experimental/contracts.html>
> Then, we would write a harness to _verify_ those contracts

The page uses `#[kani::requires(...)]`, `#[kani::ensures(|result| ...)]` and `#[kani::proof_for_contract(gcd)]`, run with `kani -Z function-contracts`.

**R45. Kani installs on Linux and macOS.** Confirmed (page read on 2026-12-14). Windows is not listed.
<https://model-checking.github.io/kani/install-guide.html>
> Kani offers an easy installation option on three platforms:

The three are `x86_64-unknown-linux-gnu`, `x86_64-apple-darwin` and `aarch64-apple-darwin`. "Other platforms are either not yet supported or require instead that you build from source."

**R46. Dafny's `{:axiom}` makes a postcondition assumed without proof.** Confirmed (page read on 2026-12-14).
`raw/dafny-lang/dafny/master/docs/DafnyRef/Attributes.md`
> It means that the post-condition may be assumed to be true without proof. In that case also the body of the function or method may be omitted.

The same page describes `{:extern}` as a way to link to external code and says nothing about its specification being assumed.

**R47. `alloc` provides `BTreeMap` and `BTreeSet`.** Confirmed (page read on 2026-12-14).
<https://doc.rust-lang.org/alloc/collections/index.html>

**R48. Generic associated types are stable since Rust 1.65.** Confirmed (page read on 2026-12-14). The post is the pre-release announcement: "As of Rust 1.65, which is set to release on November 3rd, generic associated types (GATs) will be stable".
<https://blog.rust-lang.org/2022/10/28/gats-stabilization/>

**R49. Dafny frames: a `modifies` clause names the objects a method may update.** Partly confirmed (page read on 2026-12-14, in parts). Read verbatim in section 6.3: "`Frame` denotes a set of objects whose fields may be updated by the method." The wording of sections 7.1.4 and 7.1.6 was not read verbatim. Nothing about database transactions or keyed persistent stores appears in the parts read; the page was not read whole.
<https://dafny.org/dafny/DafnyRef/DafnyRef>

**R50. PostgreSQL: Read Committed is the default, and stricter levels must be retried.** Confirmed (page read on 2026-12-14). "`Read Committed` is the default isolation level in PostgreSQL." "In effect, a `SELECT` query sees a snapshot of the database as of the instant the query begins to run." For Repeatable Read and Serializable: "applications using this level must be prepared to retry transactions due to serialization failures." The page does not use the words "lost update"; that a value read in one statement may be stale when a later statement writes it is an inference from the snapshot-per-command rule, not a quote.
<https://www.postgresql.org/docs/current/transaction-iso.html>

**R51. Verus: `external_body` trusts the specification and skips the body.** Confirmed (page read on 2026-12-14). `#[verifier::external_body]`: "Tells Verus to only consider the function definition but not the function body, trusting that it correctly satisfies its specification." `#[verifier::external]`: "Tells Verus to ignore the given item. Verus will error if any verified code attempts to reference the given item." The page has no section on `assume_specification`; it was not read.
<https://verus-lang.github.io/verus/guide/reference-attributes.html>

**R52. Kani: `kani::any()` is a nondeterministic value.** Confirmed (page read on 2026-12-14). "create nondeterministic (also called symbolic) values using `kani::any()`". "`kani::any()` should not produce values that are invalid for the type". The stubbing page (`reference/stubbing.html`) answered 404 and was not read: nothing is claimed about Kani stubs.
<https://model-checking.github.io/kani/tutorial-nondeterministic-variables.html>

**R53. Dafny: body-less methods, `{:extern}`, ghost variables.** Not confirmed. The reference manual was fetched on 2026-12-14 but only its first part was read verbatim; sections 8.15.4 ("Body-less methods, functions, loops, and aggregate statements") and 11.1.4 (`{:extern}`) were not reached. The only verbatim sentence found: "Each language provides a basic Foreign Function Interface (through uses of `:extern`) and a supporting runtime library." Anything this project says about Dafny assuming the specification of a body-less method, or about ghost variables being erased, is from memory.
<https://dafny.org/dafny/DafnyRef/DafnyRef>

**R54. Kani: one harness at a time, and a global unwinding bound.** Confirmed (page read on 2026-12-15). "`--harness <name>`: By default, Kani checks all proof harnesses it finds. You can switch to checking a single harness using this flag." "`--default-unwind <n>`: Set a default global upper loop unwinding bound for proof harnesses." The page does not say whether the name is matched exactly or as a substring, and mentions no `--exact` flag.
<https://model-checking.github.io/kani/usage.html>

**R55. Kani: what it checks without being asked.** Confirmed (page read on 2026-12-15). The page gives examples, not a complete list: "we saw Kani spot two major kinds of failures: assertions and panics."; on `%` over an empty list, "will cause a division by zero"; an overflow is reported as "attempt to add with overflow". It also says: "Notably, Kani is not prioritizing all Rust-specific notions of undefined behavior."
<https://model-checking.github.io/kani/tutorial-kinds-of-failure.html>

**R56. Kani: loops need a bound.** Confirmed (page read on 2026-12-15). "We’re not able to handle code with “unbounded” loops." Without an unwind annotation: "the result is worse: non-termination. Kani simply doesn’t produce a result." "This is the purpose of the `kani::unwind` annotation."
<https://model-checking.github.io/kani/tutorial-loop-unwinding.html>

**R57. Kani: platforms.** Confirmed (page read on 2026-12-15). "Kani offers an easy installation option on three platforms:" x86_64-unknown-linux-gnu, x86_64-apple-darwin and aarch64-apple-darwin. "Other platforms are either not yet supported or require instead that you build from source". Windows is not mentioned on the page.
<https://model-checking.github.io/kani/install-guide.html>

**R58. Kani: stubbing.** Confirmed (page read on 2026-12-15; the address in R52 was wrong, this one loads). "Stubbing (or mocking) is an unstable feature". "Support for stubbing is currently **limited to functions and methods**." Enabled with "the `-Z stubbing` option".
<https://model-checking.github.io/kani/reference/experimental/stubbing.html>

**R59. Verus: mathematical collections.** Confirmed (page read on 2026-12-15). "The Verus libraries contain types `Seq<T>`, `Set<T>`, `ISet<T>`, `Map<Key, Value>`, and `IMap<Key, Value>`". "`Seq`, `Set`, and `Map` objects are always finite." The page does not describe how an executable `Vec` relates to a `Seq`; that it is seen through a view is from memory.
<https://verus-lang.github.io/verus/guide/spec_lib.html>

**R60. Verus: bit operations are a separate solver mode.** Confirmed (page read on 2026-12-15). "In its default prover mode, Verus treats bitwise operations like `&`, `|`, `^`, `<<` and `>>` as uninterpreted functions." "To handle these situations, Verus provides the specialized solver mode `bit_vector`." Assertions in that mode "do not include any ambient facts from the surrounding context", and "the bitvector solver cannot reason over _symbolic_ integer values."
<https://verus-lang.github.io/verus/guide/bitvec.html>

**R61. Verus: quantifiers need triggers.** Confirmed (page read on 2026-12-15). "We can’t expect the SMT solver to literally expand the `forall` into an infinite list of expressions." "A _trigger_ is simply an expression or set of expressions that the SMT solver uses as a pattern to match with."
<https://verus-lang.github.io/verus/guide/forall.html>

**R62. Verus: nonlinear arithmetic is off by default.** Confirmed (page read on 2026-12-15). "Verus _intentionally_ disables theories of nonlinear arithmetic in its default prover mode." Of the general-purpose way to prove such facts: "unfortunately it is somewhat unpredictable."
<https://verus-lang.github.io/verus/guide/nonlinear.html>

**R63. Z3: bit-vectors, and their cost next to integers.** Confirmed (page read on 2026-12-15). "The theory of bit-vectors allows modeling the precise semantics of unsigned and of signed two-complements arithmetic." Under "You can mix integers and bit-vectors.": "Note that reasoning in the combination has significant overhead".
<https://microsoft.github.io/z3guide/docs/theories/Bitvectors>

**R64. Z3: quantifiers.** Confirmed (page read on 2026-12-15). With quantifiers Z3 "is no longer a decision procedure for such formulas in general". "Quantifier reasoning is undecidable." "We call the matching problem E-matching."
<https://microsoft.github.io/z3guide/docs/logic/Quantifiers>

**R65. Z3: arrays.** Confirmed (page read on 2026-12-15). "The expression (select a i) returns the value stored at position i of the array a;" "(store a i v) returns a new array identical to a, but on position i it contains the value v."
<https://microsoft.github.io/z3guide/docs/theories/Arrays>

**R66. Dafny: sequences and bit-vector types.** Confirmed (pages read on 2026-12-15). "Sequences are a built-in Dafny type representing an ordered list." "Sequences are an immutable value type: they cannot be modified once they are created." From the reference manual, section 5.2.4: "Dafny includes a family of bit-vector types, each type having a specific, constant length". "Bit-vector values are always considered unsigned."
<https://dafny.org/dafny/OnlineTutorial/Sequences> · <https://dafny.org/dafny/DafnyRef/DafnyRef>

**R67. SPARK: containers made for proof, bounded and without allocation.** Confirmed (page read on 2026-12-15). "The formal containers are a variation of the standard containers with API changes that allow adding suitable contracts,". "Bounded definite formal containers can only contain definite objects". "They do not use dynamic allocation." On functional containers: "To model complex data structures, one often needs simpler, mathematical like containers."
<https://docs.adacore.com/spark2014-docs/html/ug/en/source/spark_libraries.html>

**R68. SPARK: fixed-point types, and where GNATprove stops.** Confirmed (whole page read on 2026-12-15; a first reading had found only two of the five items). Under "Tool Limitations Leading to an Error Message" five items name fixed-point types: "a conversion between a fixed-point type and a floating-point type (unsupported-conv-fixed-float)"; "a conversion between a fixed-point type and an integer type when the small of the fixed-point type is neither an integer nor the reciprocal of an integer (unsupported-conv-fixed-integer)"; a conversion between fixed-point types "whose smalls are not “compatible” according to Ada RM G.2.3(21-24)" (unsupported-conv-incompatible-fixed); "a multiplication or division between a fixed-point and a floating-point value (unsupported-op-fixed-float)"; and "a multiplication or division between different fixed-point types if the result is not in the “perfect result set” according to Ada RM G.2.3(21) (unsupported-op-compatible-fixed)". No sentence on the page says that fixed-point types are otherwise supported; that is an inference from these being the listed exceptions. Ada RM G.2.3 itself was not read.
<https://docs.adacore.com/spark2014-docs/html/ug/en/appendix/gnatprove_limitations.html>

**R69. Verus: machine integers are mathematical integers with a range.** Confirmed (page read on 2026-12-15). "Internally, Verus uses int to represent the other integer types, adding mathematical constraints to limit the range of the integers." And: "In ghost code, however, common arithmetic operations (+, -, *, /, %) never overflow or wrap. To make this possible, Verus widens the results of many operations; for example, adding two u8 values is widened to type int." On division it differs from Pacto: "In ghost code, / and % compute Euclidean division and remainder, rather than Rust's truncating division and remainder". The page lists `u128` and `i128` among the types and says nothing particular to 128 bits.
<https://verus-lang.github.io/verus/guide/integers.html>

**R70. Dafny: unbounded `int`, bounded types by constraint, Euclidean division.** Confirmed (source of the reference manual read on 2026-12-15). "it never overflows, since `int` has no upper bound." A bounded type is `newtype int32 = x | -0x8000_0000 <= x < 0x8000_0000`. "Integer division and modulus are the _Euclidean division and modulus_. This means that modulus always returns a non-negative value, regardless of the signs of the two operands."
<https://raw.githubusercontent.com/dafny-lang/dafny/master/docs/DafnyRef/Types.md>

**R71. SMT-LIB and Z3: `Int` is every integer; `div` and `mod` are Euclidean.** Confirmed (pages read on 2026-12-15). SMT-LIB: "the sort Int as the set of all integer numbers", and "div and mod according to Boute's Euclidean definition"; "when n is positive, (div m n) is the floor of the rational number m/n; when n is negative, (div m n) is the ceiling of m/n." Z3: "These two types should not be confused with machine integers (32-bit or 64-bit) and floating point numbers. These two types (sorts) represent the mathematical integers and reals." And: "In Z3, division by zero is allowed, but the result is not specified."
<https://smt-lib.org/theories-Ints.shtml>
<https://microsoft.github.io/z3guide/docs/theories/Arithmetic/>

**R72. Rust: `/` rounds toward zero; no stable integer division to the nearest; `u128::MAX`.** Confirmed (pages read on 2026-12-15). "Integer division rounds towards zero." On `u64`: `div_ceil` is stable (1.73.0), `div_floor` is nightly-only, `div_euclid` is stable, and the page has no `div_round`; `midpoint` is an average and "the result is always rounded towards zero". Only those names were searched for. `u128::MAX` is 340282366920938463463374607431768211455, "(2^128 − 1)".
<https://doc.rust-lang.org/reference/expressions/operator-expr.html>
<https://doc.rust-lang.org/std/primitive.u64.html>
<https://doc.rust-lang.org/std/primitive.u128.html>

**R73. Ada: to the nearest, a half away from zero; integer division by the sign rule.** Confirmed (pages read on 2026-12-15). 4.6 (33): "If the target type is an integer type and the operand type is real, the result is rounded to the nearest integer (away from zero if exactly halfway between two integers)." 4.5.5: "Signed integer division satisfies the identity: (-A)/B = -(A/B) = A/(-B)". The manual does not say "truncates"; its table gives -11/5 = -2.
<http://www.ada-auth.org/standards/22rm/html/RM-4-6.html>
<http://www.ada-auth.org/standards/22rm/html/RM-4-5-5.html>

**R74. 128-bit integers in Kani and Why3: nothing found.** Not confirmed. Kani's page of supported Rust features does not mention 128, and Why3's `mach.int` page does not either (both opened on 2026-12-15; a search for "128" found nothing). Frama-C was not looked at.
<https://model-checking.github.io/kani/rust-feature-support.html>

**R75. Boogie: maps are the SMT theory of arrays by default, axioms as an option.** Confirmed (source read on 2026-12-15). Help text: "/useArrayAxioms  If monomorphic type encoding is used, arrays are handled by default with the SMT theory of arrays. This option allows the use of axioms instead." The language reference: "Map types map a key of type ``K`` to a value of type ``V``." "This is Boogie 2" was not opened.
<https://raw.githubusercontent.com/boogie-org/boogie/master/Source/ExecutionEngine/CommandLineOptions.cs>
<https://raw.githubusercontent.com/boogie-org/boogie-docs/master/LangRef.rst>

**R76. Dafny: a sequence is an abstract type with triggered axioms, not an SMT array; an array is a read of the heap map.** Confirmed (prelude read on 2026-12-15). `type Seq;` under "-- Axiomatization of sequences --". `axiom (forall s: Seq :: { Seq#Length(s) } 0 <= Seq#Length(s));` and, for an appended element, `{ Seq#Index(Seq#Build(s, v), i) } (i == Seq#Length(s) ==> Seq#Index(Seq#Build(s, v), i) == v) && (i != Seq#Length(s) ==> Seq#Index(Seq#Build(s, v), i) == Seq#Index(s, i))`. Arrays: `type Heap = [ref][Field]Box;`, `function {:inline} read(H: Heap, r: ref, f: Field) : Box { H[r][f] }`.
<https://raw.githubusercontent.com/dafny-lang/dafny/master/Source/DafnyCore/DafnyPrelude.bpl>

**R77. Dafny: triggers, and recursive functions over sequences need lemmas.** Confirmed (sources read on 2026-12-15). "The verifier instantiates the body of a quantified expression only when it can find an expression that matches the provided trigger." "The body of a recursive function is normally available to depth 2 when it appears in an asserted predicate or depth 1 when it appears in an assumed predicate." On `count(a + b) == count(a) + count(b)` over a `seq<bool>`: "This is true, but Dafny cannot prove it directly." "Recursive functions like this are prone to requiring lemmas." And: "heavy use of quantifiers, while it is often the most natural way to describe a program, can lead solvers such as Z3 to time out or give up when trying to verify your program." No text on "matching loop" was found in the Dafny files searched.
<https://raw.githubusercontent.com/dafny-lang/dafny/master/docs/DafnyRef/Attributes.md>
<https://raw.githubusercontent.com/dafny-lang/dafny/master/docs/VerificationOptimization/VerificationOptimization.md>
<https://raw.githubusercontent.com/dafny-lang/dafny/master/docs/OnlineTutorial/Lemmas.md>

**R78. Verus: `Seq` by lemmas with triggers; quantifiers are programmed with triggers; recursion by fuel and induction.** Confirmed (sources read on 2026-12-15; `SeqInner` itself was not read). `pub broadcast proof fn lemma_seq_update_same<A>(s: Seq<A>, i: int, a: A) requires 0 <= i < s.len(), ensures #[trigger] s.update(i, a)[i] == a,`. "Triggers are the way you program the instantiations of the `forall` expressions". On the trigger `s[i]` for `s[i] <= s[i + 1]`: "Verus nevertheless rejects it, though, because it potentially leads to an infinite *matching loop*." "By default, the fuel is 1, which is just enough for `assert(triangle(0) == 0)` to succeed but not enough for `assert(triangle(10) == 55)` to succeed." "Using `=~=` forces the SMT solver to check that all the elements of the collections are equal, which it would not ordinarily do". "If quantifiers (and their associated triggers) are written too liberally (i.e., they trigger too often), then the SMT solver may generate too many facts to sort through efficiently."
<https://raw.githubusercontent.com/verus-lang/verus/main/source/vstd/seq.rs>
<https://raw.githubusercontent.com/verus-lang/verus/main/source/docs/guide/src/forall.md> (and `multitriggers.md`, `recursion.md`, `spec_lib.md`, `profiling.md` beside it)

**R79. Z3: arrays are decided; quantifiers are instantiated by patterns, incompletely.** Confirmed (guide sources read on 2026-12-15). "The expression (select a i) returns the value stored at position i of the array a; and (store a i v) returns a new array identical to a, but on position i it contains the value v." "Z3 contains a decision procedure for the basic theory of arrays. By default, Z3 assumes that arrays are extensional over select." Quantifiers: "The pattern-based instantiation method is quite effective, even though it is inherently incomplete." "This undesirable situation is called a matching loop. Z3 uses many heuristics to break matching loops." "More restrictive patterns minimize the number of instantiations (and potentially improve performance), but they may also make Z3 less complete." "The array property fragment can encode properties about uni-dimensional, and is strong enough to say an array is sorted."
<https://microsoft.github.io/z3guide/docs/theories/Arrays>
<https://microsoft.github.io/z3guide/docs/logic/Quantifiers>

**R80. Kani: a crate on crates.io that downloads its own binaries on first use, with no integrity check.** Confirmed (sources read on 2026-12-15). `src/lib.rs`: "Upon first run, or upon running `cargo-kani setup`, these proxy binaries will download the appropriate Kani release bundle and invoke the \"real\" `kani` and `cargo-kani` binaries." The dispatch is `if !setup::appears_setup() { setup::setup(None, None)?; }`. The whole download is `Command::new("curl").args(["-sSLf", "-o"]).arg(&bundle).arg(download_url())`, and `run()` checks only `status.success()`. No hash is compared anywhere: a grep for `sha256|checksum|digest|hash` over `src/setup.rs`, `src/cmd.rs` and `src/lib.rs` found nothing, and the crate's dependencies are only `anyhow`, `home`, `os_info` — no hashing crate is available to call. Home: "(default) `${HOME}/.kani/kani-<VERSION>` where `HOME` is the canonical definition of home directory used by Cargo and rustup", overridable with `KANI_HOME`. It pins the Rust toolchain instead of the solver: "The toolchain with rustc {:?} being used to setup is not the same as the one Kani used in its release bundle {:?}." Its `is_leftover_bundle` matches only this version's filename, with unit tests, because extracting another version's bundle "would install the wrong Kani".
<https://raw.githubusercontent.com/model-checking/kani/main/src/lib.rs>
<https://raw.githubusercontent.com/model-checking/kani/main/docs/src/install-guide.md>

**R81. Verus: Z3 bundled beside the binary, version pinned in one constant and enforced at startup through `(get-info :version)`, with an escape hatch.** Confirmed (sources read on 2026-12-15; the release zip was extracted and its `z3` run, answering `Z3 version 4.16.0 - 64 bit`, matching the constant). `pub const Z3_VERSION: &str = "4.16.0";` and `pub const CVC5_VERSION: &str = "1.3.4";`. At solver startup: `if version != expected_version.as_str() { ... panic!("The verifier expects {} version \"{}\", found version \"{}\"", solver, expected_version, version) }`, reported to the user as "expected {solver} version {expected}, found {found}". The flag `--no-solver-version-check` is documented as "Skip the check that the solver has the expected version (useful to experiment with different versions of z3)". It tolerates a build suffix: `(:version "4.16.0 - build hashcode ...")`. The developer script `source/tools/get-z3.sh` downloads with `curl -L -o "$filename.zip" "$URL"` and verifies no hash; it carries instead the warning that "The OS/libc suffix in each release artifact's name is specific to the Z3 version ... these strings must be revisited on every Z3 upgrade -- they cannot be derived from $z3_version alone." Lookup order: `VERUS_Z3_PATH`, else `z3` next to the binary.
<https://raw.githubusercontent.com/verus-lang/verus/main/source/cargo-verus-toolchains/src/external_deps.rs>
<https://raw.githubusercontent.com/verus-lang/verus/main/source/air/src/smt_verify.rs>
<https://raw.githubusercontent.com/verus-lang/verus/main/source/air/src/messages.rs>

**R82. Dafny: Z3 bundled in the GitHub zips but not in the NuGet package; the version is read, not enforced.** Confirmed with caveat (sources read and artifacts extracted on 2026-12-15). The user guide: "The dafny tool is distributed as a standalone executable. A compatible version of the required Z3 solver is included in the release." Verified: `dafny-4.11.0-x64-ubuntu-22.04.zip` holds `dafny/z3/bin/z3-4.12.1` and `dafny/z3/bin/z3-4.14.1`. The caveat: the NuGet package ships no z3 file at all and declares no dependency, so `dotnet tool install --global dafny` falls through to the `PATH`. Resolution order, from the source: "Dafny first tries any prover path explicitly provided by the user, then looks for the copy distributed with Dafny, and finally looks in any directory in the system PATH environment variable." `public static readonly string DefaultZ3Version = "4.16.0";` stamps the bundled path, so a wrong bundled version is simply not found, while the `PATH` fallback accepts any `z3`, parsed by `Z3VersionRegex` and returning `null` when it does not match ("Might be another solver"). Z3 is fetched at package-build time by `Scripts/package.py` — `Z3_VERSIONS = [ "4.12.1", "4.16.0" ]` from `dafny-lang/solver-builds` — with retries but no checksum; building its own Z3 substitutes for hashing.
<https://raw.githubusercontent.com/dafny-lang/dafny/master/docs/DafnyRef/UserGuide.md>
<https://raw.githubusercontent.com/dafny-lang/dafny/master/Source/DafnyCore/DafnyOptions.cs>

**R83. rustup: a two-tier hash chain, and no signature check despite a stale comment saying otherwise.** Confirmed (source read and the live server queried on 2026-12-15). The client fetches a `.sha256` sidecar — `let hash_url = utils::parse_url(&(url.to_owned() + ".sha256"))?;` — hashes the body while it downloads (`Sha256::new()`, `.with_hasher(&mut hasher)`) and fails with a typed error: `RustupError::ChecksumFailed { url, expected, calculated }`. Partial downloads are keyed by hash and a bad cached file warns "bad checksum for cached download". Live check: `channel-rust-stable.toml.sha256` answers `5b7037aed7436905b9c8ebc5af92554df9e045408a294a8f08f216ff7687d273  channel-rust-stable.toml`, and the manifest carries `hash`, `xz_hash` and `zst_hash` per artifact, e.g. `hash = "587b18cf659f0e559485c4cf37eae773bba70b416b6cb9d5a5ce54dcd128fd20"`. So the sidecar authenticates the manifest and the manifest authenticates each artifact. The caveat: a doc comment claims "Verifies the signature found at the same url with a `.asc` suffix", but no signature code exists — `asc` appears nowhere else in the tree and `Cargo.toml` has `sha2` but no PGP crate. A `.asc` is published on the server (HTTP 200, 801 bytes) and unused by the client.
<https://raw.githubusercontent.com/rust-lang/rustup/main/src/dist/download.rs>

**R84. SPARK and Boogie: bundled or not, neither checks a solver version.** Confirmed (user guide read and the FSF tarball extracted on 2026-12-15). SPARK: "The provers Alt-Ergo, Colibri, cvc5 and Z3 are installed with the SPARK tool", verified as `libexec/spark/bin/{alt-ergo,cvc5,z3,gnatwhy3}`. No downloader exists and no version is checked; under `--prover=all` a missing solver is skipped in silence. The `sha256sum ... > gnatwhy3.hash` in its Makefile is a proof-cache key, not an integrity check: the value is mixed into a cache context so a changed binary invalidates cached proofs, and is never compared against an expected value. Boogie bundles nothing: the published `boogie.3.5.8.nupkg` nuspec has no `<dependencies>` element and no z3 file, and the solver is a bare name handed to the OS, `SolverBinaryName = Solver.ToString().ToLower()`, with `File.Exists` checked only for an explicit `PROVER_PATH`. Its `Z3.GetVersion`, which can throw "Cannot obtain Z3 version number", is dead code: every reference stays inside `Z3.cs`. Its README: "The current test suite assumes version 4.11.2, but earlier and newer versions may also work."
<https://docs.adacore.com/spark2014-docs/html/ug/en/install.html>

**R85. Z3 publishes no checksum file; GitHub serves a SHA-256 per asset through its API.** Confirmed (the API read and two downloads hashed on 2026-12-15). Across the latest releases of Z3, cvc5, Kani, Dafny and Verus, a strict search for `.sha256`, `.sha512`, `.asc`, `.sig`, `SHA256SUMS`, `CHECKSUMS` and `.intoto.jsonl` found no sidecar on any of them; for `z3-5.1.0` the 21 assets carry none and the release body is only "5.1.0 release". Every asset does carry a populated `digest` field in the releases API, e.g. `z3-5.1.0-arm64-osx-13.3.zip` → `sha256:81d29e934fd863079a74af35eecaeaef8047e0e12414d33ca322b358d68383db`, which two independent downloads on this machine reproduced. The caveat: that digest is served by the same party as the bytes, so on its own it guards against corruption and truncation rather than a compromised release; pinning the expected hashes in one's own source is strictly stronger. A trap both Verus and Dafny hit: Z3 asset names embed the builder's OS and libc (`-x64-glibc-2.39`, `-arm64-osx-13.3`), which change between Z3 releases and cannot be derived from the version alone.
<https://api.github.com/repos/Z3Prover/z3/releases/tags/z3-5.1.0>

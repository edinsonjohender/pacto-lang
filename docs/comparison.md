# What Pacto adds over Dafny and Verus

A one-page summary of where Pacto stands next to existing verification-aware languages.

## What already exists

| | Dafny | Verus | Pacto |
| --- | --- | --- | --- |
| What it is | Language with built-in verification | Verifier for Rust | Specification language |
| Who writes the implementation | The human | The human | The AI |
| Who writes the proofs (invariants, lemmas) | The human | The human | The AI, as hints |
| What the human reads | Specification, code and proofs | Specification, code and proofs | Only the specification |
| Proof engine | Boogie + Z3 | Z3 | Z3 (or CVC5) |
| Output | C#, Java, Go, JavaScript, Python | Rust | Rust |
| Architecture, budgets, capabilities | Outside the language | Outside the language | Part of the specification |
| Rules for an automatic generator | None | None | Protocol enforced by the toolchain |

Dafny and Verus already solve the problem of **proving that code meets its contract**. Pacto adds nothing new there: it uses the same technique (proof obligations sent to an SMT solver) and the same engine.

## What is new

1. **The implementation is not in the source.** In Dafny and Verus the file holds contract, body and proof, and the human maintains all three. In Pacto the source file ends at the contract. The body is a regenerable artifact, like a `.o` file.
2. **The generation protocol is part of the toolchain.** Minimal context, scope limited to the body, an attempt limit, and escalation with evidence. Neither Dafny nor Verus has an opinion on who writes the code or how.
3. **Anti-accumulation rules.** Hard limits on size and complexity, and regenerating instead of patching. A classic verifier has no equivalent because these rules answer a flaw of generators, not of humans.
4. **Errors designed for a machine.** Fixed code, location and counterexample as JSON. Dafny and Verus do give counterexamples, but their output targets a person in an editor.
5. **One document for all of the engineer's judgment.** Contracts, effects, architecture, budgets and capabilities in the same specification (outside the MVP, except contracts).

## What Pacto does worse

- **Expressive power.** Dafny and Verus verify loops, recursion, collections, memory and concurrency. The Pacto MVP verifies pure functions over integers and booleans.
- **Maturity.** Years of production use (Dafny at AWS, Verus in operating systems and storage) against zero.
- **Hard proofs.** When the solver does not conclude, a human in Dafny or Verus guides the proof. Pacto has no such exit: it can only escalate.

## Consequence for the design

Pacto's value is in the layer above (bodiless specification, protocol, limits, errors as data), not in the verifier. Therefore:

- The MVP verifier stays deliberately small: a loop-free subset of Rust, translated to SMT by symbolic execution.
- When that subset falls short (loops, collections), the first option to evaluate is **generating Verus-annotated Rust** and delegating the proof to it, instead of growing a verifier of our own. That keeps everything new in Pacto and reuses what Verus already does well.

F\*, Lean and Unison are left out of this summary: F\* and Lean are more powerful and costlier to automate than Dafny and Verus; Unison contributes content-addressed code, relevant to traceability (protocol rule 8) but not to verification.

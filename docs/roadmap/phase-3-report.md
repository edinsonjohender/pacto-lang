# Phase 3 report: effects, secrets and the boundary

Three things changed. The outside world enters a project as contracts the shell implements, and an operation says exactly which of them it reaches. A value can be marked secret, and the verifier proves it does not influence anything public. And the generated crate now stands between hand-written code and proved code: a call outside a contract is refused before any proved code runs.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment; **[from memory]** a claim about the literature that nobody checked.

## What was done

### The boundary

Phases 1 and 2 both ended with the same open point: proved code is proved for inputs that meet its contract, and nothing made the shell pass such inputs. The generated crate now has two layers.

| Layer | Path | Who can call it | What it is |
| --- | --- | --- | --- |
| Proved | `impl/src/proved/<module>.rs` | Only the generated crate | Each operation with the body the verifier accepted, unchanged |
| Surface | `impl/src/<module>.rs` | The shell | One entry per operation: evaluate `where` and `requires` on the inputs, answer `Error::Rejected` if they do not hold, otherwise run the proved code |

```rust
pub fn debit(balance: u64, amount: u64, rate: u64) -> Result<u64, Error> {
    if !guard::holds(&[
        guard::le(guard::int(balance as i128), guard::int(1000000000)),
        guard::le(guard::int(amount as i128), guard::int(1000000000)),
        guard::gt(guard::int(amount as i128), guard::int(0)),
        guard::le(guard::int(rate as i128), guard::int(10000)),
    ]) {
        return Err(Error::Rejected);
    }
    let updated = proved::debit(balance, amount, rate)?;
    Ok(updated)
}
```

The template's handler lost its hand-written range checks and the comment that apologised for them.

### Effects

```
extern op now() -> (seconds: u64 where value <= 4_000_000_000)
  effects: time

op is_expired(issued: u64 where value <= 4_000_000_000, ttl: u64 where value <= 86_400) -> (expired: bool)
  uses: now
  effects: time
```

- `extern op` is a contract with no implementation. The shell provides it.
- Effects come from a fixed list of seven. An operation declares exactly the effects of what it uses: fewer or more is `E0420`, and the message says which operation the effect comes from.
- In Rust the external operations of a module are a trait, `Host`. An operation with effects takes `host: &mut H` first and passes it to what it calls. Generated bodies have no other way to reach anything.
- Before proved code sees a result from the host, the generated crate evaluates the external operation's contract on it and stops the program if it does not hold.

The claim "generated code touches nothing but what it declares" needs no analysis of the Rust. It follows from two facts that already held: a body can only call operations listed under `uses` (`E0412`), and the subset has no paths, no macros, and `#![forbid(unsafe_code)]`.

### Secrets

```
op check_pin(pin: secret u32, stored: secret u32, tries: u8 where value < 3) -> (left: u8)
  reveals: pin == stored
  ensures: left == 2 - tries
  error: WrongPin when pin != stored
```

The proof (`E0550`) runs the body twice inside one formula. The second run has other values for the secret inputs. Both runs share the public inputs and agree on every `reveals` expression. The verifier then has to show that the two runs

- return the same value for every output not marked `secret`,
- return the same error, or both return outputs,
- call every external operation in both runs or in neither, with the same non-secret arguments.

A caller is proved from what its callees may reveal: the fact used for a call is "same public arguments and same revealed values give the same public results", which is what was proved for the callee. For proved callees the verifier also uses that they are functions.

In Rust a secret crosses the surface as `Secret<T>`, which has no `Display`, prints `[secret]` under `Debug`, and is read by hand-written code only through `expose`. An entity with a secret field gets a `Debug` that skips it.

## How it was verified

### Checks [verified]

```
fmt ok
clippy --workspace --all-targets -D warnings: Finished
build -p pacto-core --target wasm32-unknown-unknown: Finished
tests\compose.rs   10 passed; 0 failed
tests\cycle.rs     12 passed; 0 failed
tests\effects.rs    7 passed; 0 failed     (toolchain: Z3, rustc, cargo)
tests\entities.rs   8 passed; 0 failed
tests\hygiene.rs    2 passed; 0 failed
tests\judge.rs     14 passed; 0 failed
tests\loops.rs      8 passed; 0 failed
tests\project.rs   12 passed; 0 failed
tests\verify.rs    14 passed; 0 failed
tests\effects.rs    6 passed; 0 failed     (core, pure)
tests\entities.rs   5 passed; 0 failed
tests\frontend.rs   7 passed; 0 failed
tests\golden.rs     4 passed; 0 failed
tests\ir.rs         6 passed; 0 failed
tests\project.rs   13 passed; 0 failed
```

128 tests, 13 of them new. The golden directory gained 10 files and no existing file changed: the IR, prompt and proof scripts of the 42 earlier specifications are byte-identical.

### Leaks the verifier finds [verified]

Each line is a body the verifier rejected, with the message it gave.

| Body | Message |
| --- | --- |
| `pin == stored`, in an operation with no `reveals` | `` `same` depends on a secret `` |
| `if pin >= 1000 { 4 } else { 3 }` | `` `digits` depends on a secret ``, counterexample `pin = 0, pin' = 1000` |
| `audit(host, pin, at)` | ``a secret may reach `vault.audit` through its argument `event` `` |
| `if pin == 0 { audit(host, 7, at) } else { true }` | ``whether `vault.audit` is called depends on a secret`` |
| A caller that returns what `check_pin` says, without declaring `reveals` itself | `` `ok` depends on a secret `` |

The fourth one sends nothing secret. What leaks is the fact that a log entry exists.

### Things it accepts, correctly [verified]

- `if pin >= 1000 { four } else { four + 0 }`. Both branches give the same value, so nothing depends on the secret. The proof is about values, not about the shape of the code.
- A check written as `if pin > stored {..} if pin < stored {..}`. It reveals exactly `pin == stored`, which is allowed. (Run by hand; not in the test suite.)
- `(pin % 100, 4)` where the first output is marked `secret`.

I had written the first two as examples of leaks. The verifier was right and I was wrong, twice.

### Effects [verified]

- Calling `now()` without the host is rejected (`E0802`).
- `now(host) - now(host)` cannot be proved to be zero: the two readings are two unknowns, and the subtraction may underflow (`E0522`, `E0520`).
- The rules about declaring effects, each with its error: missing, inherited through a second operation, declared but not had, unknown, and what an external operation may not say.

### The whole way, with a shell as the host [verified]

A test creates a project, writes contracts with two external operations and two operations that use them, builds it from recorded bodies, and runs a shell that implements `Host`:

```
Ok(2)                                             right pin
Err(WrongPin)                                     wrong pin
Err(Rejected)                                     tries = 7, outside `where value < 3`: no proved code ran
[secret] [(1, 1700000000), (2, 1700000000)]       the secret under Debug, and the audit log without it
thread 'main' panicked at ...proved\vault.rs:22:5:
the host broke the contract of `vault.now`        the clock answered 5,000,000,000
```

The new-project test also asserts that the template's shell, which no longer checks ranges, exits with `error code=Rejected` for an amount of zero.

### A real model [verified, one run]

Claude Haiku through `claude -p`, no tools, the four operations of the new specification:

```
operations: 4, accepted: 4, first_attempt_rate: 1.0, mean_attempts: 1.0
```

Its `login`:

```rust
let at: u64 = now(host);
let _logged: bool = audit(host, tries as u32, at);
match check_pin(pin, stored, tries) {
    Ok(left) => Ok(left),
    Err(CheckPinError::WrongPin) => Err(LoginError::WrongPin),
}
```

It passed the host correctly, kept the secrets out of the log, and logged the attempt count instead of the outcome. The contract allows that: it says the log receives no secret, and says nothing about what it does receive. The verifier is right to accept it and the contract is weaker than I meant. This is the second phase in a row where the finding is about a contract, not about generated code.

No proof failure by a real model, in any run of the project.

### Not verified

- **The run-time checks against the proof.** `guard` now evaluates `where` and `requires` at the surface, entity conditions in constructors and host contracts on every result. It is a second implementation of contract semantics next to the SMT translation, and nothing compares the two. The surface is as trustworthy as that agreement.
- **The soundness of the two-run encoding** beyond the cases in the tests (five rejected bodies, five accepted). It is 137 lines written in this phase and reviewed by nobody. In particular the fact assumed about each call was reasoned about, not proved.
- Linux and macOS.
- Performance. The proof compares every way out of the body with every other, so the formula grows with the square of the number of paths. No body tried has more than a handful; I measured nothing.
- Whether seven effects are the right seven. No project larger than the tests has used them.

## Decisions: pros and cons

### A checked surface in front of proved code

- For: closes the hole both earlier reports named. The shell cannot run proved code outside its proof.
- For: `Error::Rejected` has a stable code like every other error, so a caller logs it the same way.
- Against: every call from the shell pays for the checks, including calls that are always valid.
- Against: every public operation now returns `Result`, even one with no error and no condition.
- Against: a `where` on a secret input is evaluated at the surface, and `Rejected` is public. A contract that restricts a secret's range reveals whether the secret was in range. Nothing warns about it.

### Effects are exact, from a fixed list

- For: reading one line tells what an operation can touch, and a pure operation has no line.
- For: a typo is an error, and so is declaring an effect "just in case".
- Against: adding `log` to a leaf operation means editing every operation above it. That is the intent, and it is also friction. Koka infers effects instead [reference R26].
- Against: a fixed list cannot name a project's own resources ("payments API" against "analytics API"). Both are `network`. [opinion: labels should become declarable once the architecture rules of phase 4 have a use for them]

### The host is a parameter

This is capability passing: no ambient authority, and access to the outside is something a function is handed [references R31, R32, R34].

- For: nothing to analyse. rustc enforces it, because without `host` there is nothing to call.
- For: a test passes a fake host. The whole project runs with no real clock or network.
- Against: one `Host` trait per module, and an operation that reaches three modules has three bounds on one type. The shell has to implement all of them on the same value.
- Against: `host` is `&mut`. Nothing here is ready for concurrency.

### The host's contract is checked, and a broken one panics

Verification tools commonly let a function be given a specification that is trusted and not checked. [Dafny: verified after the report, and corrected. The attribute is `{:axiom}`, of which the reference manual says "the post-condition may be assumed to be true without proof"; `{:extern}` links to external code and the manual says nothing about its specification being assumed. An earlier version of this report named `{:extern}`. Verus `external_body` and Prusti `#[trusted]`: from memory on my side; an external review reports both as correct]

- For: the assumption the proofs rely on is enforced where it could fail.
- Against: proved code "never fails at run time" now has an exception, and it is a panic. A host that breaks its contract cannot be turned into an error value without changing the return type of every operation with effects.
- Against: only what the contract states is checked. `audit` promises nothing, so nothing is checked.

### Secrets by comparing two runs

Proving non-interference by composing a program with a renamed copy of itself is an established technique [references R28, R29: bibliographic data confirmed, the characterisation is from memory]. Allowing a stated expression to be revealed is known as delimited release [from memory: Sabelfeld and Myers, "A Model for Delimited Information Release". An external review dates it ISSS 2003, published in LNCS 3233 in 2004; I tried two bibliographic pages and could open neither, so the date is not verified by me. Not in the reference list].

- For: no new solver feature and no type system. The second run is the same formula with renamed symbols.
- For: precise. It accepts code that branches on a secret and still returns the same thing, which a type-based check rejects.
- Against: values only. Time, memory access and the size of outputs are outside it. An implementation that takes longer for a correct PIN passes.
- Against: no loops in an operation that handles secrets.
- Against: the public results of an external operation are assumed public, whatever went in. `extern op verify(pin: secret u32) -> (ok: bool)` declares `ok` public by fiat. That is a declassification the author makes by not writing `secret`, and nothing flags it.
- Against: `reveals` is an expression, not a budget. An operation that reveals one bit per call can be called 10,000 times.

### `Secret<T>` and `expose`

Same shape as the Rust crate `secrecy`, which makes access explicit and redacts `Debug` [reference R27].

- For: a secret cannot be logged by accident, and every deliberate read is one searchable word.
- Against: inside the shell nothing is proved. `expose` followed by `println!` compiles. The plan for this phase said so in advance, and it is still the weakest part: the proof covers the generated crate and stops at its edge.
- Against: `Secret<T>` is `Copy`, and is not wiped from memory.

## How others solve the same problems

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| Saying what a function touches | Koka tracks the effect of every function in its type and infers it [R26] | Declared per operation, exact, checked against what it uses |
| No ambient authority | cap-std: "Capability-based security seeks to avoid ambient authority" [R31]; WASI: "All access to external resources is provided by capabilities" [R32]; Austral: libraries "should require the capability" [R34] | The host is a parameter; generated code has nothing else to call |
| Sandboxing by default | Deno: "code cannot touch the file system, network, environment ... unless you allow it" [R33], enforced by the runtime | Enforced by what the generated subset can express, before the program exists |
| Secret values in Rust | `secrecy`: explicit access, redacted `Debug` [R27] | The same wrapper at the surface, plus a proof for the generated code behind it |
| Information flow, statically | Cocoon: static information flow control as a Rust library, through types [R30] | By comparing two runs in the solver: on values, with a stated release |
| Information flow as a safety property | Barthe, D'Argenio and Rezk; Terauchi and Aiken [R28, R29] | The technique used |

## Possibilities and evolution

- **Compare `guard` with the solver**: random inputs, each contract condition evaluated both ways. The surface depends on it.
- **Warn about declassification by omission**: a public output of an external operation that takes a secret, and a `where` on a secret input.
- **Loops with secrets**, by letting the generator write an invariant over both runs.
- **Declared effect labels**, so a project can tell one network service from another.
- **A `Result` for a broken host** in place of a panic.
- **Constant-time as a contract**: a clause saying the number of operations does not depend on a secret. The executor already walks every path.
- **The shell**: a lint that lists every `expose`, as the plan for phase 1 already asked; proving anything about hand-written Rust is a different project.

## What only an AI can exploit

Opinion throughout.

- **An effect system with no inference is hostile to people and free for a generator.** Threading `host` through every call and keeping every `effects` line exact is the bookkeeping that makes programmers give up on capability passing. Haiku did it correctly on the first attempt from four sentences in the prompt.
- **The secret rule is easy to state to a model and hard for a person to hold.** "Run it twice in your head with a different PIN; everything public must come out the same" is a single instruction. A person reviewing code for leaks through control flow has to do that per branch. The verifier does it for every pair of paths, and the generator only has to avoid tripping it.
- **A model produces the leak a reviewer would miss, and the verifier does not care who wrote it.** The fourth row of the leak table is the kind of code that looks harmless: no secret is passed anywhere. Whether a model would write it is unknown; none did here.
- **What the model exposed again was the contract.** It logged the attempt count where I meant the outcome, and it was within its rights. With bodies this cheap to produce and this reliably correct, the scarce thing is a contract that says what is meant. Tooling that helps the author see what a contract *allows* (for example by asking a model for the strangest body that still passes) would be worth more now than a better generator.

## State at the end of the phase

- 128 tests passing; clippy and formatting clean; the core still builds for wasm.
- 43 valid specifications, 57 operations.
- Commits local only; nothing pushed.
- Open, carried forward: `guard` and the solver are not compared; nothing is proved about the shell; correction from a counterexample by a real model, still unobserved.

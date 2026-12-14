# Phase 4 report: architecture, budgets and capabilities

The last three primitives of the original design exist, each in the narrowest form that can be enforced by proof or by the compiler. A project declares its layers and Pacto checks them on the contracts. An operation can state how many times it may use an effect, and the verifier proves it. An operation can require a capability, and hand-written code that does not hold one does not compile.

Marks used: **[verified]** I ran it and quote the output; **[reference Rn]** an external fact listed in [references.md](references.md); **[opinion]** my judgment; **[from memory]** a claim nobody checked.

## What was done

### Layers

```toml
[[layer]]
name = "core"
modules = ["money", "auth"]
effects = []

[[layer]]
name = "ports"
modules = ["store"]
uses = ["core"]

[[layer]]
name = "services"
modules = ["teller"]
uses = ["core", "ports"]
effects = ["storage"]
```

| Rule | Reported as |
| --- | --- |
| A module names an operation, type, entity or capability of a layer its own layer may not use | `E0440`, on the name, in the contract file |
| An operation has an effect its layer does not allow | `E0440`, on the effect |
| A module with code is in no layer, or in two | `E0440`, on the module name |
| A layer lists an unknown module, layer or effect, is declared twice, or depends on itself through others | `E0003`, as configuration |
| A module under `shared/` depends on one that is not shared (with or without layers) | `E0440` |

The check reads contracts only. That is enough because a generated body can call nothing that its contract does not list under `uses`: the dependency graph of the contracts is the dependency graph of the code.

### Quotas

```
op withdraw(account: u32, amount: u64 where value > 0 && value <= 1_000_000_000) -> (done: bool, left: u64 where value <= 1_000_000_000)
  uses: read_balance, write_balance
  effects: storage
  quota: storage <= 2
```

The verifier adds one obligation per quota (`E0560`): the sum, over every call the body makes, of "this call happens" times "what it costs" is at most the bound. An external operation costs one. An operation with its own quota costs that quota. Because each call carries the condition under which it happens, branches are counted correctly: one call in each arm of an `if` is one use, not two.

What cannot be counted is refused without asking the solver: a call inside a loop, and a call to an operation that has the effect and no quota.

This is the only budget in Pacto. The design asked for latency, memory and complexity; see the decisions below.

### Capabilities

```
capability Session

op login(pin: secret u32, stored: secret u32) -> (attempts_left: u8)
  grants: Session
  reveals: pin == stored
  ensures: attempts_left == 3
  error: WrongPin when pin != stored

op withdraw(account: u32, amount: u64 where ...) -> (done: bool, left: u64 where ...)
  needs: Session
```

In the generated crate:

```rust
pub struct Session { _granted: () }                    // one private field
impl Session { pub(crate) fn granted() -> Self { .. } }  // a constructor only the crate sees

pub fn login(pin: Secret<u32>, stored: Secret<u32>) -> Result<(u8, crate::auth::Session), Error>
pub fn withdraw<H: store::Host>(host: &mut H, _held0: &crate::auth::Session, account: u32, amount: u64) -> Result<(bool, u64), Error>
```

The only way to a `Session` is a call to `login` that returned outputs, and `login` is proved to return outputs exactly when the two secrets are equal. An operation that uses one that needs a capability must declare the same need (`E0430`), so no other public entry leads to it.

The proved layer knows nothing about capabilities. It does not need to: nothing outside the crate can reach it.

## How it was verified

### Checks [verified]

```
fmt ok
clippy --workspace --all-targets -D warnings: Finished
build -p pacto-core --target wasm32-unknown-unknown: Finished
tests\architecture.rs   6 passed; 0 failed     (toolchain: Z3, rustc, cargo)
tests\compose.rs       10 passed; 0 failed
tests\cycle.rs         12 passed; 0 failed
tests\effects.rs        7 passed; 0 failed
tests\entities.rs       8 passed; 0 failed
tests\hygiene.rs        2 passed; 0 failed
tests\judge.rs         14 passed; 0 failed
tests\loops.rs          8 passed; 0 failed
tests\project.rs       12 passed; 0 failed
tests\verify.rs        14 passed; 0 failed
tests\architecture.rs   9 passed; 0 failed     (core, pure)
tests\effects.rs        6 passed; 0 failed
tests\entities.rs       5 passed; 0 failed
tests\frontend.rs       7 passed; 0 failed
tests\golden.rs         4 passed; 0 failed
tests\ir.rs             6 passed; 0 failed
tests\project.rs       13 passed; 0 failed
```

143 tests, 15 of them new. The golden directory gained 8 files and no existing file changed.

The project's own limit fired during this phase: clippy rejected the parser's clause function at 41 lines against a limit of 40, and I split it. The limits of phase 0 are doing their job on the code that enforces limits.

### What the new tests establish [verified]

Layers, on contracts alone:

- A project that follows its layers compiles, and each module records its layer.
- A dependency against the layers is one error, with this text, on line 3 of the contract that wrote it: `` `teller` is in layer `services`, which may not depend on layer `ports` (`store`) ``.
- A layer with `effects = []` rejects an operation with `storage`.
- A module in no layer and a module in two are both errors.
- Four kinds of wrong declaration are reported as configuration: an unknown module, an unknown layer, an unknown effect, and two layers that depend on each other.
- A shared module that uses a module outside `shared/` is rejected; move the other module under `shared/` and it is accepted.

Quotas, with Z3:

- Two branches with one write each satisfy `quota: storage <= 1`.
- One write before an `if` and another in one arm does not, and the counterexample is the input that takes that arm (`urgent = true`).
- Two calls to an operation with quota 2 and one direct call satisfy a quota of 5; three such calls do not.
- A call to an operation with the effect and no quota, and a call inside a loop, are each rejected with a message that says why it cannot be counted.

Capabilities, with cargo:

- A shell logs in with a wrong PIN (`Err(WrongPin)`), with the right one, and withdraws twice with the session it got: `Ok((true, 300))`, then `Ok((false, 0))`.
- The same shell with `auth::Session { _granted: () }` in place of the login does not compile: rustc says the field is private.
- The propagation rule: `drain` using `withdraw` without `needs` is `E0430`; an external operation cannot take `needs`; a capability and an entity cannot share a name.

Layers, through the tool:

- In a built project, adding to a `core` module an operation that reads storage produces exactly two errors, both `E0440`, both in `contracts/auth.pacto`: the dependency and the effect.
- A `[[layer]]` table with a misspelt key is `E0003`.
- `pacto map` shows the layer of each module.

### A real model [verified, one run]

Claude Haiku through `claude -p`, no tools, the three operations of the new specification:

```
operations: 3, accepted: 3, first_attempt_rate: 1.0, mean_attempts: 1.0
```

Its `withdraw` stayed within the quota (one read, one write) and returned `(false, balance)` when the write failed, where my recorded body returns the new balance with `done = false`. Both satisfy the contract.

Across the four phases a real model was asked for 20 operations (6 over MCP, 7 with entities, 4 with effects and secrets, 3 here) and every one was accepted at the first attempt. No real model has yet failed a proof in this project.

### Not verified

- **Layers on a project of real size.** The largest project tested has five modules.
- **That `uses` is the whole dependency graph in every case.** It rests on the body subset rejecting any call not listed (`E0412`), which is tested, and on nothing else in the subset being able to name another module. I believe that holds; I did not attempt to break it systematically.
- **Quotas against a run.** The proof counts calls in the formula. No test counts the calls a host actually receives and compares.
- Linux and macOS.

## Decisions: pros and cons

### The architecture is checked on contracts, and declared in `pacto.toml`

- For: nothing is extracted from generated Rust, so the check is exact and runs before any code exists.
- For: an agent asked to add an operation in the wrong place is told so at `pacto check`, with the rule and the line.
- Against: the shell is outside it. Hand-written code can call any public entry of any module in any order; layers constrain what Pacto generates, not what a person writes around it.
- Against: layers are lists of module names. No patterns, no "everything under `adapters/`". A new module has to be added to a layer by hand, and the error for forgetting is clear but it is still a step.
- Against: one flat set of layers. No nesting, no rule per pair of modules.

### One budget, and it is not the one the design named

The original design listed latency, memory and complexity. I implemented none of them and implemented a count of effect uses.

- For: it is provable with what exists. The executor already knows every call and the condition it happens under.
- For: it is the budget that matters at the edge of a system: how many times one request hits storage or the network.
- Against: it does not bound time or memory in any way.
- Against: nothing inside a loop can be counted, so an operation that writes `n` records has no quota at all. A bound that depends on an input (`storage <= n`) is not expressible.
- Against: a quota is optional, and an operation without one makes every caller's quota unprovable. The rule spreads upward like effects do.
- [opinion] Complexity of generated code is already limited project-wide (lines and cyclomatic complexity, since the MVP). Bounding the number of loop iterations would be the next provable step: the `decreases` measure a loop already carries is an upper bound on its turns.

Other tools bound the solver, not the program: Dafny's `{:resource_limit}`, Verus's `rlimit`, Lean's `maxHeartbeats`, Kani's `unwind` [reference R38]. Deriving worst-case resource bounds of a program automatically is what Resource Aware ML does for OCaml [reference R39]; Pacto does nothing of that kind.

### Capabilities as types with a private constructor

- For: no run-time check, nothing to forget, and the failure is a compile error in the shell.
- For: the path to the capability is proved code. "A `Session` exists only if the PIN matched" is a consequence of `login`'s contract, not a convention.
- Against: a capability is not bound to anything. A `Session` obtained for one account authorises a withdrawal from any account, forever, as many times as the holder likes. Binding it to a value (a session *for* account 7) needs a capability with fields and contracts that mention them.
- Against: it does not expire and cannot be revoked.
- Against: it protects the public surface of one generated crate. It says nothing across a process boundary: a capability cannot be sent over the network.
- Against: `grants` hands it out on any returned output. An operation that returns `(ok: bool)` and grants a capability grants it when `ok` is false. The grant has to be tied to an `error` clause to mean anything, and nothing checks that the author did so.

"Capability" here means an unforgeable value that authorises a call, as in capability-based security [references R31, R32, R34]. It is unrelated to Pony's reference capabilities, which control aliasing [reference R40].

### Effects and failures do not meet in a contract

This phase made a limit of phase 3 visible. `withdraw` cannot say "returns `InsufficientBalance` when the stored balance is below the amount", because an `error` clause is a condition on the inputs, and the stored balance is not an input: it is what the host answered. For the same reason its `ensures` cannot relate `left` to the balance that was read.

So for an operation with effects the verifier proves: no run-time failure, the preconditions of everything it calls, its quota, and its secrets. It does not prove that the operation does the right thing with what the host returned, because the contract has no way to say what that is.

[opinion] This is the most important gap in the language as it stands. The fix is a way for a contract to name the results of the external calls it makes (a history, or ghost outputs), and it is a design question, not an afternoon.

## How others solve the same problems

| Problem | Elsewhere | Pacto after this phase |
| --- | --- | --- |
| Architecture rules that fail a build | ArchUnit: "check dependencies between packages and classes, layers and slices, check for cyclic dependencies" as unit tests, on compiled code [R35] | The same kinds of rule, on contracts, before code exists |
| Who may depend on what | Bazel: "Target visibility controls who may depend on your target"; a violation fails the build [R37] | Per layer, in `pacto.toml` |
| Banning dependencies | cargo-deny's `bans` check denies or allows specific crates [R36] | Not applicable to crates; the analogous rule is a layer's `uses` |
| Budgets | Verifiers bound the solver's work per function [R38]. RaML computes resource bounds for programs [R39] | A proved count of effect uses per call. No bound on time or memory |
| Authority to call | cap-std and WASI give access to external resources through capabilities, with no ambient authority [R31, R32]; Austral requires code to hold a capability to use a resource [R34] | The same idea applied to operations of the project itself: a value that must be held to call them |

Not verified, stated as opinion: I know of no verification tool that reads layer rules from a project file and applies them to specifications. I did not search for one.

## Possibilities and evolution

- **Contracts that can talk about what the host returned.** See above; this is the gap that limits everything built on effects.
- **Capabilities with fields**: a `Session` for an account, a `Grant` up to an amount, with contracts over those fields.
- **Quotas that depend on inputs**, and loop bounds from `decreases`.
- **Layer rules by path**, and a default layer.
- **Rules about the shell**: a lint for which modules' public entries a given part of the shell may call.
- **A report of the architecture**: `pacto map` already has the graph and the layers; drawing it is a small step.
- **Concurrency.** Still out of scope, as the route said. The host is `&mut`, operations are functions, and nothing here has a notion of two things happening at once.

## What only an AI can exploit

Opinion throughout.

- **Rules of architecture are instructions an agent follows literally, and a team negotiates.** "The core has no effects" survives in a human codebase until the first deadline. Here an agent that tries gets `E0440` with the rule and the line, and it has no deadline. The value of a layer rule is proportional to how mechanically it is applied, and that favours a tool with no judgment.
- **The map plus the layers is a complete briefing.** An agent that reads `pacto map` now sees, for every module, what layer it is in, what it may use, what it touches, what it needs to be called and how often it may hit storage. A person would want a diagram and a conversation. For a model that list is the diagram.
- **A capability turns a security review into a type error.** A person reviewing a shell asks "can this be reached without logging in?" and reads call paths. With the capability in the signature the question is answered by whether the shell compiles, and an agent writing the shell cannot produce the wrong answer.
- **Quotas are cheap for a generator to respect and tedious for a person to maintain.** Keeping "two storage calls" true across refactors is discipline. For a generator it is one more line of the contract, and the verifier counts.
- **The limit, again:** 20 operations by a real model, 20 accepted at the first attempt. Across this whole route the verifier has not once corrected a model. What it corrected was me: a contract with an invariant no output could meet, and two bodies I expected to be rejected as leaks that leaked nothing. A fourth mistake, a log that received the attempt count where I meant the outcome, the verifier could not see at all, because the contract allowed it; I found it by reading what the model wrote. The system that was designed to check machine-written code is, on this evidence, mostly a tool for finding out what a human-written contract actually says.

## State at the end of the route

- 143 tests passing; clippy and formatting clean; the core still builds for wasm.
- 44 valid specifications, 60 operations.
- All eight primitives of the original design have a form: refined types, operations, contracts, entities with invariants, effects, architecture, budgets (as quotas) and capabilities.
- One local commit per phase, and a second one in phase 0 for its report and the reference list. Nothing pushed.

Open, in the order I would take them:

1. Contracts over what the host returned.
2. A differential test between the run-time checks and the solver.
3. A real project, larger than five modules, built by an agent, to find out where the model starts to fail.
4. CI, which has never run: nothing was pushed.
5. Linux and macOS.

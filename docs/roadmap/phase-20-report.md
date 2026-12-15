# Phase 20 report: installing Pacto without Z3

Five things: `pacto setup` downloads Z3 into a directory of Pacto's own, a hash per platform pinned in the binary, a version check, `pacto doctor`, and releases that carry Z3. The plan was validated against other tools before any of it was written, and one point changed as a result.

Marks: **[verified]** I ran it; **[opinion]** my judgment; **[not verified]** stated without a check.

## Why the phase exists

A session that installed `pacto 0.1.0` from crates.io on another machine reported the wall it hits:

```
error[E0531]: solver not available
  → `z3` was not found; install it or set PACTO_Z3 to its path
```

**[verified]** Reproduced here with an empty `PATH` and no `PACTO_Z3`. The message names what is missing and nothing else: not which version, not where to get it, not an offer to fetch it.

## What was measured

**[verified] A newer Z3 changes nothing.** This is the finding that reshaped the plan. The same suite and the same benchmark were run twice on this machine, once against Z3 5.1.0 (the pinned version, installed from the official release) and once against Z3 5.5.0 (Homebrew's current bottle):

| | Z3 5.1.0 | Z3 5.5.0 |
| --- | --- | --- |
| `cargo test --workspace` | 236 passed, 0 failed | 236 passed, 0 failed |
| `pacto bench specs/valid --fixtures fixtures` | 81 of 81 accepted | 81 of 81 accepted |
| `first_attempt_rate` | 0.49 | 0.49 |
| `mean_attempts` | 1.51 | 1.51 |
| `mean_verify_ms` | 46.84 | 34.75 |

Not one golden file moved, not one recorded counterexample differed, and 5.5.0 proved the same bodies about 25% faster. **[verified]** The field session corroborates this independently: 79 of 79 operations of a real project (`sereno`, 15 modules) proved under 5.5.0 from Homebrew, exit code 0.

**[opinion]** The handoff's warning — that another Z3 version could change recorded values and timings — is not supported by any measurement taken so far. It was a reasonable precaution, not an observed fact.

**[verified] Only the executable is needed.** The macOS arm64 archive is 39,458,108 bytes and extracts to 110 MB, of which `bin/z3` is 26 MB. Copied alone to an empty directory, with none of the libraries, bindings or the 55 MB `libz3.a` beside it, it answers `Z3 version 5.1.0 - 64 bit` and solves. `otool -L` shows why: it links only `/usr/lib/libSystem.B.dylib` and `/usr/lib/libc++.1.dylib`. So an install can keep 26 MB of the 110 MB.

**[verified] The download and the check are cheap.** 4.23 s for the 39 MB archive; 0.13 s to hash it. Reading the version costs no measurable time.

**[verified] GitHub serves a SHA-256 per asset.** The releases API carries a populated `digest` for every asset of `z3-5.1.0`. Two independent downloads on this machine reproduced `81d29e934fd863079a74af35eecaeaef8047e0e12414d33ca322b358d68383db` for the macOS arm64 archive. The six platform archives and their hashes are recorded in the design note below.

**[verified] Z3 answers the version over SMT-LIB.** `(get-info :version)` returns `(:version "5.1.0")` on 5.1.0 and `(:version "5.5.0")` on 5.5.0 — cleaner to read than the `--version` line (`Z3 version 5.1.0 - 64 bit\n`), and it is what Verus uses [R81].

## What others do

**Nobody verifies the integrity of a solver download** [R80, R81, R82, R84, R85]. Not one tool surveyed compares a hash.

| Tool | Ships the solver | Downloads it | Checks the hash | Checks the version |
| --- | --- | --- | --- | --- |
| Kani [R80] | in the release tarball, not in the crate | `cargo kani setup`, and on first run | no — `curl -sSLf`, and no hashing crate among its three dependencies | no; pins the Rust toolchain instead |
| Verus [R81] | beside the binary | a developer script only | no | **yes, and panics**, with `--no-solver-version-check` to opt out |
| Dafny [R82] | in the GitHub zips; **not** in the NuGet package | no, fetched at package-build time | no; builds its own Z3 instead | reads it, does not enforce it |
| SPARK [R84] | all four provers | no | no (its `sha256sum` is a proof-cache key, not a check) | no; a missing prover is skipped in silence |
| Boogie [R84] | nothing | no | no | dead code that is never called |
| rustup [R83] | — | yes | **yes**, a two-tier hash chain | — |

Kani is the closest analogue: a crate published on crates.io that downloads a large binary on first use, into `~/.kani/kani-<VERSION>`, overridable with `KANI_HOME` [R80]. rustup is the precedent for doing it safely: a `.sha256` sidecar authenticates the manifest, and the manifest's per-artifact hashes authenticate each download [R83]. Z3 publishes no sidecar, so that chain has to be replaced by hashes pinned in Pacto's own source [R85].

**[opinion]** Verifying the hash would put Pacto ahead of every tool surveyed. It is also nearly free here: `sha2` is already a dependency of `pacto`, and hashing 39 MB costs 0.13 s.

## What the measurements say about the plan

Four of the five points survive as asked. One does not.

**Point 1, `pacto setup`: as asked.** Download into a directory of Pacto's own, offer it instead of failing. Kani does exactly this and names the precedent for the layout: `~/.pacto/z3-<version>/`, with an environment variable to override [R80]. Two refinements the measurements suggest: extract only `bin/z3` (26 MB, not 110 MB), and name the partial download after the version it is for, so an interrupted setup cannot be mistaken for another version's — Kani learned that one from a bug [R80].

**Point 2, a pinned hash per platform: as asked, and it is the strongest part of the plan.** No surveyed tool does it [R85]. The hashes go in Pacto's own source rather than being read from the API at download time: a digest served by the same party as the bytes guards against corruption, not against a compromised release [R85]. The asset names must be written out per platform, not built from the version — they embed the builder's OS and libc (`-arm64-osx-13.3`, `-x64-glibc-2.39`), a trap both Verus and Dafny hit [R81, R85].

**Point 3, the version check: not as asked.** The plan says to warn when Z3 is not 5.1.0. The measurements say 5.5.0 is not worth warning about: same proofs, same counterexamples, same benchmark, faster. **[opinion]** A warning on every run of a correct, faster solver is noise, and noise that the field session would have seen on all 79 of its operations. What is worth saying something about is a version Pacto has never been measured against — which, today, means *older* than 5.1.0, since nothing below it has been tried here. The useful shape is Verus's [R81]: one pinned constant, the version read at startup over `(get-info :version)`, and a flag to skip the check — but reporting it through `doctor` and only objecting when the version is below the floor, rather than warning whenever it is not exactly 5.1.0.

**[not verified]** No Z3 older than 5.1.0 has been run against this suite. The floor is therefore a decision, not a measurement: 5.1.0 is simply the oldest version known to work.

**Point 4, `pacto doctor`: as asked, and it absorbs what point 3 drops.** Which Z3, where it came from (`PACTO_Z3`, Pacto's own directory, the `PATH`, winget) and its version. It reports that a Pacto-installed copy *was* hash-verified when it was installed; it does not re-hash the 26 MB executable on every run, and the archive's hash would not match the executable alone anyway. The field session also found that `check --locked` needs `rustc` on the `PATH` and fails with `E0540` without it, so `doctor` should report rustc too — that is the other half of a working install.

**Point 5, releases carrying Z3: as asked, with one caveat.** Dafny's split is the warning [R82]: its GitHub zips carry Z3 and its NuGet package does not, so the same tool installed two ways gives two different guarantees. Pacto has the same split — a GitHub release can carry Z3, `cargo install pacto` cannot — which is precisely why points 1 and 4 matter for the crates.io path.

## How it downloads, which was a decision

`pacto` has no HTTP client. Its dependencies are seven, all common, and the workspace forbids `unsafe_code`. Downloading 39 MB means choosing:

- **Call `curl`** (and `Invoke-WebRequest` on Windows). No new dependency, nothing new to audit, and it is what Kani [R80] and Verus [R81] both do. **[verified]** `curl` 8.7.1 ships with macOS at `/usr/bin/curl`. **[not verified]** Its presence on a minimal Linux container or on Windows was not checked here.
- **Add `ureq` with rustls.** Self-contained, no reliance on a system tool, at the cost of roughly fifty new dependencies in a project that has seven.

**[opinion]** Calling `curl` fits this repository's austerity and matches both comparable tools. The dependency it adds is on a program that is present wherever `cargo install` already worked, and the hash check means a wrong or truncated download is caught regardless of what fetched it. **That is what was built**, with `Invoke-WebRequest` on Windows, and the failure message names the archive to fetch by hand when neither is there.

## What was built

- **`pacto setup`** (`setup.rs`, `solver_install.rs`): fetches the archive for the platform, checks it against the hash pinned in `solver_install.rs`, unpacks only `bin/z3` into `~/.pacto/z3-<version>/`, makes it runnable and asks it its version before calling it installed. `PACTO_HOME` overrides the directory. Idempotent: a second run keeps what is there, `--fresh` fetches again.
- **A hash per platform** for the six official archives, written in Pacto's own source rather than read from the server at download time.
- **`pacto doctor`**: the solver Pacto would use, resolved to a real path, where it came from (`PACTO_Z3`, Pacto's own install, the `PATH`, winget), its version, whether that version is below the floor — and `rustc`, because a field install found a machine can have Z3 and still fail.
- **A floor, not a pin** (`z3::below_floor`): Pacto objects only below 5.1.0, the oldest version measured here. Read over SMT-LIB with `(get-info :version)`, as Verus does [R81], tolerating a build suffix.
- **`E0531` now names the way out**, and `E0532` and `E0533` were added to the catalog.
- **`--version` and `--help`**, which a field install reported as answering `unknown option`.
- **Releases** (`.github/workflows/release.yml`): one archive per platform carrying `pacto` and the Z3 it was measured with, each checked against the same pinned hash, each proving a contract with its own bundled Z3 before being packed, and each published with a `.sha256` beside it — which Z3's own releases do not have [R85]. CI now checks the hash of the Z3 it downloads too.
- **Homebrew and winget manifests** under `packaging/`, which depend on their package manager's own Z3. Neither is submitted; both need a real release's hash.

## What was measured after building

**[verified] The whole cycle with no Z3 anywhere.** With `PACTO_Z3` unset and no `z3` on the `PATH`, `pacto setup` installed Z3 in 4.33 s, keeping 26 MB, and `pacto verify specs/valid/01_fee.pacto fee` then proved 4 obligations in 8 ms using it. `doctor` reported it as "installed by `pacto setup`" with "hash verified at the time".

**[verified] A tampered download is refused.** A stub `curl` on the `PATH` answered with 39,458,108 bytes — the exact expected size — of the wrong content. `setup` refused it with `E0533`, printed both hashes, installed nothing and left nothing behind, not even the partial file. A 1024-byte answer was refused earlier still, on the size. No tool surveyed does this [R80, R81, R82, R84].

**[verified] The old failure is no longer a dead end.** `check` without a solver now names `pacto setup`, the directory it would use, and the alternative of installing Z3 by hand.

**[verified] All six archives were downloaded and checked against the table.** Hash, byte count and the path of `z3` inside each one match what `solver_install.rs` pins, for every platform — the six hashes are reproductions of real downloads, not API readings. That removes the failure mode where `setup` works on one platform and cannot find the executable on another.

**[verified] The Linux archive is self-contained too**, which the design note had left open: its `z3` is 36 MB and links only `libc`, `libstdc++`, `libm` and `libgcc_s`. **[verified, then corrected]** `tar` extracts `z3.exe` out of the Windows archive — but only because the `tar` on macOS is libarchive's. **GNU tar does not read zip at all**, which a release dry run proved: the two macOS jobs passed and Linux x64, Linux arm64 and Windows all failed on `tar: This does not look like a tar archive`, right after `z3.zip: OK` from the hash check. `setup` now tries `unzip` first on Unix and `System32\tar.exe` first on Windows, falling back through the others, and says which ones it tried when none works. The lesson is that one platform's `tar` is not another's. **[not verified]** No Windows or Linux machine ran `setup` itself, or the extracted solver.

**[verified] Tests.** `crates/pacto/tests/setup.rs`: 7 tests, covering the refusal of a right-sized wrong download, a truncated one, the message when no solver is found, what `doctor` says with nothing installed and with `PACTO_Z3` set, that a newer Z3 is not an error, and that `--version` answers. They use a stub fetcher, so none of them reaches the network.

## The release, and what it proved

**[verified]** `v0.2.1` publishes five archives, each carrying `pacto` and the Z3 it was measured with, each with a `.sha256` beside it. Downloaded here and checked: the published hash matches, the archive holds `pacto`, `z3`, the README and both licences, and unpacking it and pointing `PACTO_Z3` at its own `z3` proved a contract in 11 ms — no `setup`, no package manager, no system change.

**[verified]** Every platform's job fetched Z3, verified it against the pinned hash, unpacked it, built `pacto` and proved a contract with that Z3 before the archive was packed. That is the first time the Windows path ran anywhere.

Three things the dry runs caught that a tag would otherwise have shipped broken: `cargo build --target` asking rustup for a target `rust-toolchain.toml` does not list; `tar` unable to read a zip outside macOS; and `publish` skipped because `needs:` counts a cancelled row — a runner that never arrived — as a failed one. **[opinion]** Running the workflow by hand before tagging was worth more than the care taken writing it.

## State

**[verified]** Suite 243 passed, 0 failed (236 before, 7 new). `cargo fmt --all --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, and `pacto-core` still builds for `wasm32-unknown-unknown` — the install lives in the CLI, and the core stays pure.

## Limits

- **`setup` itself was only ever run on macOS arm64.** Its unpacking step is now exercised on every platform by the release workflow, which fetches the same archive, checks the same hash and unpacks the same way, and then proves a contract with the result — green on Windows, Linux x64, Linux arm64 and both macs. What remains untried is `setup`'s own fetch (`Invoke-WebRequest` on Windows) and its install layout off macOS.
- The hashes are for the six archives of `z3-5.1.0`. A later Z3 needs its own, and its asset names cannot be derived from the version [R85].
- The Homebrew formula and the winget manifests carry placeholder hashes and have not been submitted to repositories Pacto does not own.
- `setup` downloads with `curl`, or `Invoke-WebRequest` on Windows. A machine without either cannot use it, and the message then says to download the archive by hand.
- The floor is 5.1.0 because nothing older has been tried, not because 5.0 was measured and found wanting.
- `doctor` reports `rustc` but not `cargo`, which `check` also uses for a project.

# Packaging

Three ways to install Pacto, and what each can promise about Z3.

| Way | Carries Z3 | What the user does |
| --- | --- | --- |
| GitHub release (`.github/workflows/release.yml`) | **yes**, the pinned version beside `pacto` | unpack and run |
| Homebrew (`pacto.rb`) | no, it depends on the `z3` formula | `brew install` |
| winget (`manifests/`) | no, it depends on `Microsoft.Z3` | `winget install` |
| `cargo install pacto` | no — a crate cannot carry a 26 MB binary | `pacto setup` |

Dafny is the warning here: its GitHub zips carry Z3 and its NuGet package does not, so the same
tool installed two ways gives two different guarantees [R82]. Pacto has the same split, which is
why `pacto setup` and `pacto doctor` exist: the paths that cannot carry Z3 can still get it, and
say which one they got.

Homebrew and winget both depend on their own Z3, which will usually be **newer** than the pinned
5.1.0. That is deliberate and safe: 5.5.0 was measured against this suite and proves the same
bodies as 5.1.0, faster (phase 20 report). `pacto doctor` says which version is in use.

These two manifests live here as the source of truth. They carry the real SHA-256 of each
`v0.2.1` archive, taken from the `.sha256` files the release publishes and checked against the
platform each URL names. The formula's Ruby parses and all five URLs answer 200.

Neither has been submitted: they go to repositories Pacto does not own — `homebrew-core` and
`microsoft/winget-pkgs` — and that is a pull request to make, not a file to commit here. Homebrew
also refuses to load a formula from an untrusted tap, so installing it locally to test means
either a published tap or turning that protection off; neither was done.

On a new version, every hash here changes. Whoever bumps it takes them from the new release's
`.sha256` files.

# The Z3 install: what phase 20 measured, for whoever builds it

Companion to `phase-20-report.md`. The numbers a `pacto setup` needs, so they are not gathered twice.

## The archives of z3-5.1.0

Read from the releases API on 2026-12-15, in the `digest` field of each asset [R85], and then **all six were downloaded and hashed on this machine**: every value below, every byte count, and the path of `z3` inside each archive is a reproduction, not an API reading.

| Platform | Asset | Bytes | SHA-256 |
| --- | --- | --- | --- |
| macOS arm64 | `z3-5.1.0-arm64-osx-13.3.zip` | 39,458,108 | `81d29e934fd863079a74af35eecaeaef8047e0e12414d33ca322b358d68383db` |
| macOS x86_64 | `z3-5.1.0-x64-osx-13.3.zip` | 42,094,469 | `f25cabdb01a32942a42227c36902c0846c759dcaabef4aca3b2e86331447f6ff` |
| Linux x86_64 | `z3-5.1.0-x64-glibc-2.39.zip` | 54,326,027 | `f47be8d27d3230e823bf1eeede2fe0abaca55bb78d0b59974370e6689a92284a` |
| Linux arm64 | `z3-5.1.0-arm64-glibc-2.38.zip` | 50,837,277 | `2832cfd43c6862fbaf78834b5f1e35d031b4a87e85456b696c1c6f609cd5609e` |
| Windows x86_64 | `z3-5.1.0-x64-win.zip` | 69,920,084 | `6ff368eaa2f9dc18acf244e736a074df877026bfc83abede6f327ebb95680535` |
| Windows arm64 | `z3-5.1.0-arm64-win.zip` | 79,830,880 | `82a21c5526ef47df895f43734aaea163caf92ce772502235817bcfc8daadcb40` |

The base URL is `https://github.com/Z3Prover/z3/releases/download/z3-5.1.0/`.

**The asset names cannot be derived from the version.** They carry the OS and libc of the machine Z3's CI built on — `-arm64-osx-13.3`, `-x64-glibc-2.39` — which move between Z3 releases. Both Verus and Dafny write them out by hand for this reason [R81, R85]. So must Pacto, and a Z3 upgrade means revisiting this table.

## What to extract

Only `bin/z3` (`bin/z3.exe` on Windows): 26 MB of the 110 MB the archive unpacks to. Verified on macOS arm64 — the executable links only `libSystem` and `libc++`, and solves with none of the archive's libraries, bindings or its 55 MB `libz3.a` beside it. The rest of the archive serves the Java, .NET and Python bindings, which Pacto does not use: it speaks SMT-LIB to a child process.

**[verified]** The Linux x64 executable is equally self-contained: 36 MB, linking only `libc.so.6`, `libstdc++.so.6`, `libm.so.6` and `libgcc_s.so.1`, read from the ELF of a real download whose hash matched. **[verified]** `tar -xf` pulls `bin/z3.exe` out of the Windows archive — a valid 18.8 MB PE32+ console executable — so the extraction step works there; `tar` reads zip on Windows 10 1803 and later. **[not verified]** `dumpbin /dependents` was never run on it, and no Windows machine has run it.

## Reading the version

`(get-info :version)` over stdin answers `(:version "5.1.0")` — measured on 5.1.0 and 5.5.0. Preferable to parsing `--version`, whose line is `Z3 version 5.1.0 - 64 bit\n`, and it is what Verus reads [R81]. Verus also tolerates a build suffix, `(:version "4.16.0 - build hashcode ...")`, so a parser should take the leading `x.y.z` and ignore what follows.

## Timings

Measured on macOS arm64, 2026-12-15: 4.23 s to download the 39 MB archive, 0.13 s to hash it, no measurable cost to read the version.

## Where it goes

`~/.pacto/z3-<version>/` with an environment variable to override, following Kani's `~/.kani/kani-<VERSION>` and `KANI_HOME` [R80]. Today `pacto` has no directory of its own; `z3.rs` knows only `PACTO_Z3`, the `PATH`, and winget's path on Windows.

Name a partial download for the version it is for. Kani's `is_leftover_bundle` matches only its own version's filename, with unit tests, because extracting another version's leftover "would install the wrong Kani" [R80].

## The lookup order this adds to

Today, from `z3.rs`: `PACTO_Z3`, then `z3` on the `PATH`, then winget. Pacto's own directory has to enter that list. Dafny's order is the reference — explicit path, then the bundled copy, then the `PATH` [R82] — which suggests Pacto's own copy should come before the `PATH`, so an install Pacto made and hashed wins over whatever else is around.

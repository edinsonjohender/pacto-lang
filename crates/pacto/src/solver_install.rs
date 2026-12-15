//! Z3 in a directory of Pacto's own: where it goes, and the archive each platform gets.
//!
//! Pacto does not bundle Z3, and `cargo install pacto` cannot carry it. So `pacto setup` fetches
//! the official release and checks it against a hash written here, rather than one the server
//! hands over with the bytes.

use pacto_core::diag::Diagnostic;
use std::path::{Path, PathBuf};

/// The version `setup` installs, and the oldest this suite has ever been run against.
pub const PINNED: &str = "5.1.0";

/// One official archive. The name carries the OS and libc of the machine Z3's CI built on, so it
/// cannot be built from the version: every upgrade revisits this table.
pub struct Archive {
    pub target: &'static str,
    pub asset: &'static str,
    pub bytes: u64,
    /// Of the archive, not of the executable inside it.
    pub sha256: &'static str,
    /// Where `z3` sits inside the archive.
    pub inner: &'static str,
}

/// `z3-5.1.0`, read from the releases API on 2026-12-15. The macOS arm64 and Linux x64 hashes were
/// reproduced by downloading them here; the other four were not downloaded.
const ARCHIVES: &[Archive] = &[
    Archive {
        target: "aarch64-apple-darwin",
        asset: "z3-5.1.0-arm64-osx-13.3.zip",
        bytes: 39_458_108,
        sha256: "81d29e934fd863079a74af35eecaeaef8047e0e12414d33ca322b358d68383db",
        inner: "z3-5.1.0-arm64-osx-13.3/bin/z3",
    },
    Archive {
        target: "x86_64-apple-darwin",
        asset: "z3-5.1.0-x64-osx-13.3.zip",
        bytes: 42_094_469,
        sha256: "f25cabdb01a32942a42227c36902c0846c759dcaabef4aca3b2e86331447f6ff",
        inner: "z3-5.1.0-x64-osx-13.3/bin/z3",
    },
    Archive {
        target: "x86_64-unknown-linux-gnu",
        asset: "z3-5.1.0-x64-glibc-2.39.zip",
        bytes: 54_326_027,
        sha256: "f47be8d27d3230e823bf1eeede2fe0abaca55bb78d0b59974370e6689a92284a",
        inner: "z3-5.1.0-x64-glibc-2.39/bin/z3",
    },
    Archive {
        target: "aarch64-unknown-linux-gnu",
        asset: "z3-5.1.0-arm64-glibc-2.38.zip",
        bytes: 50_837_277,
        sha256: "2832cfd43c6862fbaf78834b5f1e35d031b4a87e85456b696c1c6f609cd5609e",
        inner: "z3-5.1.0-arm64-glibc-2.38/bin/z3",
    },
    Archive {
        target: "x86_64-pc-windows-msvc",
        asset: "z3-5.1.0-x64-win.zip",
        bytes: 69_920_084,
        sha256: "6ff368eaa2f9dc18acf244e736a074df877026bfc83abede6f327ebb95680535",
        inner: "z3-5.1.0-x64-win/bin/z3.exe",
    },
    Archive {
        target: "aarch64-pc-windows-msvc",
        asset: "z3-5.1.0-arm64-win.zip",
        bytes: 79_830_880,
        sha256: "82a21c5526ef47df895f43734aaea163caf92ce772502235817bcfc8daadcb40",
        inner: "z3-5.1.0-arm64-win/bin/z3.exe",
    },
];

const BASE_URL: &str = "https://github.com/Z3Prover/z3/releases/download/z3-5.1.0/";

/// The archive for the machine this binary was built for.
pub fn archive() -> Result<&'static Archive, Diagnostic> {
    let target = current_target();
    ARCHIVES.iter().find(|archive| archive.target == target).ok_or_else(|| {
        Diagnostic::new(
            "E0532",
            format!("`pacto setup` has no Z3 {PINNED} for `{target}`; install Z3 {PINNED} yourself and set PACTO_Z3 to it"),
        )
    })
}

fn current_target() -> String {
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    let rest = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(target_os = "windows") {
        "pc-windows-msvc"
    } else {
        "unknown-linux-gnu"
    };
    format!("{arch}-{rest}")
}

impl Archive {
    pub fn url(&self) -> String {
        format!("{BASE_URL}{}", self.asset)
    }
}

/// `~/.pacto`, or what `PACTO_HOME` names. The same shape as Kani's `~/.kani` and `KANI_HOME`.
pub fn home() -> Result<PathBuf, Diagnostic> {
    if let Some(set) = std::env::var_os("PACTO_HOME") {
        return Ok(PathBuf::from(set));
    }
    let var = if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(var)
        .ok_or_else(|| Diagnostic::new("E0532", format!("`{var}` is not set, so Pacto has no home directory; set PACTO_HOME")))?;
    Ok(PathBuf::from(home).join(".pacto"))
}

/// Where a Pacto-installed Z3 lives. Stamped with the version, so two never collide.
pub fn installed() -> Result<PathBuf, Diagnostic> {
    let name = if cfg!(target_os = "windows") { "z3.exe" } else { "z3" };
    Ok(home()?.join(format!("z3-{PINNED}")).join(name))
}

/// The partial download, named for the version it is for: a leftover from an interrupted setup
/// can never be mistaken for another version's, which is a bug Kani had to fix.
pub fn partial(dir: &Path, archive: &Archive) -> PathBuf {
    dir.join(format!("{}.partial", archive.asset))
}

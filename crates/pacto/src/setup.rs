//! `pacto setup`: fetch the official Z3, check it against the pinned hash, keep the executable.
//!
//! No tool surveyed checks what it downloaded. Pacto does: the archive is hashed before anything
//! is extracted, against a value written in `solver_install`, not one the server sends along.

use crate::commands::Outcome;
use crate::solver_install::{self, Archive};
use pacto_core::diag::Diagnostic;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

/// Downloads Z3 unless it is already there, and answers where it ended up.
pub fn setup(force: bool) -> Result<Outcome, Diagnostic> {
    let archive = solver_install::archive()?;
    let target = solver_install::installed()?;
    if target.exists() && !force {
        let text = format!(
            "Z3 {} is already at {}\nnothing to do; `pacto setup --fresh` fetches it again",
            solver_install::PINNED,
            target.display()
        );
        return Ok(Outcome { ok: true, json: json!({"ok": true, "z3": target.to_string_lossy(), "action": "kept"}), text });
    }
    let dir = target.parent().ok_or_else(|| failed("the install path has no directory".to_string()))?;
    std::fs::create_dir_all(dir).map_err(|why| failed(format!("could not make {}: {why}", dir.display())))?;

    let download = solver_install::partial(dir, archive);
    fetch(archive, &download)?;
    let found = hash_of(&download)?;
    if found != archive.sha256 {
        let _ = std::fs::remove_file(&download);
        return Err(Diagnostic::new(
            "E0533",
            format!(
                "the download of {} does not match the hash Pacto has for it\n  expected {}\n  got      {found}\nnothing was installed",
                archive.asset, archive.sha256
            ),
        ));
    }
    extract(archive, &download, &target)?;
    let _ = std::fs::remove_file(&download);
    check_it_runs(&target)?;

    let text = format!(
        "Z3 {} installed at {}\n  from {}\n  sha256 {} verified\n",
        solver_install::PINNED,
        target.display(),
        archive.url(),
        archive.sha256
    );
    Ok(Outcome {
        ok: true,
        json: json!({"ok": true, "z3": target.to_string_lossy(), "action": "installed", "sha256": archive.sha256}),
        text,
    })
}

fn failed(why: String) -> Diagnostic {
    Diagnostic::new("E0532", why)
}

/// Downloads with the fetcher the system already has, the way Kani and Verus both do, rather than
/// carrying an HTTP stack and a TLS stack into a workspace of seven dependencies.
fn fetch(archive: &Archive, into: &Path) -> Result<(), Diagnostic> {
    let _ = std::fs::remove_file(into);
    let (program, args) = fetcher(&archive.url(), into);
    let status = Command::new(&program).args(&args).status().map_err(|why| {
        failed(format!(
            "could not run `{program}` to download Z3: {why}\ndownload {} yourself and set PACTO_Z3 to the z3 inside it",
            archive.url()
        ))
    })?;
    if !status.success() {
        let _ = std::fs::remove_file(into);
        return Err(failed(format!("`{program}` could not download {}", archive.url())));
    }
    let size = std::fs::metadata(into).map(|data| data.len()).unwrap_or(0);
    if size != archive.bytes {
        let _ = std::fs::remove_file(into);
        return Err(failed(format!("{} came down as {size} bytes, not the {} Pacto expects", archive.asset, archive.bytes)));
    }
    Ok(())
}

fn fetcher(url: &str, into: &Path) -> (String, Vec<String>) {
    let into = into.to_string_lossy().to_string();
    if cfg!(target_os = "windows") {
        let script = format!("$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -Uri '{url}' -OutFile '{into}'");
        ("powershell".to_string(), vec!["-NoProfile".to_string(), "-Command".to_string(), script])
    } else {
        ("curl".to_string(), vec!["-sSLf".to_string(), "-o".to_string(), into, url.to_string()])
    }
}

fn hash_of(file: &Path) -> Result<String, Diagnostic> {
    let bytes = std::fs::read(file).map_err(|why| failed(format!("could not read the download: {why}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Keeps only `bin/z3`: 26 MB of the 110 MB the archive holds. The rest is libraries and the
/// Java, .NET and Python bindings, and Pacto speaks SMT-LIB to a child process.
fn extract(archive: &Archive, from: &Path, to: &Path) -> Result<(), Diagnostic> {
    let dir = to.parent().unwrap_or(Path::new("."));
    let unpacked = dir.join(archive.inner);
    let mut tried = Vec::new();
    for (program, args) in unpackers(from, dir, archive.inner) {
        let ran = Command::new(&program).args(&args).status();
        if ran.is_ok_and(|status| status.success()) && unpacked.exists() {
            std::fs::rename(&unpacked, to).map_err(|why| failed(format!("could not move {} into place: {why}", unpacked.display())))?;
            if let Some(top) = archive.inner.split('/').next() {
                let _ = std::fs::remove_dir_all(dir.join(top));
            }
            return make_runnable(to);
        }
        tried.push(program);
    }
    Err(failed(format!(
        "none of {} could unpack {} from {}\nunpack it yourself and set PACTO_Z3 to the z3 inside it",
        tried.join(", "),
        archive.inner,
        archive.asset
    )))
}

/// Ways to pull one file out of a zip, in the order they are tried. Z3 ships zip archives, and
/// only libarchive's `tar` reads those: GNU tar does not, which is how a release built on macOS
/// and failed on Linux and on Git for Windows' bash. `unzip` is on Linux, and Windows carries
/// libarchive as `tar` under System32.
fn unpackers(from: &Path, dir: &Path, inner: &str) -> Vec<(String, Vec<String>)> {
    let from = from.to_string_lossy().to_string();
    let dir = dir.to_string_lossy().to_string();
    let tar =
        |program: &str| (program.to_string(), vec!["-xf".to_string(), from.clone(), "-C".to_string(), dir.clone(), inner.to_string()]);
    let unzip =
        ("unzip".to_string(), vec!["-o".to_string(), "-q".to_string(), from.clone(), inner.to_string(), "-d".to_string(), dir.clone()]);
    if cfg!(target_os = "windows") {
        // Not the `tar` a bash shell may put first, which can be GNU's.
        vec![tar("C:\\Windows\\System32\\tar.exe"), tar("tar"), tar("bsdtar"), unzip]
    } else {
        vec![unzip, tar("bsdtar"), tar("tar")]
    }
}

#[cfg(unix)]
fn make_runnable(path: &Path) -> Result<(), Diagnostic> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms =
        std::fs::metadata(path).map_err(|why| failed(format!("could not read the mode of {}: {why}", path.display())))?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).map_err(|why| failed(format!("could not make {} runnable: {why}", path.display())))
}

#[cfg(not(unix))]
fn make_runnable(_path: &Path) -> Result<(), Diagnostic> {
    Ok(())
}

/// A hash that matches still leaves the question of whether it runs on this machine.
fn check_it_runs(path: &Path) -> Result<(), Diagnostic> {
    let found =
        crate::z3::version_of(path).ok_or_else(|| failed(format!("{} was installed but does not answer `--version`", path.display())))?;
    if found != solver_install::PINNED {
        return Err(failed(format!("{} answers version {found}, not the {} Pacto installed", path.display(), solver_install::PINNED)));
    }
    Ok(())
}

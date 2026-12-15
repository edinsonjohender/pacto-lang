//! Installing the solver: where it goes, what is refused, and what `doctor` reports.
//!
//! Nothing here reaches the network. The download is a stub on `PATH` that answers with bytes of
//! Pacto's choosing, which is how a tampered or truncated archive is tested at all.

use std::path::{Path, PathBuf};
use std::process::Command;

fn pacto() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_pacto"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pacto-setup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the scratch directory is made");
    dir
}

/// A `curl` that writes however many bytes the test asks for, instead of fetching anything.
fn stub_curl(dir: &Path, bytes: usize) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("the stub directory is made");
    let script = format!(
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do case \"$1\" in -o) out=\"$2\"; shift 2;; *) shift;; esac; done\nhead -c {bytes} /dev/zero > \"$out\"\n"
    );
    let path = bin.join("curl");
    std::fs::write(&path, script).expect("the stub is written");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("the stub is runnable");
    }
    bin
}

fn run(args: &[&str], home: &Path, path: Option<&Path>) -> (String, bool) {
    let mut command = Command::new(pacto());
    command.args(args).env("PACTO_HOME", home).env_remove("PACTO_Z3");
    if let Some(dir) = path {
        command.env("PATH", format!("{}:/usr/bin:/bin", dir.display()));
    }
    let output = command.output().expect("pacto runs");
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    (text, output.status.success())
}

#[test]
#[cfg(unix)]
fn a_download_of_the_right_size_and_the_wrong_bytes_is_refused() {
    let dir = scratch("tampered");
    // The size this platform expects, so the refusal is the hash's and not the size's.
    let stub = stub_curl(&dir, expected_bytes());
    let (text, ok) = run(&["setup"], &dir, Some(&stub));
    assert!(!ok, "a download that does not match its hash is not an install: {text}");
    assert!(text.contains("E0533"), "{text}");
    assert!(text.contains("nothing was installed"), "{text}");
    let left: Vec<PathBuf> = walk(&dir.join("z3-5.1.0"));
    assert!(left.is_empty(), "nothing is kept, not even the download: {left:?}");
}

#[test]
#[cfg(unix)]
fn a_truncated_download_is_refused_before_it_is_hashed() {
    let dir = scratch("short");
    let stub = stub_curl(&dir, 1024);
    let (text, ok) = run(&["setup"], &dir, Some(&stub));
    assert!(!ok, "{text}");
    assert!(text.contains("1024 bytes"), "the size it came down as is named: {text}");
}

#[test]
fn without_a_solver_the_error_names_the_command_that_fixes_it() {
    let dir = scratch("nosolver");
    let (text, ok) = run(&["check", "../../specs/valid/01_fee.pacto"], &dir, Some(Path::new("/nonexistent")));
    assert!(!ok, "{text}");
    assert!(text.contains("E0531"), "{text}");
    assert!(text.contains("pacto setup"), "the way out is in the message: {text}");
}

#[test]
fn doctor_reports_a_missing_solver_and_a_missing_rustc() {
    let dir = scratch("doctor-empty");
    let (text, ok) = run(&["doctor"], &dir, Some(Path::new("/nonexistent")));
    assert!(!ok, "{text}");
    assert!(text.contains("solver   not found"), "{text}");
    assert!(text.contains("rustc    not found"), "a solver alone is not a working install: {text}");
}

#[test]
fn doctor_names_the_solver_it_would_use_and_where_it_came_from() {
    let Some(z3) = found_z3() else { return };
    let dir = scratch("doctor-named");
    let output = Command::new(pacto()).arg("doctor").env("PACTO_HOME", &dir).env("PACTO_Z3", &z3).output().expect("pacto runs");
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(text.contains("the PACTO_Z3 variable"), "where it came from: {text}");
    assert!(text.contains(&z3.display().to_string()), "which one: {text}");
}

/// A version Pacto was never measured against is the only one it objects to.
#[test]
fn a_newer_solver_is_not_an_error() {
    let Some(z3) = found_z3() else { return };
    let Some(version) = version_of(&z3) else { return };
    if version == "5.1.0" {
        return;
    }
    let dir = scratch("doctor-newer");
    let output = Command::new(pacto()).arg("doctor").env("PACTO_HOME", &dir).env("PACTO_Z3", &z3).output().expect("pacto runs");
    assert!(output.status.success(), "a newer Z3 proves the same bodies, measured: {}", String::from_utf8_lossy(&output.stdout));
}

#[test]
fn the_version_flag_answers_instead_of_failing() {
    let output = Command::new(pacto()).arg("--version").output().expect("pacto runs");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("pacto "));
}

/// How many bytes `setup` expects here. Asking Pacto keeps the test honest on every platform:
/// hard-coding one platform's size made this pass on macOS and fail on Linux, on the size rather
/// than on the hash it meant to exercise.
fn expected_bytes() -> usize {
    let dir = scratch("sizeprobe");
    let stub = stub_curl(&dir, 1);
    let (text, _) = run(&["setup"], &dir, Some(&stub));
    let after = text.split("not the ").nth(1).expect("the refusal names the size it wanted");
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().expect("that size is a number")
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
}

fn found_z3() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("PACTO_Z3") {
        return Some(PathBuf::from(named));
    }
    let output = Command::new("which").arg("z3").output().ok()?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
}

fn version_of(z3: &Path) -> Option<String> {
    let output = Command::new(z3).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    text.split_whitespace().nth(2).map(str::to_string)
}

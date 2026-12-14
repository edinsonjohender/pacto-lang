//! The generators the command line ships: an external command, and recorded attempts.

use pacto_core::diag::Diagnostic;
pub use pacto_core::prompt::{parse_output, prompt, Generator, Proposal, Request};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Runs an external command: prompt on stdin, structured answer on stdout.
pub struct CommandGenerator {
    pub command: String,
}

impl Generator for CommandGenerator {
    fn name(&self) -> String {
        format!("command:{}", self.command)
    }

    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic> {
        let failed = |why: String| Diagnostic::new("E0702", format!("`{}`: {why}", self.command));
        let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
        let mut child = Command::new(shell)
            .args([flag, &self.command])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let text = prompt(request);
        let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
        let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
        let _ = writer.join();
        if !output.status.success() {
            return Err(failed(String::from_utf8_lossy(&output.stderr).trim().to_string()));
        }
        parse_output(&String::from_utf8_lossy(&output.stdout))
    }
}

/// Replays recorded attempts from `<dir>/<operation>/<attempt>.rs`. Deterministic: for tests and benchmarks.
pub struct FixtureGenerator {
    pub dir: PathBuf,
}

impl Generator for FixtureGenerator {
    fn name(&self) -> String {
        "fixtures".to_string()
    }

    fn generate(&mut self, request: &Request) -> Result<Proposal, Diagnostic> {
        let file = self.dir.join(&request.op.name).join(format!("{}.rs", request.attempt));
        match std::fs::read_to_string(&file) {
            Ok(body) => Ok(Proposal { body, spec_change: None }),
            Err(error) => Err(Diagnostic::new("E0702", format!("{}: {error}", file.display()))),
        }
    }
}

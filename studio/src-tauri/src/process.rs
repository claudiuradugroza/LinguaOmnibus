use std::path::PathBuf;

use crate::error::{CommandError, CommandResult};

#[derive(Debug, Clone)]
pub struct ProcessOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// Run a child process off the UI thread and capture its output.
///
/// A non-zero exit code is *not* an error here: several commands (test
/// suites, parity scripts, user programs) report failure through their exit
/// code and output. Callers decide whether that is a `CommandError`.
pub async fn run(bin: PathBuf, args: Vec<String>, cwd: PathBuf) -> CommandResult<ProcessOutput> {
    let label = format!("{} {}", bin.display(), args.join(" "));
    tauri::async_runtime::spawn_blocking(move || {
        let output = std::process::Command::new(&bin)
            .args(&args)
            .current_dir(&cwd)
            .output()
            .map_err(|e| CommandError::io(&format!("failed to run {}", bin.display()), e))?;
        Ok(ProcessOutput {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            exit_code: output.status.code().unwrap_or(-1),
        })
    })
    .await
    .map_err(|e| CommandError::new("join", format!("{label}: task failed: {e}")))?
}

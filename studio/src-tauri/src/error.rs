use serde::Serialize;

/// Structured error returned to the UI. Tauri serializes it as the rejection
/// value of `invoke()`, so the frontend can show a useful message instead of
/// an opaque string.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub kind: String,
    pub message: String,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CommandError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    pub fn io(context: &str, error: std::io::Error) -> Self {
        Self::new("io", format!("{context}: {error}"))
    }

    pub fn exit(
        command: &str,
        exit_code: Option<i32>,
        stdout: String,
        stderr: String,
    ) -> Self {
        let message = if stderr.trim().is_empty() {
            format!("{command} exited with {exit_code:?}")
        } else {
            format!("{command} exited with {exit_code:?}: {}", stderr.trim())
        };
        Self {
            kind: "exit".into(),
            message,
            exit_code,
            stdout,
            stderr,
        }
    }
}

pub type CommandResult<T> = Result<T, CommandError>;

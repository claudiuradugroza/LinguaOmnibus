use std::time::Instant;

use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::process;
use crate::state::AppState;
use crate::temp::TempSource;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub severity: String,
    pub message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocCheckResult {
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub file_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocRunResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub duration_ms: u64,
}

#[derive(Serialize)]
pub struct LocAstResult {
    pub canonical: serde_json::Value,
}

#[tauri::command]
pub async fn loc_check(
    state: State<'_, AppState>,
    source: String,
    language: String,
) -> CommandResult<LocCheckResult> {
    loc_check_impl(state.inner(), source, language).await
}

#[tauri::command]
pub async fn loc_run(
    state: State<'_, AppState>,
    source: String,
    language: String,
) -> CommandResult<LocRunResult> {
    loc_run_impl(state.inner(), source, language).await
}

#[tauri::command]
pub async fn loc_dump_ast(
    state: State<'_, AppState>,
    source: String,
    language: String,
) -> CommandResult<LocAstResult> {
    loc_dump_ast_impl(state.inner(), source, language).await
}

#[tauri::command]
pub async fn loc_emit_lir(
    state: State<'_, AppState>,
    source: String,
    language: String,
) -> CommandResult<String> {
    loc_emit_lir_impl(state.inner(), source, language).await
}

pub async fn loc_check_impl(
    state: &AppState,
    source: String,
    language: String,
) -> CommandResult<LocCheckResult> {
    let temp = TempSource::new(&source, &language)?;
    let output = process::run(
        state.loc.clone(),
        vec!["check".into(), temp.file.display().to_string()],
        state.repo_root.clone(),
    )
    .await?;
    let ok = output.exit_code == 0;
    let diagnostics = if ok {
        Vec::new()
    } else {
        parse_diagnostics(&output.stderr)
    };
    Ok(LocCheckResult {
        ok,
        diagnostics,
        file_count: 1,
    })
}

pub async fn loc_run_impl(
    state: &AppState,
    source: String,
    language: String,
) -> CommandResult<LocRunResult> {
    let temp = TempSource::new(&source, &language)?;
    let start = Instant::now();
    let output = process::run(
        state.loc.clone(),
        vec!["run".into(), temp.file.display().to_string()],
        state.repo_root.clone(),
    )
    .await?;
    Ok(LocRunResult {
        stdout: output.stdout,
        stderr: output.stderr,
        exit_code: output.exit_code,
        duration_ms: start.elapsed().as_millis() as u64,
    })
}

pub async fn loc_dump_ast_impl(
    state: &AppState,
    source: String,
    language: String,
) -> CommandResult<LocAstResult> {
    let temp = TempSource::new(&source, &language)?;
    let output = process::run(
        state.loc.clone(),
        vec![
            "dump-ast".into(),
            "--canonical".into(),
            temp.file.display().to_string(),
        ],
        state.repo_root.clone(),
    )
    .await?;
    if output.exit_code != 0 {
        return Err(CommandError::exit(
            "loc dump-ast",
            Some(output.exit_code),
            output.stdout,
            output.stderr,
        ));
    }
    let canonical = serde_json::from_str(&output.stdout).map_err(|e| {
        CommandError::new(
            "parse",
            format!("loc dump-ast did not return valid JSON: {e}"),
        )
    })?;
    Ok(LocAstResult { canonical })
}

pub async fn loc_emit_lir_impl(
    state: &AppState,
    source: String,
    language: String,
) -> CommandResult<String> {
    let temp = TempSource::new(&source, &language)?;
    let output = process::run(
        state.loc.clone(),
        vec!["emit-lir".into(), temp.file.display().to_string()],
        state.repo_root.clone(),
    )
    .await?;
    if output.exit_code != 0 {
        return Err(CommandError::exit(
            "loc emit-lir",
            Some(output.exit_code),
            output.stdout,
            output.stderr,
        ));
    }
    Ok(output.stdout)
}

/// The compiler prints `error: <CODE>: <message>` lines. Line/column spans are
/// not part of the CLI output yet, so diagnostics carry the message with zero
/// positions until `loc` exposes spans.
fn parse_diagnostics(stderr: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for line in stderr.lines() {
        let trimmed = line.trim();
        let (severity, message) = if let Some(rest) = trimmed.strip_prefix("error: ") {
            ("error", rest)
        } else if let Some(rest) = trimmed.strip_prefix("warning: ") {
            ("warning", rest)
        } else if let Some(rest) = trimmed.strip_prefix("note: ") {
            ("info", rest)
        } else {
            continue;
        };
        diagnostics.push(Diagnostic {
            file: "main.lo".into(),
            line: 0,
            column: 0,
            severity: severity.into(),
            message: message.into(),
        });
    }
    if diagnostics.is_empty() && !stderr.trim().is_empty() {
        diagnostics.push(Diagnostic {
            file: "main.lo".into(),
            line: 0,
            column: 0,
            severity: "error".into(),
            message: stderr.trim().into(),
        });
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::available;

    const HELLO: &str = "#lingua: EN\nfunction main() returns Unit:\n    print(\"hello\")\n    return ()\n";

    /// Integration tests need a built `loc`; they return early otherwise so a
    /// frontend-only checkout still passes `cargo test`.
    fn test_state() -> Option<AppState> {
        let state = AppState::discover();
        if !available(&state.loc) {
            eprintln!("skipping: loc not found at {}", state.loc.display());
            return None;
        }
        Some(state)
    }

    #[test]
    fn checks_valid_source() {
        let Some(state) = test_state() else { return };
        let result = tauri::async_runtime::block_on(loc_check_impl(
            &state,
            HELLO.into(),
            "en".into(),
        ))
        .unwrap();
        assert!(result.ok, "diagnostics: {:?}", result.diagnostics);
        assert!(result.diagnostics.is_empty());
    }

    #[test]
    fn reports_diagnostics_for_invalid_source() {
        let Some(state) = test_state() else { return };
        let source = "#lingua: EN\nfunction main() returns Unit:\n    missing_variable\n    return ()\n";
        let result = tauri::async_runtime::block_on(loc_check_impl(
            &state,
            source.into(),
            "en".into(),
        ))
        .unwrap();
        assert!(!result.ok);
        assert!(!result.diagnostics.is_empty());
    }

    #[test]
    fn runs_a_program() {
        let Some(state) = test_state() else { return };
        let result = tauri::async_runtime::block_on(loc_run_impl(
            &state,
            HELLO.into(),
            "en".into(),
        ))
        .unwrap();
        assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
        assert!(result.stdout.contains("hello"));
    }

    #[test]
    fn dumps_the_canonical_ast() {
        let Some(state) = test_state() else { return };
        let result = tauri::async_runtime::block_on(loc_dump_ast_impl(
            &state,
            HELLO.into(),
            "en".into(),
        ))
        .unwrap();
        assert_eq!(result.canonical["kind"], "File");
    }

    #[test]
    fn emits_lir() {
        let Some(state) = test_state() else { return };
        let lir = tauri::async_runtime::block_on(loc_emit_lir_impl(
            &state,
            HELLO.into(),
            "en".into(),
        ))
        .unwrap();
        assert!(lir.contains("module main"), "lir: {lir}");
    }
}

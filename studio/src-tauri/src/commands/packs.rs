use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::process;
use crate::state::AppState;

/// Packs exercised end-to-end by the example/parity/backend suites.
const EXERCISED: &[&str] = &["en", "ro", "de", "ja", "es", "ru", "fr", "ar", "zh"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackInfo {
    pub name: String,
    pub code: String,
    pub keyword_count: usize,
    pub exercised: bool,
}

#[derive(Serialize)]
pub struct Collision {
    pub pack: String,
    pub keyword: String,
    pub note: String,
}

#[tauri::command]
pub async fn list_packs(state: State<'_, AppState>) -> CommandResult<Vec<PackInfo>> {
    let repo_root = state.repo_root.clone();
    tauri::async_runtime::spawn_blocking(move || read_packs(&repo_root))
        .await
        .map_err(|e| CommandError::new("join", format!("list-packs task failed: {e}")))?
}

#[tauri::command]
pub async fn keyword_collisions(state: State<'_, AppState>) -> CommandResult<Vec<Collision>> {
    let repo_root = state.repo_root.clone();
    let output = process::run(
        state.python.clone().into(),
        vec!["ci/keyword_collision_check.py".into()],
        repo_root,
    )
    .await?;
    if output.exit_code != 0 && output.stdout.trim().is_empty() {
        return Err(CommandError::exit(
            "keyword_collision_check",
            Some(output.exit_code),
            output.stdout,
            output.stderr,
        ));
    }
    Ok(parse_collisions(&output.stdout))
}

fn read_packs(repo_root: &Path) -> CommandResult<Vec<PackInfo>> {
    let packs_dir = repo_root.join("langpacks");
    let entries = std::fs::read_dir(&packs_dir)
        .map_err(|e| CommandError::io(&format!("cannot read {}", packs_dir.display()), e))?;
    let mut packs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let code = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let keywords_path = path.join("keywords.json");
        if !keywords_path.exists() {
            continue;
        }
        let text = std::fs::read_to_string(&keywords_path)
            .map_err(|e| CommandError::io(&format!("cannot read {}", keywords_path.display()), e))?;
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
            CommandError::new(
                "parse",
                format!("invalid {}: {e}", keywords_path.display()),
            )
        })?;
        let name = json
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&code)
            .to_string();
        let keyword_count = json
            .get("keywords")
            .and_then(|v| v.as_object())
            .map(|keywords| {
                keywords
                    .values()
                    .filter_map(|v| v.as_array())
                    .map(|words| words.len())
                    .sum()
            })
            .unwrap_or(0);
        packs.push(PackInfo {
            name,
            exercised: EXERCISED.contains(&code.as_str()),
            code,
            keyword_count,
        });
    }
    packs.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(packs)
}

/// Parse the checker's indented `  <lang>: <message>` lines (warnings and
/// errors). Unindented lines are section headers or the final `OK:` summary.
fn parse_collisions(stdout: &str) -> Vec<Collision> {
    let mut collisions = Vec::new();
    for line in stdout.lines() {
        if !line.starts_with("  ") {
            continue;
        }
        let trimmed = line.trim();
        let Some((pack, note)) = trimmed.split_once(": ") else {
            continue;
        };
        if pack.is_empty()
            || pack.len() > 8
            || !pack
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        let keyword = note
            .split('\'')
            .nth(1)
            .unwrap_or_default()
            .to_string();
        collisions.push(Collision {
            pack: pack.to_string(),
            keyword,
            note: note.to_string(),
        });
    }
    collisions
}

#[cfg(test)]
mod tests {
    use super::{parse_collisions, read_packs};
    use crate::state::AppState;

    #[test]
    fn reads_all_language_packs() {
        let state = AppState::discover();
        let packs = read_packs(&state.repo_root).unwrap();
        assert_eq!(packs.len(), 30, "expected 30 language packs");
        let spanish = packs.iter().find(|p| p.code == "es").unwrap();
        assert!(spanish.exercised);
        assert!(packs.iter().all(|p| !p.name.is_empty() && p.keyword_count > 0));
    }

    #[test]
    fn parses_indented_warning_lines() {
        let output = "WARNINGS:\n  es: keyword 'y' (KW_AND) collides with common identifier\n\nOK: 30 language packs validated. Warnings: 1\n";
        let collisions = parse_collisions(output);
        assert_eq!(collisions.len(), 1);
        assert_eq!(collisions[0].pack, "es");
        assert_eq!(collisions[0].keyword, "y");
    }

    #[test]
    fn ignores_summary_lines() {
        let output = "ERRORS:\n  ro: duplicate keyword phrase 'dacă' in KW_IF and KW_WHILE\nTotal errors: 1, warnings: 0\n";
        let collisions = parse_collisions(output);
        assert_eq!(collisions.len(), 1);
        assert_eq!(collisions[0].pack, "ro");
    }
}

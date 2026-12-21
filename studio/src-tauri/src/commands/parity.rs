use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::process::{self, ProcessOutput};
use crate::state::AppState;

#[derive(Serialize, Clone)]
pub struct ParityGroup {
    pub id: String,
    pub languages: Vec<String>,
    pub status: String, // "pass" | "fail" | "skip"
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParityResult {
    pub groups: Vec<ParityGroup>,
    pub total_groups: usize,
    pub total_variants: usize,
    pub identical_groups: usize,
    pub raw_output: String,
}

#[derive(Serialize)]
pub struct EquivalencePair {
    pub source: String,
    pub target: String,
    pub agreed: usize,
    pub skipped: usize,
    pub disagreed: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendEquivalenceResult {
    pub pairs: Vec<EquivalencePair>,
    pub raw_output: String,
}

#[tauri::command]
pub async fn verify_lir_parity(state: State<'_, AppState>) -> CommandResult<ParityResult> {
    let repo_root = state.repo_root.clone();
    let output = process::run(
        state.python.clone().into(),
        vec!["ci/verify-lir-parity.py".into()],
        repo_root.clone(),
    )
    .await?;
    if let Some(error) = script_error(&output, "verify-lir-parity") {
        return Err(error);
    }
    Ok(parity_result(&repo_root, failed_groups(&output.stdout), &output))
}

#[tauri::command]
pub async fn verify_semantic_parity(state: State<'_, AppState>) -> CommandResult<ParityResult> {
    let repo_root = state.repo_root.clone();
    let output = process::run(
        state.python.clone().into(),
        vec!["ci/verify-semantic-parity.py".into()],
        repo_root.clone(),
    )
    .await?;
    if let Some(error) = script_error(&output, "verify-semantic-parity") {
        return Err(error);
    }
    Ok(parity_result(&repo_root, failed_groups(&output.stdout), &output))
}

#[tauri::command]
pub async fn verify_backend_equivalence(
    state: State<'_, AppState>,
) -> CommandResult<BackendEquivalenceResult> {
    let repo_root = state.repo_root.clone();
    let output = process::run(
        state.python.clone().into(),
        vec!["ci/verify-backend-equivalence.py".into()],
        repo_root,
    )
    .await?;
    if let Some(error) = script_error(&output, "verify-backend-equivalence") {
        return Err(error);
    }

    let mut agreed = 0;
    let mut disagreed = 0;
    for line in output.stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("OK:") && trimmed.contains("both backends agree") {
            agreed += 1;
        } else if trimmed.starts_with("FAIL:") {
            disagreed += 1;
        }
    }
    let skipped = parse_backend_skipped(&output.stdout).unwrap_or(0);
    Ok(BackendEquivalenceResult {
        pairs: vec![EquivalencePair {
            source: "C".into(),
            target: "LLVM".into(),
            agreed,
            skipped,
            disagreed,
        }],
        raw_output: format!("{}{}", output.stdout, output.stderr),
    })
}

/// `(tested, skipped)` from the backend script's final `OK:` line.
fn parse_backend_skipped(stdout: &str) -> Option<usize> {
    stdout.lines().find_map(|line| {
        let trimmed = line.trim();
        if !trimmed.starts_with("OK:") || !trimmed.contains("skipped") {
            return None;
        }
        let after = trimmed.rsplit_once('(')?.1;
        after.split_whitespace().next()?.parse().ok()
    })
}

fn parity_result(
    repo_root: &Path,
    failed: HashSet<String>,
    output: &ProcessOutput,
) -> ParityResult {
    let groups = example_groups(repo_root);
    let total_variants = groups.iter().map(|g| g.variants).sum();
    let parity_groups = groups
        .into_iter()
        .map(|group| {
            let status = if group.variants < 2 {
                "skip"
            } else if failed.contains(&group.base) {
                "fail"
            } else {
                "pass"
            };
            ParityGroup {
                id: group.base,
                languages: group.languages,
                status: status.into(),
            }
        })
        .collect::<Vec<_>>();
    let identical_groups = parity_groups.iter().filter(|g| g.status == "pass").count();
    ParityResult {
        total_groups: parity_groups.len(),
        groups: parity_groups,
        total_variants,
        identical_groups,
        raw_output: format!("{}{}", output.stdout, output.stderr),
    }
}

struct ExampleGroup {
    base: String,
    languages: Vec<String>,
    variants: usize,
}

/// Group `examples/**/*.lo` by stem without the trailing language suffix.
fn example_groups(repo_root: &Path) -> Vec<ExampleGroup> {
    let mut files = Vec::new();
    collect_lo_files(&repo_root.join("examples"), &mut files);
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in files {
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (base, language) = match stem.rsplit_once('-') {
            Some((base, language)) => (base.to_string(), language.to_string()),
            None => (stem, "?".to_string()),
        };
        groups.entry(base).or_default().push(language);
    }
    groups
        .into_iter()
        .map(|(base, mut languages)| {
            let variants = languages.len();
            languages.sort();
            languages.dedup();
            ExampleGroup {
                base,
                languages,
                variants,
            }
        })
        .collect()
}

fn collect_lo_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lo_files(&path, out);
        } else if path.extension().map_or(false, |e| e == "lo") {
            out.push(path);
        }
    }
}

/// Groups reported as failing by the parity scripts. LIR parity prints
/// `FAIL: <base> has ...`; semantic parity prints `=== <base> (...)` headers
/// followed by `FAIL:` lines.
fn failed_groups(output: &str) -> HashSet<String> {
    let mut failed = HashSet::new();
    let mut current: Option<String> = None;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("=== ") {
            current = rest.split_whitespace().next().map(str::to_string);
        } else if trimmed.starts_with("FAIL:") {
            if let Some(group) = &current {
                failed.insert(group.clone());
            }
            if let Some(word) = trimmed.trim_start_matches("FAIL:").split_whitespace().next() {
                failed.insert(word.to_string());
            }
        }
    }
    failed
}

fn script_error(output: &ProcessOutput, label: &str) -> Option<CommandError> {
    if output.exit_code != 0 && output.stdout.trim().is_empty() {
        Some(CommandError::exit(
            label,
            Some(output.exit_code),
            output.stdout.clone(),
            output.stderr.clone(),
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{failed_groups, parse_backend_skipped};

    #[test]
    fn parses_lir_parity_failures() {
        let output = "  examples/hello-en.lo: abc\n  FAIL: hello has 2 different LIR hashes:\n";
        let failed = failed_groups(output);
        assert!(failed.contains("hello"));
    }

    #[test]
    fn parses_semantic_parity_failures() {
        let output = "=== hello (3 variants) ===\n  FAIL: AST hashes differ across languages\n";
        let failed = failed_groups(output);
        assert!(failed.contains("hello"));
    }

    #[test]
    fn parses_backend_skipped_count() {
        let output = "\nOK: 115 example(s) produce identical output across backends (11 skipped)\n";
        assert_eq!(parse_backend_skipped(output), Some(11));
    }

    #[test]
    fn ignores_non_summary_lines() {
        assert_eq!(parse_backend_skipped("  OK: hello-en.lo - both backends agree"), None);
    }
}

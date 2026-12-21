use std::collections::BTreeMap;

use serde::Serialize;
use tauri::State;

use crate::error::CommandResult;
use crate::process;
use crate::state::AppState;

#[derive(Serialize, Default)]
pub struct CategoryResult {
    pub passed: usize,
    pub total: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestStatusResult {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub by_category: BTreeMap<String, CategoryResult>,
    /// Full `lotest` output for the inspector slot.
    pub raw_output: String,
}

#[tauri::command]
pub async fn lotest_run(state: State<'_, AppState>) -> CommandResult<TestStatusResult> {
    let lotest = state.lotest.clone();
    let repo_root = state.repo_root.clone();
    let output = process::run(lotest, Vec::new(), repo_root).await?;

    let mut conformance = CategoryResult::default();
    let mut negative = CategoryResult::default();
    let mut summary: Option<(usize, usize, usize)> = None;

    for line in output.stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("PASS:") {
            conformance.total += 1;
            conformance.passed += 1;
        } else if trimmed.starts_with("FAIL:") || trimmed.starts_with("ERROR:") {
            conformance.total += 1;
        } else if trimmed.starts_with("PASS (negative)") {
            negative.total += 1;
            negative.passed += 1;
        } else if trimmed.starts_with("UNEXPECTED PASS") {
            negative.total += 1;
        } else if let Some(rest) = trimmed.strip_prefix("Total: ") {
            summary = parse_summary(rest);
        }
    }

    let mut by_category = BTreeMap::new();
    if conformance.total > 0 {
        by_category.insert("conformance".to_string(), conformance);
    }
    if negative.total > 0 {
        by_category.insert("negative".to_string(), negative);
    }

    let (total, passed, failed) = summary.unwrap_or_else(|| {
        let total: usize = by_category.values().map(|c| c.total).sum();
        let passed: usize = by_category.values().map(|c| c.passed).sum();
        (total, passed, total.saturating_sub(passed))
    });

    Ok(TestStatusResult {
        total,
        passed,
        failed,
        by_category,
        raw_output: format!("{}{}", output.stdout, output.stderr),
    })
}

/// Parses `12, Passed: 10, Failed: 2` (the tail of lotest's summary line).
fn parse_summary(rest: &str) -> Option<(usize, usize, usize)> {
    let mut total = None;
    let mut passed = None;
    let mut failed = None;
    for part in rest.split(',') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("Passed: ") {
            passed = value.trim().parse().ok();
        } else if let Some(value) = part.strip_prefix("Failed: ") {
            failed = value.trim().parse().ok();
        } else if let Ok(value) = part.parse() {
            total = Some(value);
        }
    }
    Some((total?, passed?, failed?))
}

#[cfg(test)]
mod tests {
    use super::parse_summary;

    #[test]
    fn parses_the_summary_line() {
        assert_eq!(parse_summary("153, Passed: 153, Failed: 0"), Some((153, 153, 0)));
        assert_eq!(parse_summary("10, Passed: 8, Failed: 2"), Some((10, 8, 2)));
    }

    #[test]
    fn rejects_incomplete_summaries() {
        assert_eq!(parse_summary("not a summary"), None);
        assert_eq!(parse_summary("153, Passed: 153"), None);
    }
}

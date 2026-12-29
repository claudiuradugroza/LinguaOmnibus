//! LLM-backed explanations for the ExplanationCard.
//!
//! Everything is local by default: the endpoint is an OpenAI-compatible
//! server, typically Ollama on 127.0.0.1. The LLM never produces truth about
//! the language - it only phrases the facts in the prompt, and the UI falls
//! back to the deterministic explanation when the call fails.
use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplanationResult {
    pub topic: String,
    pub body: String,
    pub level: String,
    pub citations: Vec<String>,
    pub provider: String,
}

const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:11434/v1";
const DEFAULT_MODEL: &str = "qwen3.5:4b";
const MAX_SOURCE_CHARS: usize = 2000;
const MAX_CONTEXT_CHARS: usize = 3000;

const SYSTEM_PROMPT: &str = "You are the explanation layer of Lingua Omnibus Studio. \
Explain only from the context provided. Never invent language features, numbers, \
file paths or error codes. If the context does not cover the question, say so. \
Be concise (at most 150 words), concrete and friendly. Do not output code fences \
unless the question is about code.";

#[tauri::command]
pub async fn explain(
    state: State<'_, AppState>,
    topic: String,
    level: String,
    source: String,
    diagnostics: Vec<String>,
) -> CommandResult<ExplanationResult> {
    let repo_root = state.repo_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        explain_blocking(&repo_root, topic, level, source, diagnostics)
    })
    .await
    .map_err(|error| CommandError::new("join", format!("explanation task failed: {error}")))?
}

fn explain_blocking(
    repo_root: &Path,
    topic: String,
    level: String,
    source: String,
    diagnostics: Vec<String>,
) -> CommandResult<ExplanationResult> {
    let endpoint =
        std::env::var("LO_LLM_ENDPOINT").unwrap_or_else(|_| DEFAULT_ENDPOINT.to_string());
    let model = std::env::var("LO_LLM_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
    let url = format!("{}/chat/completions", endpoint.trim_end_matches('/'));

    let user = format!(
        "Topic: {}\nLevel: {}\n\nSource:\n{}\n\nDiagnostics:\n{}\n\nContext:\n{}",
        topic,
        level,
        truncate(&source, MAX_SOURCE_CHARS),
        if diagnostics.is_empty() {
            "(none)".to_string()
        } else {
            diagnostics.join("\n")
        },
        language_context(repo_root)
    );
    let mut payload = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": user }
        ],
        "temperature": 0.2,
        "max_tokens": 2000,
        "stream": false
    });
    // Thinking models (qwen3.5 on Ollama) otherwise spend the whole budget on
    // hidden reasoning and return no answer.
    if endpoint.contains("11434") || std::env::var("LO_LLM_REASONING_EFFORT").is_ok() {
        let effort =
            std::env::var("LO_LLM_REASONING_EFFORT").unwrap_or_else(|_| "none".to_string());
        payload["reasoning_effort"] = serde_json::Value::String(effort);
    }

    let mut request = ureq::post(&url)
        .timeout(std::time::Duration::from_secs(120))
        .set("Content-Type", "application/json");
    if let Ok(key) = std::env::var("LO_LLM_API_KEY") {
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    let response = request.send_string(&payload.to_string()).map_err(|error| {
        let detail = match error {
            ureq::Error::Status(status, response) => {
                format!("HTTP {status} {}", response.status_text())
            }
            ureq::Error::Transport(transport) => transport.to_string(),
        };
        CommandError::new("llm", format!("LLM endpoint {url} failed: {detail}"))
    })?;
    let body_text = response
        .into_string()
        .map_err(|error| CommandError::new("parse", format!("cannot read LLM response: {error}")))?;
    let json: serde_json::Value = serde_json::from_str(&body_text).map_err(|error| {
        CommandError::new("parse", format!("invalid LLM response: {error}"))
    })?;
    let body = json["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if body.is_empty() {
        let reason = json["choices"][0]["finish_reason"].as_str().unwrap_or("unknown");
        return Err(CommandError::new(
            "llm",
            format!("the LLM returned an empty explanation (finish reason: {reason})"),
        ));
    }

    Ok(ExplanationResult {
        topic,
        body,
        level,
        citations: vec!["docs/proof.md".into()],
        provider: format!("ollama:{model}"),
    })
}

/// Facts the model may use. Kept short and stable; the repository's proof
/// document is appended when available.
fn language_context(repo_root: &Path) -> String {
    let mut context = String::from(
        "Lingua Omnibus is a multilingual programming language: the same program \
         written with different language-pack keywords produces the same canonical \
         AST and the same LIR structure (only string data differs). The compiler is \
         `loc`, the package manager `lopm`, the desktop UI `Studio`. Effects are \
         declared with `with [IO]`. `spawn` starts an OS thread and returns a \
         JoinHandle; its captures must be 'static and Send. Option/Result use \
         Some/None and Ok/Err; `?` propagates. Conformance and backend numbers live \
         in docs/proof.md.\n",
    );
    if let Ok(proof) = std::fs::read_to_string(repo_root.join("docs/proof.md")) {
        context.push_str("\nRepository proof excerpt:\n");
        context.push_str(&truncate(&proof, MAX_CONTEXT_CHARS));
    }
    context
}

fn truncate(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::explain_blocking;

    /// End-to-end against the local Ollama server; skipped when it is absent
    /// (for example on a CI runner).
    #[test]
    fn explains_from_the_local_llm_when_available() {
        let address = "127.0.0.1:11434".parse().expect("address");
        let reachable = std::net::TcpStream::connect_timeout(
            &address,
            std::time::Duration::from_millis(200),
        )
        .is_ok();
        if !reachable {
            eprintln!("skipping: no local Ollama server");
            return;
        }
        let root = crate::state::find_repo_root();
        let result = explain_blocking(
            &root,
            "closures".into(),
            "intermediate".into(),
            "var f = |x: int32| x + 1".into(),
            Vec::new(),
        )
        .expect("local LLM explanation");
        assert!(!result.body.is_empty());
        assert_eq!(result.topic, "closures");
        assert!(result.provider.starts_with("ollama:"));
    }
}

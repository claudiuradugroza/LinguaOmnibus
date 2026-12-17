use std::io::{self, BufRead, Read, Write};
use std::collections::HashMap;

use loc::error::LocError;
use loc::lexer::Lexer;
use loc::parser::Parser;
use loc::type_checker::TypeChecker;
use loc::langpack;
use serde_json::{json, Value};

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut reader = stdin.lock();

    let mut documents: HashMap<String, String> = HashMap::new();

    loop {
        // Read headers until blank line
        let mut content_length: usize = 0;
        let mut header_line = String::new();
        // read first header
        loop {
            header_line.clear();
            match reader.read_line(&mut header_line) {
                Ok(0) => return, // EOF
                Ok(_) => {}
                Err(_) => return,
            }
            let trimmed = header_line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                content_length = rest.trim().parse().unwrap_or(0);
            }
            // ignore other headers
        }

        if content_length == 0 {
            continue;
        }

        // Read body
        let mut body = vec![0u8; content_length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let body_str = String::from_utf8_lossy(&body).to_string();

        // Parse JSON
        let msg: Value = match serde_json::from_str(&body_str) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string();
        let id = msg.get("id").cloned();

        match method.as_str() {
            "initialize" => {
                let result = json!({
                    "capabilities": {
                        "textDocumentSync": 1,
                        "completionProvider": { "triggerCharacters": [".", " "] },
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "diagnosticProvider": true,
                        "documentFormattingProvider": true,
                        "renameProvider": { "prepareProvider": true },
                    }
                });
                send_response(&mut stdout, id, result);
            }
            "initialized" => {}
            "textDocument/didOpen" => {
                if let Some(params) = msg.get("params") {
                    if let Some(td) = params.get("textDocument") {
                        let uri = td.get("uri").and_then(|u| u.as_str()).unwrap_or("").to_string();
                        let text = td.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
                        documents.insert(uri.clone(), text.clone());
                        publish_diagnostics(&mut stdout, &uri, &text);
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = msg.get("params") {
                    if let Some(td) = params.get("textDocument") {
                        let uri = td.get("uri").and_then(|u| u.as_str()).unwrap_or("").to_string();
                    }
                    if let Some(changes) = params.get("contentChanges").and_then(|c| c.as_array()) {
                        if let Some(last) = changes.last() {
                            if let Some(text) = last.get("text").and_then(|t| t.as_str()) {
                                // find uri from textDocument
                                let uri = params.get("textDocument").and_then(|td| td.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                                documents.insert(uri.clone(), text.to_string());
                                publish_diagnostics(&mut stdout, &uri, text);
                            }
                        }
                    }
                }
            }
            "textDocument/completion" => {
                let result = json!([
                    {"label":"print","kind":3,"detail":"function print(msg: String) returns Unit"},
                    {"label":"function","kind":14,"detail":"keyword"},
                    {"label":"var","kind":14,"detail":"keyword"},
                    {"label":"return","kind":14,"detail":"keyword"},
                    {"label":"if","kind":14,"detail":"keyword"},
                    {"label":"else","kind":14,"detail":"keyword"},
                    {"label":"while","kind":14,"detail":"keyword"},
                    {"label":"for","kind":14,"detail":"keyword"},
                    {"label":"match","kind":14,"detail":"keyword"},
                    {"label":"async","kind":14,"detail":"keyword"},
                    {"label":"await","kind":14,"detail":"keyword"},
                    {"label":"spawn","kind":14,"detail":"keyword"},
                    {"label":"len","kind":3,"detail":"std.string len(s) -> int32"},
                    {"label":"concat","kind":3,"detail":"std.string concat(a, b) -> string"},
                    {"label":"contains","kind":3,"detail":"std.string contains(s, sub) -> bool"},
                    {"label":"to_upper","kind":3,"detail":"std.string to_upper(s) -> string"},
                    {"label":"to_lower","kind":3,"detail":"std.string to_lower(s) -> string"},
                    {"label":"trim","kind":3,"detail":"std.string trim(s) -> string"},
                    {"label":"index_of","kind":3,"detail":"std.string index_of(s, sub) -> int32"},
                    {"label":"substring","kind":3,"detail":"std.string substring(s, start, len) -> string"},
                    {"label":"repeat","kind":3,"detail":"std.string repeat(s, n) -> string"},
                    {"label":"char_at","kind":3,"detail":"std.string char_at(s, i) -> char"},
                    {"label":"to_string","kind":3,"detail":"std.string to_string(n) -> string"},
                    {"label":"parse_int","kind":3,"detail":"std.string parse_int(s) -> int32"},
                    {"label":"db_create_table","kind":3,"detail":"std.db db_create_table(name) -> bool"},
                    {"label":"db_insert","kind":3,"detail":"std.db db_insert(table, key, value) -> bool"},
                    {"label":"db_select","kind":3,"detail":"std.db db_select(table, key) -> string"},
                    {"label":"db_update","kind":3,"detail":"std.db db_update(table, key, value) -> bool"},
                    {"label":"db_delete","kind":3,"detail":"std.db db_delete(table, key) -> bool"}
                ]);
                send_response(&mut stdout, id, result);
            }
            "textDocument/hover" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let uri = params.get("textDocument").and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                let line = params.get("position").and_then(|p| p.get("line")).and_then(|l| l.as_u64()).unwrap_or(0) as usize;
                let character = params.get("position").and_then(|p| p.get("character")).and_then(|c| c.as_u64()).unwrap_or(0) as usize;
                let source = documents.get(&uri).cloned().unwrap_or_default();
                let word = word_at(&source, line, character).unwrap_or_default();
                let doc = hover_doc(&word, &source);
                let result = json!({"contents":{"kind":"markdown","value":doc}});
                send_response(&mut stdout, id, result);
            }
            "textDocument/definition" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let uri = params.get("textDocument").and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                let line = params.get("position").and_then(|p| p.get("line")).and_then(|l| l.as_u64()).unwrap_or(0) as usize;
                let character = params.get("position").and_then(|p| p.get("character")).and_then(|c| c.as_u64()).unwrap_or(0) as usize;
                let source = documents.get(&uri).cloned().unwrap_or_default();
                let word = word_at(&source, line, character).unwrap_or_default();
                let result = find_definition(&source, &word, &uri).unwrap_or(json!(null));
                send_response(&mut stdout, id, result);
            }
            "textDocument/formatting" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let uri = params.get("textDocument").and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                let source = documents.get(&uri).cloned().unwrap_or_default();
                let formatted = format_text(&source);
                let (end_line, end_char) = end_position(&source);
                let result = json!([{
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": end_line, "character": end_char}
                    },
                    "newText": formatted
                }]);
                send_response(&mut stdout, id, result);
            }
            "textDocument/prepareRename" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let uri = params.get("textDocument").and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                let line = params.get("position").and_then(|p| p.get("line")).and_then(|l| l.as_u64()).unwrap_or(0) as usize;
                let character = params.get("position").and_then(|p| p.get("character")).and_then(|c| c.as_u64()).unwrap_or(0) as usize;
                let source = documents.get(&uri).cloned().unwrap_or_default();
                let result = match word_span_at(&source, line, character) {
                    Some((word, start, end)) => json!({
                        "range": {
                            "start": {"line": line, "character": start},
                            "end": {"line": line, "character": end}
                        },
                        "placeholder": word
                    }),
                    None => json!(null),
                };
                send_response(&mut stdout, id, result);
            }
            "textDocument/rename" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let uri = params.get("textDocument").and_then(|t| t.get("uri")).and_then(|u| u.as_str()).unwrap_or("").to_string();
                let line = params.get("position").and_then(|p| p.get("line")).and_then(|l| l.as_u64()).unwrap_or(0) as usize;
                let character = params.get("position").and_then(|p| p.get("character")).and_then(|c| c.as_u64()).unwrap_or(0) as usize;
                let new_name = params.get("newName").and_then(|n| n.as_str()).unwrap_or("").to_string();
                let source = documents.get(&uri).cloned().unwrap_or_default();
                let result = match word_at(&source, line, character) {
                    Some(word) if !new_name.is_empty() => {
                        let edits: Vec<Value> = find_occurrences(&source, &word)
                            .into_iter()
                            .map(|(l, s, e)| {
                                json!({
                                    "range": {
                                        "start": {"line": l, "character": s},
                                        "end": {"line": l, "character": e}
                                    },
                                    "newText": new_name
                                })
                            })
                            .collect();
                        let mut changes = serde_json::Map::new();
                        changes.insert(uri.clone(), Value::Array(edits));
                        json!({ "changes": Value::Object(changes) })
                    }
                    _ => json!(null),
                };
                send_response(&mut stdout, id, result);
            }
            "shutdown" => {
                send_response(&mut stdout, id, json!(null));
                break;
            }
            _ => {
                if id.is_some() {
                    send_response(&mut stdout, id, json!(null));
                }
            }
        }
    }
}

fn send_response(stdout: &mut io::Stdout, id: Option<Value>, result: Value) {
    let resp = json!({"jsonrpc":"2.0","id":id,"result":result});
    let body = resp.to_string();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let _ = stdout.write_all(header.as_bytes());
    let _ = stdout.write_all(body.as_bytes());
    let _ = stdout.flush();
}

fn publish_diagnostics(stdout: &mut io::Stdout, uri: &str, text: &str) {
    // Run loc check pipeline
    let diagnostics = run_check(text);
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": uri,
            "diagnostics": diagnostics
        }
    });
    let body = notif.to_string();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let _ = stdout.write_all(header.as_bytes());
    let _ = stdout.write_all(body.as_bytes());
    let _ = stdout.flush();
}

fn run_check(source: &str) -> Vec<Value> {
    let mut diags = Vec::new();
    // Detect langpack - default to "en" if no directive
    let repo_root = std::env::current_dir().unwrap_or_default();
    // Try to find repo root by walking up
    let root = find_repo_root(&repo_root);
    // Detect lingua code from source
    let code = scan_lingua_code(source).unwrap_or_else(|| "en".to_string());
    let pack = match loc::langpack::LanguagePack::load(&code, &root) {
        Ok(p) => Some(p),
        Err(_) => None,
    };
    let pack = match pack {
        Some(p) => p,
        None => return diags,
    };

    let lexer = Lexer::new(source, Some(pack));
    let mut parser = Parser::new(lexer);
    let file_ast = match parser.parse() {
        Ok(f) => f,
        Err(e) => {
            diags.push(diagnostic_from_error(&e, source));
            return diags;
        }
    };
    let mut tc = TypeChecker::new();
    if let Err(e) = tc.check(&file_ast) {
        diags.push(diagnostic_from_error(&e, source));
    }
    diags
}

fn diagnostic_from_error(e: &LocError, _source: &str) -> Value {
    json!({
        "range": {
            "start": {"line": 0, "character": 0},
            "end": {"line": 0, "character": 1}
        },
        "severity": 1,
        "code": e.code(),
        "source": "loc",
        "message": format!("{}", e),
        "data": {
            "docsUrl": e.docs_url()
        }
    })
}

fn scan_lingua_code(source: &str) -> Option<String> {
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#lingua:") {
            let rest = trimmed.trim_start_matches("#lingua:").trim();
            return Some(rest.to_lowercase());
        }
        if !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with("#!") && !trimmed.starts_with("#") {
            break;
        }
    }
    None
}

fn find_repo_root(start: &std::path::Path) -> std::path::PathBuf {
    let mut dir = start.to_path_buf();
    loop {
        if dir.join("langpacks").exists() && dir.join("spec").exists() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    start.to_path_buf()
}

// ───────────────────── formatting + symbol helpers ─────────────────────

/// Safe, semantics-preserving formatting (mirrors lofmt::format_text).
pub fn format_text(source: &str) -> String {
    let mut result = String::new();
    let mut started = false;

    for raw in source.lines() {
        let line = raw.trim_end();
        if !started && line.trim().is_empty() {
            continue;
        }
        started = true;
        result.push_str(line);
        result.push('\n');
    }

    while result.ends_with("\n\n") {
        result.pop();
    }
    if result.is_empty() {
        return String::new();
    }
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn end_position(source: &str) -> (usize, usize) {
    let n = source.lines().count();
    if source.is_empty() {
        (0, 0)
    } else if source.ends_with('\n') {
        (n.saturating_sub(1), 0)
    } else {
        let last = source.lines().last().map(|s| s.chars().count()).unwrap_or(0);
        (n.saturating_sub(1), last)
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Word at a position: (word, start_char, end_char), char offsets.
fn word_span_at(source: &str, line: usize, character: usize) -> Option<(String, usize, usize)> {
    let line_text = source.lines().nth(line)?;
    let chars: Vec<char> = line_text.chars().collect();
    let mut start = character.min(chars.len());
    let mut end = start;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    if start < end {
        Some((chars[start..end].iter().collect(), start, end))
    } else {
        None
    }
}

fn word_at(source: &str, line: usize, character: usize) -> Option<String> {
    word_span_at(source, line, character).map(|(w, _, _)| w)
}

/// All whole-word occurrences of `word`: (line, start_char, end_char).
fn find_occurrences(source: &str, word: &str) -> Vec<(usize, usize, usize)> {
    let w: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    if w.is_empty() {
        return out;
    }
    for (i, line) in source.lines().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let mut j = 0;
        while j + w.len() <= chars.len() {
            if chars[j..j + w.len()] == w[..]
                && (j == 0 || !is_ident_char(chars[j - 1]))
                && (j + w.len() == chars.len() || !is_ident_char(chars[j + w.len()]))
            {
                out.push((i, j, j + w.len()));
                j += w.len();
            } else {
                j += 1;
            }
        }
    }
    out
}

fn hover_doc(word: &str, source: &str) -> String {
    match word {
        "print" => return "**print** — `function print(msg) returns Unit`; prints value + newline.".to_string(),
        "len" => return "**std.string len** — `len(s: string) -> int32`; number of Unicode scalar values.".to_string(),
        "concat" => return "**std.string concat** — `concat(a, b: string) -> string`; freshly allocated a+b.".to_string(),
        "contains" => return "**std.string contains** — `contains(s, sub: string) -> bool`; substring.".to_string(),
        "to_upper" => return "**std.string to_upper** — `to_upper(s: string) -> string`; ASCII letters upcased, UTF-8 preserved.".to_string(),
        "to_lower" => return "**std.string to_lower** — `to_lower(s: string) -> string`; ASCII letters lowered, UTF-8 preserved.".to_string(),
        "trim" => return "**std.string trim** — `trim(s: string) -> string`; strips leading/trailing ASCII whitespace.".to_string(),
        "index_of" => return "**std.string index_of** — `index_of(s, sub: string) -> int32`; code-point index of first occurrence, -1 if absent.".to_string(),
        "substring" => return "**std.string substring** — `substring(s: string, start, len: int32) -> string`; len code points from start.".to_string(),
        "repeat" => return "**std.string repeat** — `repeat(s: string, n: int32) -> string`; s repeated n times.".to_string(),
        "char_at" => return "**std.string char_at** — `char_at(s: string, i: int32) -> char`; i-th Unicode code point.".to_string(),
        "to_string" => return "**std.string to_string** — `to_string(n: int32) -> string`; decimal representation.".to_string(),
        "parse_int" => return "**std.string parse_int** — `parse_int(s: string) -> int32`; decimal parse (0 when no digits).".to_string(),
        "db_create_table" => return "**std.db db_create_table** — `(name: string) -> bool`; `[DATABASE]`.".to_string(),
        "db_insert" => return "**std.db db_insert** — `(table, key, value: string) -> bool`; `[DATABASE]`.".to_string(),
        "db_select" => return "**std.db db_select** — `(table, key: string) -> string`; `[DATABASE]`.".to_string(),
        "db_update" => return "**std.db db_update** — `(table, key, value: string) -> bool`; `[DATABASE]`.".to_string(),
        "db_delete" => return "**std.db db_delete** — `(table, key: string) -> bool`; `[DATABASE]`.".to_string(),
        "async" => return "**async** — `async function name(...):`; async fns auto-carry `[IO]`.".to_string(),
        "await" => return "**await** — `await expr`; only inside async; synchronous lowering in spec-0.1.".to_string(),
        "spawn" => return "**spawn** — `spawn(closure) -> JoinHandle`; synchronous lowering; `.join()`.".to_string(),
        "match" => return "**match** — `match expr:` + arms; literal, `_`, binding, or-patterns.".to_string(),
        _ => {}
    }

    if let Some(sig) = find_function_signature(source, word) {
        return format!("```lo
{}
```", sig);
    }
    if find_definition(source, word, "").is_some() {
        return format!("**{}** (local symbol)", word);
    }
    if word.is_empty() {
        "**Lingua Omnibus**".to_string()
    } else {
        format!("**{}** — no local documentation", word)
    }
}

fn find_function_signature(source: &str, name: &str) -> Option<String> {
    for line in source.lines() {
        let trimmed = line.trim();
        let rest = trimmed.strip_prefix("pub function ").unwrap_or(trimmed);
        let rest = rest.strip_prefix("function ").unwrap_or(rest);
        let rest = rest.strip_prefix("async function ").unwrap_or(rest);
        if let Some(after_name) = rest.strip_prefix(name) {
            if after_name.trim_start().starts_with('(') {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn find_definition(source: &str, name: &str, uri: &str) -> Option<Value> {
    if name.is_empty() { return None; }
    for (i, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        let is_fn = (trimmed.starts_with("function ")
            || trimmed.starts_with("pub function ")
            || trimmed.starts_with("async function ")
            || trimmed.starts_with("extern function "))
            && trimmed.contains(name);
        let is_var = (trimmed.starts_with("var ") || trimmed.starts_with("const "))
            && trimmed
                .trim_start_matches("var ")
                .trim_start_matches("const ")
                .trim_start()
                .starts_with(name);
        let is_struct = (trimmed.starts_with("struct ") || trimmed.starts_with("enum "))
            && trimmed
                .trim_start_matches("struct ")
                .trim_start_matches("enum ")
                .trim_start()
                .starts_with(name);
        if !(is_fn || is_var || is_struct) { continue; }

        let patterns = [
            format!("function {}(", name),
            format!("function {} (", name),
            format!("function {}(", name),
            format!("var {}", name),
            format!("const {}", name),
            format!("struct {}", name),
            format!("enum {}", name),
        ];
        let boundary_ok = patterns.iter().any(|p| trimmed.contains(p))
            || trimmed.contains(&format!("var {}:", name))
            || trimmed.contains(&format!("var {} =", name))
            || trimmed.contains(&format!("var {} ", name))
            || trimmed.contains(&format!("function {}(", name));
        if !boundary_ok { continue; }

        let char_pos = line.find(name).unwrap_or(0);
        return Some(json!({
            "uri": uri,
            "range": {
                "start": {"line": i, "character": char_pos},
                "end": {"line": i, "character": char_pos + name.chars().count()}
            }
        }));
    }
    None
}
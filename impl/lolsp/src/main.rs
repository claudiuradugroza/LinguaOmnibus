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
                        "documentFormattingProvider": true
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
                    {"label":"return","kind":14,"detail":"keyword"}
                ]);
                send_response(&mut stdout, id, result);
            }
            "textDocument/hover" => {
                let result = json!({"contents":{"kind":"markdown","value":"**Lingua Omnibus**"}});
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
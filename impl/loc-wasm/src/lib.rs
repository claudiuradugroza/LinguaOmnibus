//! WebAssembly entry point for the Lingua Omnibus web playground.
//!
//! The module has no WASI imports: no filesystem, network, or clock. The page
//! supplies the source and the language pack JSON, and receives JSON back.
//!
//! ABI (see RFC-0005):
//! - `lo_alloc(len) -> ptr`
//! - `lo_free(ptr, len)`
//! - `lo_analyze(mode, src, src_len, pack, pack_len, grammar, grammar_len,
//!   messages, messages_len) -> ptr`
//!   where the result is `[u32 little-endian length][UTF-8 JSON]`.
use std::alloc::{alloc, dealloc, Layout};

use loc::error::LocError;
use loc::{canonical, langpack, lexer, lir, localize, macros, parser, type_checker};

const MODE_CHECK: u32 = 0;
const MODE_AST: u32 = 1;
const MODE_LIR: u32 = 2;
const MODE_RUN: u32 = 3;

#[no_mangle]
pub extern "C" fn lo_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(len, 1) else {
        return std::ptr::null_mut();
    };
    unsafe { alloc(layout) }
}

#[no_mangle]
pub extern "C" fn lo_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { dealloc(ptr, layout) };
    }
}

/// Run the compiler front-end. Returns a pointer to
/// `[u32 length][JSON]`; free it with `lo_free(ptr, 4 + length)`.
#[no_mangle]
pub extern "C" fn lo_analyze(
    mode: u32,
    src_ptr: *const u8,
    src_len: usize,
    pack_ptr: *const u8,
    pack_len: usize,
    grammar_ptr: *const u8,
    grammar_len: usize,
    messages_ptr: *const u8,
    messages_len: usize,
) -> *mut u8 {
    let source = match read_str(src_ptr, src_len) {
        Some(source) => source,
        None => return write_result(error_json("E0000", "source is not valid UTF-8")),
    };
    let pack_json = match read_str(pack_ptr, pack_len) {
        Some(pack) => pack,
        None => return write_result(error_json("L0600", "language pack is not valid UTF-8")),
    };
    let grammar_json = match read_str(grammar_ptr, grammar_len) {
        Some(grammar) => Some(grammar),
        None => return write_result(error_json("L0600", "grammar is not valid UTF-8")),
    };
    let messages_json = match read_str(messages_ptr, messages_len) {
        Some(messages) if !messages.is_empty() => Some(messages),
        Some(_) => None,
        None => return write_result(error_json("L0600", "messages are not valid UTF-8")),
    };
    write_result(analyze(
        mode,
        &source,
        &pack_json,
        grammar_json.as_deref(),
        messages_json.as_deref(),
    ))
}

fn analyze(
    mode: u32,
    source: &str,
    pack_json: &str,
    grammar_json: Option<&str>,
    messages_json: Option<&str>,
) -> String {
    let pack_value: serde_json::Value = match serde_json::from_str(pack_json) {
        Ok(value) => value,
        Err(error) => return error_json("L0600", &format!("invalid language pack JSON: {error}")),
    };
    let grammar_value = grammar_json
        .and_then(|grammar| serde_json::from_str::<serde_json::Value>(grammar).ok());
    let iso = pack_value["iso"].as_str().unwrap_or("en");
    let mut pack = match langpack::LanguagePack::from_json(iso, &pack_value, grammar_value.as_ref()) {
        Ok(pack) => pack,
        Err(error) => return error_json("L0600", &error.to_string()),
    };
    if let Some(messages) = messages_json.and_then(|m| serde_json::from_str::<serde_json::Value>(m).ok()) {
        pack.apply_messages(&messages);
    }

    let lexer = lexer::Lexer::new(source, Some(pack.clone()));
    let parser = parser::Parser::new(lexer);
    let ast = match parser.parse().and_then(|ast| macros::expand_macros(&ast)) {
        Ok(ast) => ast,
        Err(error) => return loc_error_json(&error, &pack),
    };

    match mode {
        MODE_CHECK => match type_checker::TypeChecker::new().check(&ast) {
            Ok(()) => success_json("check: OK"),
            Err(error) => loc_error_json(&error, &pack),
        },
        MODE_AST => success_json(canonical::dump_ast_canonical(&ast).trim_end()),
        MODE_LIR => {
            let mut emitter = lir::LirEmitter::new();
            success_json(emitter.emit(&ast).trim_end())
        }
        MODE_RUN => match type_checker::TypeChecker::new().check(&ast) {
            Err(error) => loc_error_json(&error, &pack),
            Ok(()) => {
                let mut emitter = lir::LirEmitter::new();
                let lir_text = emitter.emit(&ast);
                match wasm_backend::emit_wasm(&lir_text) {
                    Ok(binary) => serde_json::json!({
                        "ok": true,
                        "output": "",
                        "wasm": base64(&binary),
                    })
                    .to_string(),
                    Err(error) => error_json("B0001", &format!("wasm backend: {error}")),
                }
            }
        },
        _ => error_json("E0000", &format!("unknown mode {mode}")),
    }
}

/// Standard base64 (RFC 4648) for handing the wasm binary to JavaScript.
fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn read_str(ptr: *const u8, len: usize) -> Option<String> {
    if len == 0 {
        return Some(String::new());
    }
    if ptr.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).ok().map(str::to_string)
}

fn write_result(json: String) -> *mut u8 {
    let total = 4 + json.len();
    let ptr = lo_alloc(total);
    if ptr.is_null() {
        return ptr;
    }
    let len_bytes = (json.len() as u32).to_le_bytes();
    unsafe {
        std::ptr::copy_nonoverlapping(len_bytes.as_ptr(), ptr, 4);
        std::ptr::copy_nonoverlapping(json.as_ptr(), ptr.add(4), json.len());
    }
    ptr
}

fn success_json(output: &str) -> String {
    serde_json::json!({ "ok": true, "output": output }).to_string()
}

fn loc_error_json(error: &LocError, pack: &langpack::LanguagePack) -> String {
    let message = localize::localized_message(error, Some(pack))
        .unwrap_or_else(|| error.to_string());
    error_json(error.code(), &message)
}

fn error_json(code: &str, message: &str) -> String {
    serde_json::json!({
        "ok": false,
        "error": { "code": code, "message": message }
    })
    .to_string()
}

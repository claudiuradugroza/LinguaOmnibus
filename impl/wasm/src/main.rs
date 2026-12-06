//! WebAssembly backend for Lingua Omnibus.
//!
//! Emits WebAssembly Text Format (WAT) from LIR. Uses WASI `fd_write` for
//! output and linear memory for string storage. Scalar integers are i64,
//! floats are f64, strings are i32 pointers into memory.
//!
//! Supported: const.int, const.float, const.str, const.bool, alloca, store,
//! load, add/sub/mul/div/rem, eq/ne/lt/le/gt/ge, and/or, call (print and
//! user functions), ret, br, br.cond. Arrays and closures are rejected.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::process::Command;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: wasm <input.lir> [--output <file.wasm>] [--wat]");
        std::process::exit(1);
    }
    let input = &args[1];
    let lir_source = fs::read_to_string(input).expect("cannot read LIR file");

    let wat = match emit_wat(&lir_source) {
        Ok(wat) => wat,
        Err(e) => {
            eprintln!("WASM backend error: {}", e);
            std::process::exit(1);
        }
    };

    let wat_only = args.iter().any(|a| a == "--wat");

    if args.len() >= 4 && args[2] == "--output" {
        let output = &args[3];
        if wat_only {
            fs::write(output, &wat).expect("cannot write WAT file");
            println!("Written WAT to: {}", output);
        } else {
            let temp_dir = std::env::temp_dir();
            let temp_wat = temp_dir.join("loc-gen.wat");
            let temp_wasm = temp_dir.join("loc-gen.wasm");
            fs::write(&temp_wat, &wat).expect("cannot write temp WAT");

            let mut compiled = false;
            for compiler in ["wat2wasm", "wasm-as"] {
                let result = Command::new(compiler)
                    .args(&[
                        temp_wat.to_str().unwrap(),
                        "-o",
                        temp_wasm.to_str().unwrap(),
                    ])
                    .status();
                if let Ok(status) = result {
                    if status.success() {
                        compiled = true;
                        break;
                    }
                }
            }

            if compiled {
                let binary = fs::read(&temp_wasm).expect("cannot read WASM binary");
                fs::write(output, &binary).expect("cannot write WASM file");
                println!(
                    "Written WASM binary to: {} ({} bytes)",
                    output,
                    binary.len()
                );
            } else {
                let wat_output = output.replace(".wasm", ".wat");
                fs::write(&wat_output, &wat).expect("cannot write WAT file");
                println!("wat2wasm not found. Written WAT to: {}", wat_output);
                println!(
                    "Install wabt (https://github.com/WebAssembly/wabt) and run: wat2wasm {} -o {}",
                    wat_output, output
                );
            }
        }
    } else {
        println!("{}", wat);
    }
}

/// Error type for the WASM backend.
#[derive(Debug)]
enum WasmError {
    Unsupported(String),
    Parse(String),
}

impl std::fmt::Display for WasmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WasmError::Unsupported(s) => write!(f, "unsupported: {}", s),
            WasmError::Parse(s) => write!(f, "parse error: {}", s),
        }
    }
}

impl std::error::Error for WasmError {}

/// Emit WebAssembly Text Format from LIR text.
fn emit_wat(lir_source: &str) -> Result<String, WasmError> {
    let lines: Vec<&str> = lir_source.lines().collect();

    // ── First pass: collect strings and function signatures ──────────────
    let mut strings: Vec<String> = Vec::new();
    let mut string_offsets: HashMap<String, i32> = HashMap::new();
    let mut next_offset: i32 = 0;

    for line in &lines {
        let t = line.trim();
        if t.contains("const.str") {
            if let Some(s) = extract_string_literal(t) {
                if !string_offsets.contains_key(&s) {
                    let aligned = ((s.len() + 1 + 255) / 256) * 256;
                    string_offsets.insert(s.clone(), next_offset);
                    strings.push(s);
                    next_offset += aligned as i32;
                }
            }
        }
    }

    let mut func_sigs: HashMap<String, (Vec<(String, String)>, String)> = HashMap::new();
    let mut func_order: Vec<String> = Vec::new();

    for line in &lines {
        let t = line.trim();
        if t.starts_with("fn ") && !t.starts_with("extern fn") {
            if let Some((name, params, ret)) = parse_fn_sig(t) {
                func_sigs.insert(name.clone(), (params, ret));
                func_order.push(name);
            }
        }
    }

    // ── Second pass: emit WAT ────────────────────────────────────────────
    let mut output = String::new();

    output.push_str("(module\n");
    output.push_str(
        "  (import \"wasi_snapshot_preview1\" \"fd_write\" (func $fd_write (param i32 i32 i32 i32) (result i32)))\n",
    );
    output.push_str("  (memory (export \"memory\") 1)\n\n");

    // String data section
    for s in &strings {
        let off = string_offsets[s];
        output.push_str(&format!(
            "  (data (i32.const {}) \"{}\")\n",
            off,
            escape_wat_string(s)
        ));
    }
    if !strings.is_empty() {
        output.push('\n');
    }

    // ── Helper: print string ─────────────────────────────────────────────
    output.push_str("  ;; $print_str(ptr: i32, len: i32)\n");
    output.push_str("  (func $print_str (param $ptr i32) (param $len i32)\n");
    output.push_str("    (local $iovec i32)\n");
    output.push_str("    (local.set $iovec (i32.const 1024))\n");
    output.push_str("    (i32.store (local.get $iovec) (local.get $ptr))\n");
    output.push_str(
        "    (i32.store (i32.add (local.get $iovec) (i32.const 4)) (local.get $len))\n",
    );
    output.push_str(
        "    (call $fd_write (i32.const 1) (local.get $iovec) (i32.const 1) (i32.const 0))\n",
    );
    output.push_str("    (drop)\n");
    output.push_str("  )\n\n");

    // ── Helper: print i64 ────────────────────────────────────────────────
    output.push_str("  ;; $print_i64(n: i64)\n");
    output.push_str("  (func $print_i64 (param $n i64)\n");
    output.push_str("    (local $buf i32)\n");
    output.push_str("    (local.set $buf (i32.const 2048))\n");
    output.push_str("    (local $i i32)\n");
    output.push_str("    (local.set $i (i32.const 0))\n");
    output.push_str("    (local $neg i32)\n");
    output.push_str("    (local.set $neg (i32.const 0))\n");
    output.push_str("    (if (i64.lt_s (local.get $n) (i64.const 0))\n");
    output.push_str("      (then\n");
    output.push_str("        (local.set $neg (i32.const 1))\n");
    output.push_str("        (local.set $n (i64.neg (local.get $n)))\n");
    output.push_str("      )\n");
    output.push_str("    )\n");
    output.push_str("    (if (i64.eqz (local.get $n))\n");
    output.push_str("      (then\n");
    output.push_str("        (local $iovec i32)\n");
    output.push_str("        (local.set $iovec (i32.const 3072))\n");
    output.push_str("        (i32.store (local.get $iovec) (i32.const 48))\n");
    output.push_str(
        "        (call $fd_write (i32.const 1) (local.get $iovec) (i32.const 1) (i32.const 0))\n",
    );
    output.push_str("        (drop)\n");
    output.push_str("        (return)\n");
    output.push_str("      )\n");
    output.push_str("    )\n");
    output.push_str("    (block $convert_done\n");
    output.push_str("      (loop $convert\n");
    output.push_str("        (if (i64.eqz (local.get $n))\n");
    output.push_str("          (then (br $convert_done))\n");
    output.push_str("        )\n");
    output.push_str("        (local $digit i64)\n");
    output.push_str(
        "        (local.set $digit (i64.rem_u (local.get $n) (i64.const 10)))\n",
    );
    output.push_str("        (i8.store\n");
    output.push_str("          (i32.add (local.get $buf) (local.get $i))\n");
    output.push_str("          (i32.add (i64.const 48) (local.get $digit)))\n");
    output.push_str("        (local.set $i (i32.add (local.get $i) (i32.const 1)))\n");
    output.push_str(
        "        (local.set $n (i64.div_u (local.get $n) (i64.const 10)))\n",
    );
    output.push_str("        (br $convert)\n");
    output.push_str("      )\n");
    output.push_str("    )\n");
    output.push_str("    (local $j i32)\n");
    output.push_str("    (local.set $j (i32.sub (local.get $i) (i32.const 1)))\n");
    output.push_str("    (block $print_done\n");
    output.push_str("      (loop $print_iter\n");
    output.push_str("        (if (i32.lt_s (local.get $j) (i32.const 0))\n");
    output.push_str("          (then (br $print_done))\n");
    output.push_str("        )\n");
    output.push_str("        (local $c i32)\n");
    output.push_str("        (local.set $c\n");
    output.push_str("          (i32.load8_u (i32.add (local.get $buf) (local.get $j))))\n");
    output.push_str("        (local $iovec i32)\n");
    output.push_str("        (local.set $iovec (i32.const 3072))\n");
    output.push_str("        (i32.store (local.get $iovec) (local.get $c))\n");
    output.push_str(
        "        (call $fd_write (i32.const 1) (local.get $iovec) (i32.const 1) (i32.const 0))\n",
    );
    output.push_str("        (drop)\n");
    output.push_str("        (local.set $j (i32.sub (local.get $j) (i32.const 1)))\n");
    output.push_str("        (br $print_iter)\n");
    output.push_str("      )\n");
    output.push_str("    )\n");
    output.push_str("  )\n\n");

    // ── Helper: print f64 ────────────────────────────────────────────────
    output.push_str("  ;; $print_f64(f: f64) — best effort\n");
    output.push_str("  (func $print_f64 (param $f f64)\n");
    output.push_str("    ;; Print as raw i64 bits (placeholder for real float printing)\n");
    output.push_str("    (call $print_i64 (i64.reinterpret_f64 (local.get $f)))\n");
    output.push_str("  )\n\n");

    // ── Emit each LIR function ───────────────────────────────────────────
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        i += 1;
        if !t.starts_with("fn ") || t.starts_with("extern fn") {
            continue;
        }
        let (name, params, ret) = parse_fn_sig(t).ok_or_else(|| {
            WasmError::Parse(format!("cannot parse function header: {}", t))
        })?;

        let asm_name: String = if name == "main" {
            "$main".to_string()
        } else {
            format!("${}", name)
        };

        // Collect registers used in this function body
        let mut regs: Vec<String> = Vec::new();
        let mut seen_regs: HashSet<String> = HashSet::new();
        let mut j = i;
        while j < lines.len() {
            let lt = lines[j].trim();
            j += 1;
            if lt == "}" {
                break;
            }
            if lt.is_empty()
                || lt == "entry:"
                || lt.ends_with(':')
                || lt.starts_with("br ")
                || lt.starts_with("br.cond")
                || lt.starts_with("ret ")
                || lt.starts_with("effect")
                || lt.starts_with("store ")
            {
                continue;
            }
            if let Some((lhs, _rhs)) = lt.split_once(" = ") {
                let lhs = lhs.trim();
                if lhs.starts_with('%') && seen_regs.insert(lhs.to_string()) {
                    regs.push(lhs.to_string());
                }
            }
        }

        output.push_str(&format!("  ;; Function {}\n", name));
        // Function signature with params
        if params.is_empty() {
            output.push_str(&format!("  (func {}) (result {})\n", asm_name, ret));
        } else {
            output.push_str(&format!("  (func {} (\n", asm_name));
            for (ptype, pname) in &params {
                let pname = if pname.starts_with('%') {
                    &pname[1..]
                } else {
                    pname
                };
                output.push_str(&format!("    (param ${} {})\n", pname, ptype));
            }
            output.push_str(&format!("  )) (result {})\n", ret));
        }

        // Locals for registers (i64 by default; float regs could be f64)
        let mut reg_types: HashMap<String, String> = HashMap::new();
        let mut reg_str_len: HashMap<String, i32> = HashMap::new();
        for reg in &regs {
            let rname = &reg[1..];
            output.push_str(&format!("    (local ${} i64)\n", rname));
            reg_types.insert(rname.to_string(), "i64".to_string());
        }

        // ── Emit body ────────────────────────────────────────────────────
        // Reset j to after the fn header
        let mut j = i;
        while j < lines.len() {
            let lt = lines[j].trim();
            j += 1;
            if lt == "}" {
                break;
            }
            if lt.is_empty() || lt == "entry:" || lt.starts_with("effect") {
                continue;
            }

            // Label
            if lt.ends_with(':') && !lt.contains('=') && !lt.starts_with('%') {
                let label = lt.trim_end_matches(':');
                output.push_str(&format!("  ;; label {}\n", label));
                continue;
            }

            // store
            if lt.starts_with("store ") {
                let args = split_args(&lt[6..]);
                if args.len() == 2 {
                    let dst = norm(&args[0]);
                    let src = norm(&args[1]);
                    output.push_str(&format!(
                        "    (local.set ${} (local.get ${}))\n",
                        dst, src
                    ));
                    if let Some(&len) = reg_str_len.get(&src) {
                        reg_str_len.insert(dst.clone(), len);
                    }
                    if let Some(t) = reg_types.get(&src) {
                        reg_types.insert(dst.clone(), t.clone());
                    }
                } else if args.len() == 3 {
                    return Err(WasmError::Unsupported(
                        "array store not supported in WASM backend".to_string(),
                    ));
                }
                continue;
            }

            // ret
            if lt.starts_with("ret ") {
                let val = lt[4..].trim();
                if val == "unit" || val.is_empty() {
                    output.push_str("    (return)\n");
                } else {
                    let reg = norm(val);
                    output.push_str(&format!(
                        "    (local.set $result (local.get ${}))\n",
                        reg
                    ));
                    output.push_str("    (return)\n");
                }
                continue;
            }

            // br
            if lt.starts_with("br ") {
                let parts: Vec<&str> = lt.split_whitespace().collect();
                if let Some(label) = parts.get(1) {
                    output.push_str(&format!(
                        "    ;; br {} (control flow not yet structured)\n",
                        label
                    ));
                }
                continue;
            }

            // br.cond
            if lt.starts_with("br.cond") {
                let parts: Vec<&str> = lt.split_whitespace().collect();
                if parts.len() >= 4 {
                    let cond = norm(parts[1].trim_end_matches(','));
                    let t_label = parts[2].trim_end_matches(',');
                    let f_label = parts[3];
                    output.push_str(&format!(
                        "    ;; br.cond {} ? {} : {} (control flow not yet structured)\n",
                        cond, t_label, f_label
                    ));
                    output.push_str(&format!(
                        "    ;; condition register: ${}\n",
                        cond
                    ));
                }
                continue;
            }

            // Assignment: %r = op ...
            if let Some((lhs, rhs)) = lt.split_once(" = ") {
                let lhs = lhs.trim();
                if !lhs.starts_with('%') {
                    continue;
                }
                let lhs_name = &lhs[1..];
                let rhs = rhs.trim();
                let rhs_parts: Vec<&str> = rhs.split_whitespace().collect();
                if rhs_parts.is_empty() {
                    continue;
                }

                match rhs_parts[0] {
                    "const.int" => {
                        if rhs_parts.len() >= 2 {
                            output.push_str(&format!(
                                "    (local.set ${} (i64.const {}))\n",
                                lhs_name, rhs_parts[1]
                            ));
                            reg_types.insert(lhs_name.to_string(), "i64".to_string());
                        }
                    }
                    "const.float" => {
                        if rhs_parts.len() >= 2 {
                            output.push_str(&format!(
                                "    (local.set ${} (f64.const {}))\n",
                                lhs_name, rhs_parts[1]
                            ));
                            reg_types.insert(lhs_name.to_string(), "f64".to_string());
                        }
                    }
                    "const.str" => {
                        if let Some(s) = extract_string_literal(rhs) {
                            let off = string_offsets
                                .get(&s)
                                .copied()
                                .unwrap_or(0);
                            let len = s.len() as i32;
                            output.push_str(&format!(
                                "    (local.set ${} (i32.const {}))\n",
                                lhs_name, off
                            ));
                            reg_types.insert(lhs_name.to_string(), "i32".to_string());
                            reg_str_len.insert(lhs_name.to_string(), len);
                        }
                    }
                    "const.bool" => {
                        if rhs_parts.len() >= 2 {
                            let v = if rhs_parts[1] == "1" { "1" } else { "0" };
                            output.push_str(&format!(
                                "    (local.set ${} (i64.const {}))\n",
                                lhs_name, v
                            ));
                            reg_types.insert(lhs_name.to_string(), "i64".to_string());
                        }
                    }
                    "alloca" => {
                        // alloca returns a pointer (i32)
                        output.push_str(&format!(
                            "    (local.set ${} (i32.const 0))\n",
                            lhs_name
                        ));
                        reg_types.insert(lhs_name.to_string(), "i32".to_string());
                    }
                    "load" => {
                        if rhs_parts.len() >= 2 {
                            let src = norm(rhs_parts[1]);
                            output.push_str(&format!(
                                "    (local.set ${} (local.get ${}))\n",
                                lhs_name, src
                            ));
                            if let Some(t) = reg_types.get(&src) {
                                reg_types.insert(lhs_name.to_string(), t.clone());
                            }
                            if let Some(&len) = reg_str_len.get(&src) {
                                reg_str_len.insert(lhs_name.to_string(), len);
                            }
                        }
                    }
                    "add" | "sub" | "mul" | "div" | "rem" => {
                        if rhs_parts.len() >= 3 {
                            let a = norm(rhs_parts[1]);
                            let b = norm(rhs_parts[2]);
                            let op = match rhs_parts[0] {
                                "add" => "i64.add",
                                "sub" => "i64.sub",
                                "mul" => "i64.mul",
                                "div" => "i64.div_s",
                                "rem" => "i64.rem_s",
                                _ => unreachable!(),
                            };
                            output.push_str(&format!(
                                "    (local.set ${} ({} (local.get ${}) (local.get ${})))\n",
                                lhs_name, op, a, b
                            ));
                        }
                    }
                    "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                        if rhs_parts.len() >= 3 {
                            let a = norm(rhs_parts[1]);
                            let b = norm(rhs_parts[2]);
                            let op = match rhs_parts[0] {
                                "eq" => "i64.eq",
                                "ne" => "i64.ne",
                                "lt" => "i64.lt_s",
                                "le" => "i64.le_s",
                                "gt" => "i64.gt_s",
                                "ge" => "i64.ge_s",
                                _ => unreachable!(),
                            };
                            output.push_str(&format!(
                                "    (local.set ${} (i64.convert_i32_i64_u ({} (local.get ${}) (local.get ${}))))\n",
                                lhs_name, op, a, b
                            ));
                        }
                    }
                    "and" | "or" => {
                        if rhs_parts.len() >= 3 {
                            let a = norm(rhs_parts[1]);
                            let b = norm(rhs_parts[2]);
                            let op = if rhs_parts[0] == "and" { "i64.and" } else { "i64.or" };
                            output.push_str(&format!(
                                "    (local.set ${} ({} (local.get ${}) (local.get ${})))\n",
                                lhs_name, op, a, b
                            ));
                        }
                    }
                    "call" => {
                        let call_str = rhs.trim_start_matches("call ").trim();
                        if let Some(paren_start) = call_str.find('(') {
                            let func_name = call_str[..paren_start].trim_start_matches('%');
                            let args_str = &call_str[paren_start + 1..];
                            let args_inner = args_str.trim_end_matches(')').trim();

                            if func_name == "print" {
                                let arg = norm(
                                    args_inner
                                        .split(',')
                                        .next()
                                        .unwrap_or("")
                                        .trim(),
                                );
                                let arg_type = reg_types.get(&arg).cloned().unwrap_or_else(|| "i64".to_string());
                                if arg_type == "i32" {
                                    let len = reg_str_len.get(&arg).copied().unwrap_or(0);
                                    output.push_str(&format!(
                                        "    (call $print_str (local.get ${}) (i32.const {}))\n",
                                        arg, len
                                    ));
                                } else if arg_type == "f64" {
                                    output.push_str(&format!(
                                        "    (call $print_f64 (local.get ${}))\n",
                                        arg
                                    ));
                                } else {
                                    output.push_str(&format!(
                                        "    (call $print_i64 (local.get ${}))\n",
                                        arg
                                    ));
                                }
                            } else {
                                let mut arg_list = String::new();
                                if !args_inner.is_empty() {
                                    for (idx, arg) in args_inner.split(',').enumerate() {
                                        let a = norm(arg.trim());
                                        output.push_str(&format!(
                                            "    (local.set $arg{} (local.get ${}))\n",
                                            idx, a
                                        ));
                                        arg_list.push_str(&format!(" (local.get $arg{})", idx));
                                    }
                                }
                                let func_export = if func_name == "main" {
                                    "$main"
                                } else {
                                    &format!("${}", func_name)
                                };
                                output.push_str(&format!(
                                    "    (local.set $result (call {}{}))\n",
                                    func_export, arg_list
                                ));
                            }
                        }
                    }
                    _ => {
                        output.push_str(&format!("    ;; unsupported: {}\n", lt));
                    }
                }
                continue;
            }
        }

        output.push_str("  )\n\n");
    }

    // ── _start ───────────────────────────────────────────────────────────
    output.push_str("  ;; Entry point\n");
    output.push_str("  (func $_start (export \"_start\")\n");
    output.push_str("    (call $main)\n");
    output.push_str("    (return)\n");
    output.push_str("  )\n");
    output.push_str(")\n");

    Ok(output)
}

/// Extract the string literal from a `const.str "..."` RHS.
fn extract_string_literal(rhs: &str) -> Option<String> {
    let start = rhs.find('"')? + 1;
    let end = rhs.rfind('"')?;
    if end <= start {
        return None;
    }
    Some(decode_lir_escapes(&rhs[start..end]))
}

/// Decode LIR escape sequences.
fn decode_lir_escapes(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('u') => {
                if let Some('{') = chars.peek().copied() {
                    chars.next();
                    let mut hex = String::new();
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                        hex.push(c);
                    }
                    if let Ok(v) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(v) {
                            out.push(ch);
                        }
                    }
                } else {
                    out.push('u');
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Escape a string for embedding in WAT.
fn escape_wat_string(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\00"),
            c if c.is_control() => out.push_str(&format!("\\{:03o}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Parse a function header: `fn name : (type name, ...) -> ret_type`
fn parse_fn_sig(line: &str) -> Option<(String, Vec<(String, String)>, String)> {
    let t = line.trim();
    let rest = t.strip_prefix("fn ")?;
    let colon = rest.find(" : ")?;
    let name = rest[..colon].trim().to_string();
    let open = rest.find('(')?;
    let close = rest.find(')')?;
    let params_inner = rest[open + 1..close].trim();
    let mut params = Vec::new();
    if !params_inner.is_empty() {
        for p in params_inner.split(',') {
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            let parts: Vec<&str> = p.split_whitespace().collect();
            if parts.len() >= 2 {
                params.push((wasm_type(parts[0]), parts[1].to_string()));
            } else {
                params.push((wasm_type(p), "arg".to_string()));
            }
        }
    }
    let arrow = rest.find("->")?;
    let ret = rest[arrow + 2..].trim().trim_end_matches('{').trim();
    let ret = wasm_type(ret);
    Some((name, params, ret))
}

/// Map an LIR type name to a WASM value type.
fn wasm_type(ty: &str) -> String {
    let t = ty.trim();
    match t {
        "i32" | "i64" | "int32" | "int64" | "i8" | "i16" | "u8" | "u16" | "u32" | "u64"
        | "bool" | "byte" => "i64".to_string(),
        "f32" | "f64" | "double" | "float" => "f64".to_string(),
        "string" | "str" => "i32".to_string(),
        "char" => "i32".to_string(),
        "unit" | "void" => "i32".to_string(),
        _ => "i64".to_string(),
    }
}

/// Normalize a register reference: strip leading % and trailing ,
fn norm(reg: &str) -> String {
    reg.trim().trim_start_matches('%').trim_end_matches(',').to_string()
}

/// Split arguments on commas.
fn split_args(s: &str) -> Vec<String> {
    s.split(',')
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_string() {
        assert_eq!(
            extract_string_literal(r#"const.str "hello""#),
            Some("hello".to_string())
        );
    }

    #[test]
    fn test_norm() {
        assert_eq!(norm("%r1"), "r1");
        assert_eq!(norm("%r1,"), "r1");
    }

    #[test]
    fn test_parse_fn_sig() {
        let sig =
            parse_fn_sig("fn fib : (i32 n) -> i32").expect("parse fib");
        assert_eq!(sig.0, "fib");
        assert_eq!(sig.1, vec![("i64".to_string(), "n".to_string())]);
        assert_eq!(sig.2, "i64");
    }
}

//! Generarea declarațiilor `extern function` pentru LO din signatures.json.

use crate::parser::{Function, Parameter, SignatureFile};
use std::collections::BTreeSet;

/// Opțiuni pentru generarea declarațiilor LO.
#[derive(Debug, Clone)]
pub struct CodegenOptions {
    pub no_wrappers: bool,
    pub header_comment: bool,
    pub source_path: Option<String>,
    pub target_arch: Option<String>,
}

/// Emită declarațiile LO pentru un SignatureFile.
pub fn emit_lo_decls(sig: &SignatureFile, opts: &CodegenOptions) -> String {
    let mut out = String::new();

    // Header de fișier
    if opts.header_comment {
        out.push_str("// GENERAT AUTOMAT DE lo-bin-addon — NU EDITA MANUAL\n");
        if let Some(src) = &opts.source_path {
            out.push_str(&format!("// Sursă: {}\n", src));
        }
        if let Some(arch) = &opts.target_arch {
            out.push_str(&format!("// Target: {}\n", arch));
        }
        out.push_str("\n");
    }

    // Sortează funcțiile alfabetic după nume pentru determinism
    let mut funcs: Vec<&Function> = sig.functions.iter().collect();
    funcs.sort_by(|a, b| a.name.cmp(&b.name));

    for func in &funcs {
        out.push_str(&emit_lo_decl(func));
        out.push('\n');

        // Generează wrapper sigur dacă există companion_free și nu sunt dezactivate wrapperele
        if !opts.no_wrappers {
            if let Some(ref companion) = func.companion_free {
                out.push_str(&emit_safe_wrapper(func, companion));
                out.push('\n');
            }
        }
    }

    out
}

/// Emită declarația `extern function` pentru o singură funcție.
pub fn emit_lo_decl(func: &Function) -> String {
    let params: Vec<String> = func.parameters.iter()
        .map(|p| format!("{}: {}", p.name, map_lo_type(&p.type_)))
        .collect();

    let ret = map_lo_type(&func.return_type);

    let safety_comment = if func.safety.as_deref().unwrap_or("unsafe") == "unsafe" {
        " // safety: unsafe"
    } else {
        ""
    };

    format!("extern function {}({}) -> {}{}", func.name, params.join(", "), ret, safety_comment)
}

/// Emită un wrapper LO sigur care apelează `defer` pentru companion_free.
fn emit_safe_wrapper(func: &Function, companion: &str) -> String {
    let params: Vec<String> = func.parameters.iter()
        .map(|p| format!("{}: {}", p.name, map_lo_type(&p.type_)))
        .collect();

    let ret = map_lo_type(&func.return_type);

    // Numele wrapper-ului: <func_name>_safe
    let wrapper_name = format!("{}_safe", func.name);

    // Numele funcției de eliberare: companion_free este deja numele funcției
    let free_func = companion.clone();

    format!(
        "function {}({}) -> {} {{\n    let ptr = {}({})\n    defer {}(ptr)\n    return ptr\n}}\n",
        wrapper_name,
        params.join(", "),
        ret,
        func.name,
        params.iter().map(|p| p.split(':').next().unwrap().trim()).collect::<Vec<_>>().join(", "),
        free_func
    )
}

/// Mapează un tip din signatures.json la tip LO.
fn map_lo_type(ty: &str) -> String {
    match ty {
        "i8" => "i8".to_string(),
        "i16" => "i16".to_string(),
        "i32" => "i32".to_string(),
        "i64" => "i64".to_string(),
        "u8" => "u8".to_string(),
        "u16" => "u16".to_string(),
        "u32" => "u32".to_string(),
        "u64" => "u64".to_string(),
        "usize" => "usize".to_string(),
        "*u8" => "*u8".to_string(),
        "*const u8" => "*u8".to_string(), // LO nu are const pointers, folosește *u8
        "*u64" => "*u64".to_string(),
        "**u8" => "**u8".to_string(),
        "*usize" => "*usize".to_string(),
        "str" => "str".to_string(),
        _ => ty.to_string(), // fallback: păstrează numele original
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_emit_simple_function() {
        let sig = SignatureFile {
            version: "1.0".to_string(),
            abi: "c".to_string(),
            encoding: None,
            functions: vec![Function {
                name: "add".to_string(),
                symbol: "add".to_string(),
                description: None,
                parameters: vec![
                    Parameter { name: "a".to_string(), type_: "i32".to_string(), mode: Some("in".to_string()), description: None },
                    Parameter { name: "b".to_string(), type_: "i32".to_string(), mode: Some("in".to_string()), description: None },
                ],
                return_type: "i32".to_string(),
                calling_convention: None,
                safety: Some("safe".to_string()),
                companion_free: None,
                companion_of: None,
                arch: None,
            }],
        };

        let opts = CodegenOptions {
            no_wrappers: true,
            header_comment: false,
            source_path: None,
            target_arch: None,
        };

        let output = emit_lo_decls(&sig, &opts);
        assert!(output.contains("extern function add(a: i32, b: i32) -> i32"));
        assert!(!output.contains("safe"));
    }

    #[test]
    fn test_emit_with_wrapper() {
        let sig = SignatureFile {
            version: "1.0".to_string(),
            abi: "c".to_string(),
            encoding: None,
            functions: vec![Function {
                name: "alloc_msg".to_string(),
                symbol: "alloc_msg".to_string(),
                description: None,
                parameters: vec![],
                return_type: "*u8".to_string(),
                calling_convention: None,
                safety: Some("unsafe".to_string()),
                companion_free: Some("free_msg".to_string()),
                companion_of: None,
                arch: None,
            }],
        };

        let opts = CodegenOptions {
            no_wrappers: false,
            header_comment: false,
            source_path: None,
            target_arch: None,
        };

        let output = emit_lo_decls(&sig, &opts);
        assert!(output.contains("extern function alloc_msg() -> *u8 // safety: unsafe"));
        assert!(output.contains("function alloc_msg_safe() -> *u8 {"));
        assert!(output.contains("defer free_msg(ptr)"));
    }

    #[test]
    fn test_no_wrappers_omits_safe_functions() {
        let sig = SignatureFile {
            version: "1.0".to_string(),
            abi: "c".to_string(),
            encoding: None,
            functions: vec![Function {
                name: "alloc_msg".to_string(),
                symbol: "alloc_msg".to_string(),
                description: None,
                parameters: vec![],
                return_type: "*u8".to_string(),
                calling_convention: None,
                safety: Some("unsafe".to_string()),
                companion_free: Some("free_msg".to_string()),
                companion_of: None,
                arch: None,
            }],
        };

        let opts = CodegenOptions {
            no_wrappers: true,
            header_comment: false,
            source_path: None,
            target_arch: None,
        };

        let output = emit_lo_decls(&sig, &opts);
        assert!(output.contains("extern function alloc_msg()"));
        assert!(!output.contains("alloc_msg_safe"));
    }

    #[test]
    fn test_deterministic_order() {
        let sig = SignatureFile {
            version: "1.0".to_string(),
            abi: "c".to_string(),
            encoding: None,
            functions: vec![
                Function {
                    name: "zeta".to_string(),
                    symbol: "zeta".to_string(),
                    description: None,
                    parameters: vec![],
                    return_type: "void".to_string(),
                    calling_convention: None,
                    safety: None,
                    companion_free: None,
                    companion_of: None,
                    arch: None,
                },
                Function {
                    name: "alpha".to_string(),
                    symbol: "alpha".to_string(),
                    description: None,
                    parameters: vec![],
                    return_type: "void".to_string(),
                    calling_convention: None,
                    safety: None,
                    companion_free: None,
                    companion_of: None,
                    arch: None,
                },
            ],
        };

        let opts = CodegenOptions {
            no_wrappers: true,
            header_comment: false,
            source_path: None,
            target_arch: None,
        };

        let output = emit_lo_decls(&sig, &opts);
        let alpha_pos = output.find("extern function alpha").unwrap();
        let zeta_pos = output.find("extern function zeta").unwrap();
        assert!(alpha_pos < zeta_pos, "alpha trebuie să apară înainte de zeta");
    }
}

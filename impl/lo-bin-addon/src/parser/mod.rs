//! Parsarea și validarea fișierului `signatures.json`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Reprezintă întregul fișier signatures.json.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SignatureFile {
    pub version: String,
    pub abi: String,
    pub encoding: Option<String>,
    pub functions: Vec<Function>,
}

/// O funcție din signatures.json.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Function {
    pub name: String,
    pub symbol: String,
    pub description: Option<String>,
    pub parameters: Vec<Parameter>,
    pub return_type: String,
    pub calling_convention: Option<String>,
    pub safety: Option<String>,
    pub companion_free: Option<String>,
    pub companion_of: Option<String>,
    pub arch: Option<Vec<String>>,
}

/// Un parametru de funcție.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Parameter {
    pub name: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub mode: Option<String>,
    pub description: Option<String>,
}

/// Eroare de parsare JSON cu span-uri.
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("Eroare JSON la linia {line}, coloana {col}: {message}")]
    JsonError { line: usize, col: usize, message: String },
    #[error("Fișierul nu a putut fi citit: {0}")]
    IoError(String),
}

/// Eroare de validare.
#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("{field}: {message}")]
    ValidationError { field: String, message: String },
}

/// Parsează un fișier signatures.json.
pub fn parse_signatures(path: &std::path::Path) -> Result<SignatureFile, ParseError> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| ParseError::IoError(e.to_string()))?;
    
    eprintln!("DEBUG: Read {} bytes from {}", content.len(), path.display());
    eprintln!("DEBUG: First 200 chars: {}", &content[..content.len().min(200)]);

    let value: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| ParseError::JsonError {
            line: e.line(),
            col: e.column(),
            message: e.to_string(),
        })?;

    let sig: SignatureFile = serde_json::from_value(value)
        .map_err(|e| ParseError::JsonError {
            line: e.line(),
            col: e.column(),
            message: e.to_string(),
        })?;

    Ok(sig)
}

/// Validează un SignatureFile și returnează toate erorile găsite.
pub fn validate(sig: &SignatureFile) -> Result<(), Vec<ValidationError>> {
    let mut errors: Vec<ValidationError> = Vec::new();

    // Validează versiunea
    if sig.version != "1.0" {
        errors.push(ValidationError::ValidationError {
            field: "version".to_string(),
            message: format!("Versiune neașteptată '{}', așteptat '1.0'", sig.version),
        });
    }

    // Colectează numele funcțiilor pentru verificări de referințe
    let func_names: std::collections::HashSet<String> =
        sig.functions.iter().map(|f| f.name.clone()).collect();

    for func in &sig.functions {
        // Validează name (identificator LO)
        if !is_valid_lo_identifier(&func.name) {
            errors.push(ValidationError::ValidationError {
                field: format!("functions[].name ({})", func.name),
                message: "Nu este un identificator LO valid (regex: [a-z_][a-z0-9_]*)".to_string(),
            });
        }

        // Validează symbol (identificator C)
        if !is_valid_c_identifier(&func.symbol) {
            errors.push(ValidationError::ValidationError {
                field: format!("functions[].symbol ({})", func.symbol),
                message: "Nu este un identificator C valid".to_string(),
            });
        }

        // Validează tipurile parametrilor
        for param in &func.parameters {
            if !is_supported_type(&param.type_) {
                errors.push(ValidationError::ValidationError {
                    field: format!("functions[].parameters[].type_ ({})", param.type_),
                    message: "Tip neacceptat".to_string(),
                });
            }

            // Validează modul
            let mode = param.mode.as_deref().unwrap_or("in");
            if !matches!(mode, "in" | "out" | "inout") {
                errors.push(ValidationError::ValidationError {
                    field: format!("functions[].parameters[].mode ({})", mode),
                    message: "Modul trebuie să fie 'in', 'out' sau 'inout'".to_string(),
                });
            }
        }

        // Validează safety
        let safety = func.safety.as_deref().unwrap_or("unsafe");
        if !matches!(safety, "safe" | "unsafe") {
            errors.push(ValidationError::ValidationError {
                field: format!("functions[].safety ({})", safety),
                message: "Safety trebuie să fie 'safe' sau 'unsafe'".to_string(),
            });
        }

        // Validează companion_free (trebuie să se referă la o funcție existentă)
        if let Some(ref companion) = func.companion_free {
            if !func_names.contains(companion) {
                errors.push(ValidationError::ValidationError {
                    field: format!("functions[].companion_free ({})", companion),
                    message: "Funcția referită nu există în fișier".to_string(),
                });
            }
        }

        // Validează companion_of (trebuie să se referă la o funcție existentă)
        if let Some(ref companion_of) = func.companion_of {
            if !func_names.contains(companion_of) {
                errors.push(ValidationError::ValidationError {
                    field: format!("functions[].companion_of ({})", companion_of),
                    message: "Funcția referită nu există în fișier".to_string(),
                });
            }
        }
    }

    // Verifică pentru nume duplicate
    let mut seen_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    for func in &sig.functions {
        if !seen_names.insert(func.name.clone()) {
            errors.push(ValidationError::ValidationError {
                field: format!("functions[].name ({})", func.name),
                message: "Nume de funcție duplicat".to_string(),
            });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Verifică dacă un string este un identificator LO valid.
fn is_valid_lo_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Verifică dacă un string este un identificator C valid.
fn is_valid_c_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Verifică dacă un tip este acceptat.
fn is_supported_type(t: &str) -> bool {
    let supported = matches!(t,
        "i8" | "i16" | "i32" | "int32" | "i64" |
        "u8" | "u16" | "u32" | "uint32" | "u64" |
        "usize" |
        "*u8" | "*const u8" | "*u64" | "**u8" | "*usize" |
        "str"
    );
    if !supported {
        eprintln!("DEBUG: Unsupported type: '{}'", t);
    }
    supported
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_signatures() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {
                    "name": "add",
                    "symbol": "add",
                    "parameters": [
                        {"name": "a", "type": "int32", "mode": "in"},
                        {"name": "b", "type": "int32", "mode": "in"}
                    ],
                    "return_type": "int32",
                    "safety": "safe"
                }
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_ok());
    }

    #[test]
    fn test_invalid_version() {
        let json = r#"{
            "version": "2.0",
            "abi": "c",
            "functions": []
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_err());
    }

    #[test]
    fn test_duplicate_function_names() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "foo", "symbol": "foo", "parameters": [], "return_type": "void"},
                {"name": "foo", "symbol": "foo2", "parameters": [], "return_type": "void"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_err());
    }

    #[test]
    fn test_invalid_lo_identifier() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "123invalid", "symbol": "foo", "parameters": [], "return_type": "void"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_err());
    }

    #[test]
    fn test_unsupported_type() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "foo", "symbol": "foo", "parameters": [{"name": "x", "type": "f128", "mode": "in"}], "return_type": "void"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_err());
    }

    #[test]
    fn test_companion_free_references_existing() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "alloc_msg", "symbol": "alloc_msg", "parameters": [], "return_type": "*u8", "companion_free": "free_msg"},
                {"name": "free_msg", "symbol": "free_msg", "parameters": [{"name": "p", "type": "*u8", "mode": "in"}], "return_type": "void"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_ok());
    }

    #[test]
    fn test_companion_free_references_missing() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "alloc_msg", "symbol": "alloc_msg", "parameters": [], "return_type": "*u8", "companion_free": "nonexistent"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_err());
    }

    #[test]
    fn test_valid_modes() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "foo", "symbol": "foo", "parameters": [
                    {"name": "a", "type": "int32", "mode": "in"},
                    {"name": "b", "type": "*u8", "mode": "out"},
                    {"name": "c", "type": "int32", "mode": "inout"}
                ], "return_type": "void"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_ok());
    }

    #[test]
    fn test_default_mode_is_in() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "foo", "symbol": "foo", "parameters": [{"name": "a", "type": "int32"}], "return_type": "void"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_ok());
    }

    #[test]
    fn test_valid_safety_values() {
        let json = r#"{
            "version": "1.0",
            "abi": "c",
            "functions": [
                {"name": "foo", "symbol": "foo", "parameters": [], "return_type": "void", "safety": "safe"},
                {"name": "bar", "symbol": "bar", "parameters": [], "return_type": "void", "safety": "unsafe"}
            ]
        }"#;
        let sig: SignatureFile = serde_json::from_str(json).unwrap();
        assert!(validate(&sig).is_ok());
    }

    #[test]
    fn test_read_actual_file() {
        let content = std::fs::read_to_string("examples/signatures.json").unwrap();
        println!("Content length: {}", content.len());
        println!("First 200 chars: {}", &content[..content.len().min(200)]);
        let sig: SignatureFile = serde_json::from_str(&content).unwrap();
        println!("Parsed {} functions", sig.functions.len());
        assert!(sig.functions.len() >= 1);
    }
}

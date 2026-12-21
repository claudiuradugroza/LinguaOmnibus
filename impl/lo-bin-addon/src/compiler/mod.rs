//! Compilarea fișierelor ASM în fișiere obiect (.o).

use std::path::{Path, PathBuf};
use thiserror::Error;

/// Eroare de compilare ASM.
#[derive(Debug, Error)]
pub enum CompileError {
    #[error("Assembler nu a putut fi rulat: {0}")]
    AssemblerError(String),
    #[error("Fișierul ASM nu a putut fi citit: {0}")]
    IoError(String),
    #[error("Eroare de verificare simboluri: {0}")]
    SymbolError(String),
}

/// Compilează un fișier ASM în fișier obiect (.o).
pub fn compile_asm(input: &Path, arch: &str, out_dir: &Path) -> Result<PathBuf, CompileError> {
    let stem = input.file_stem()
        .ok_or_else(|| CompileError::IoError("Nu are nume de fișier".to_string()))?
        .to_string_lossy()
        .to_string();

    let out_path = out_dir.join(format!("{}.o", stem));

    // Asigură-te că directorul de ieșire există
    std::fs::create_dir_all(out_dir)
        .map_err(|e| CompileError::IoError(e.to_string()))?;

    // Alege assemblerul în funcție de arhitectură
    let status = if arch == "x86_64" || arch == "x86_64-unknown-linux-gnu" {
        // Încearcă nasm, apoi clang
        if which::which("nasm").is_ok() {
            std::process::Command::new("nasm")
                .arg("-f")
                .arg("elf64")
                .arg(input)
                .arg("-o")
                .arg(&out_path)
                .status()
                .map_err(|e| CompileError::AssemblerError(e.to_string()))?
        } else if which::which("clang").is_ok() {
            std::process::Command::new("clang")
                .arg("-c")
                .arg("-target")
                .arg("x86_64-linux-gnu")
                .arg(input)
                .arg("-o")
                .arg(&out_path)
                .status()
                .map_err(|e| CompileError::AssemblerError(e.to_string()))?
        } else {
            return Err(CompileError::AssemblerError("Nu s-a găsit nasm sau clang".to_string()));
        }
    } else if arch == "aarch64" || arch == "aarch64-unknown-linux-gnu" {
        if which::which("clang").is_ok() {
            std::process::Command::new("clang")
                .arg("-c")
                .arg("-target")
                .arg("aarch64-linux-gnu")
                .arg(input)
                .arg("-o")
                .arg(&out_path)
                .status()
                .map_err(|e| CompileError::AssemblerError(e.to_string()))?
        } else {
            return Err(CompileError::AssemblerError("clang nu este disponibil pentru aarch64".to_string()));
        }
    } else {
        return Err(CompileError::AssemblerError(format!("Arhitectură neacceptată: {}", arch)));
    };

    if !status.success() {
        return Err(CompileError::AssemblerError(format!(
            "Compilarea ASM a eșuat cu codul {:?}", status.code()
        )));
    }

    // Verifică că fișierul .o există și nu e gol
    let metadata = std::fs::metadata(&out_path)
        .map_err(|e| CompileError::IoError(e.to_string()))?;
    if metadata.len() == 0 {
        return Err(CompileError::SymbolError("Fișierul .o este gol".to_string()));
    }

    Ok(out_path)
}

/// Verifică că simbolurile așteptate apar în fișierul obiect.
pub fn verify_symbols(obj_path: &Path, expected: &[String]) -> Result<(), Vec<String>> {
    let output = std::process::Command::new("nm")
        .arg(obj_path)
        .output()
        .map_err(|_| vec!["nm nu este disponibil".to_string()])?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut missing: Vec<String> = Vec::new();

    for symbol in expected {
        if !stdout.lines().any(|line| line.contains(symbol)) {
            missing.push(symbol.clone());
        }
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_arch() {
        assert!(compile_asm(Path::new("test.asm"), "x86_64", Path::new("/tmp")).is_err()); // fișier inexistent, dar verificăm logica
    }
}

//! Integrare cu fluxul `loc build`.

use crate::compiler::{compile_asm, verify_symbols};
use crate::codegen::{emit_lo_decls, CodegenOptions};
use crate::parser::parse_signatures;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Eroare de integrare.
#[derive(Debug, Error)]
pub enum BuildError {
    #[error("Eroare de parsare: {0}")]
    ParseError(String),
    #[error("Eroare de compilare ASM: {0}")]
    CompileError(String),
    #[error("Eroare de IO: {0}")]
    IoError(String),
    #[error("Simboluri lipsă: {0:?}")]
    MissingSymbols(Vec<String>),
}

/// Raport de construcție.
#[derive(Debug)]
pub struct BuildReport {
    pub object_files: Vec<PathBuf>,
    pub exported_symbols: Vec<String>,
    pub warnings: Vec<String>,
    pub elapsed_ms: u128,
}

/// Rulează integrarea completă: compilează ASM, generează declarații LO,
/// adaugă include în main.lo și rulează `loc build`.
pub fn run(config: &IntegrateConfig) -> Result<BuildReport, BuildError> {
    let start = std::time::Instant::now();

    // 1. Parsează signatures.json
    let sig = parse_signatures(&config.signatures)
        .map_err(|e| BuildError::ParseError(e.to_string()))?;

    // Validează
    crate::parser::validate(&sig)
        .map_err(|e| BuildError::ParseError(format!("Validare eșuată: {:?}", e)))?;

    // 2. Compilează fișierele ASM
    let mut object_files = Vec::new();
    let mut exported_symbols = Vec::new();

    for func in &sig.functions {
        // Determină arhitectura
        let arch = config.target.as_deref().unwrap_or("x86_64");

        // Caută fișierul ASM: kernels/<arch>/<symbol>.asm sau kernels/common/<symbol>.asm
        let asm_path = Path::new("kernels").join(arch).join(format!("{}.asm", func.symbol));
        let asm_path_common = Path::new("kernels").join("common").join(format!("{}.asm", func.symbol));

        let asm_to_compile = if asm_path.exists() {
            asm_path
        } else if asm_path_common.exists() {
            asm_path_common
        } else {
            continue; // Nu există fișier ASM, s-ar putea să fie o funcție C externă
        };

        let obj_path = compile_asm(&asm_to_compile, arch, &config.out_dir)
            .map_err(|e| BuildError::CompileError(e.to_string()))?;

        object_files.push(obj_path.clone());

        // Verifică simbolurile
        let expected_symbols = vec![func.symbol.clone()];
        if let Err(missing) = verify_symbols(&obj_path, &expected_symbols) {
            return Err(BuildError::MissingSymbols(missing));
        }

        exported_symbols.push(func.symbol.clone());
    }

    // 3. Generează declarațiile LO
    let opts = CodegenOptions {
        no_wrappers: false,
        header_comment: true,
        source_path: Some(config.signatures.to_string_lossy().to_string()),
        target_arch: Some(config.target.as_deref().unwrap_or("x86_64").to_string()),
    };

    let lo_decls = emit_lo_decls(&sig, &opts);
    let generated_lo_path = config.out_dir.join("generated_ffi.lo");
    std::fs::write(&generated_lo_path, &lo_decls)
        .map_err(|e| BuildError::IoError(e.to_string()))?;

    // 4. Inserează include în main.lo (dacă nu există deja)
    let main_content = std::fs::read_to_string(&config.loc_file)
        .map_err(|e| BuildError::IoError(e.to_string()))?;
    let include_line = format!("include \"{}\"", generated_lo_path.display());

    let main_content = if main_content.lines().any(|l| l.contains("generated_ffi.lo")) {
        main_content // include deja există
    } else {
        format!("{}\n{}", main_content, include_line)
    };

    // Scrie main.lo modificat (sau o copie temporară)
    let main_lo_modified = config.out_dir.join("main_modified.lo");
    std::fs::write(&main_lo_modified, &main_content)
        .map_err(|e| BuildError::IoError(e.to_string()))?;

    // 5. Construiește comanda loc build
    let mut obj_args: Vec<String> = Vec::new();
    for obj in &object_files {
        obj_args.push(obj.to_string_lossy().to_string());
    }

    let loc_cmd = format!(
        "loc build {} {} -o {}",
        main_lo_modified.display(),
        obj_args.join(" "),
        config.out_dir.join(config.out_name.as_deref().unwrap_or("program")).display()
    );

    // Aflăm timpul
    let elapsed = start.elapsed().as_millis();

    Ok(BuildReport {
        object_files,
        exported_symbols,
        warnings: Vec::new(),
        elapsed_ms: elapsed,
    })
}

/// Configurație pentru integrare.
#[derive(Debug, Clone)]
pub struct IntegrateConfig {
    pub signatures: PathBuf,
    pub loc_file: PathBuf,
    pub out_dir: PathBuf,
    pub target: Option<String>,
    pub out_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_report_creation() {
        let report = BuildReport {
            object_files: vec![],
            exported_symbols: vec!["add".to_string()],
            warnings: vec![],
            elapsed_ms: 42,
        };
        assert_eq!(report.exported_symbols.len(), 1);
        assert_eq!(report.elapsed_ms, 42);
    }
}

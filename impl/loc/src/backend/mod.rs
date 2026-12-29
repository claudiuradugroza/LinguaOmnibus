//! Backend module for Lingua Omnibus.
//!
//! Provides the Backend trait and concrete backend implementations.
//! Phase 1: C-transpiler (see RFC-0003).

use std::io;

/// Backend error types.
#[derive(Debug)]
pub enum BackendError {
    /// An LIR instruction is not supported by this backend.
    UnsupportedInstruction(String),
    /// I/O error.
    IoError(io::Error),
    /// Linker/compiler error.
    LinkerError(String),
    /// Parse error in LIR.
    ParseError(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::UnsupportedInstruction(s) => write!(f, "Unsupported instruction: {}", s),
            BackendError::IoError(e) => write!(f, "IO error: {}", e),
            BackendError::LinkerError(s) => write!(f, "Linker error: {}", s),
            BackendError::ParseError(s) => write!(f, "Parse error: {}", s),
        }
    }
}

impl std::error::Error for BackendError {}

impl From<io::Error> for BackendError {
    fn from(e: io::Error) -> Self {
        BackendError::IoError(e)
    }
}

/// Backend trait for code generation.
pub trait Backend {
    fn name(&self) -> &'static str;
    /// Set the target architecture (e.g. "x86_64", "aarch64", "arm64").
    /// Defaults to "x86_64". Used to pick `-march` and the LLVM target triple.
    fn set_target_arch(&mut self, arch: &str);
    /// Emit LIR to a native binary. `extra_objects` are additional .o/.obj
    /// files to link into the final binary (e.g. from lo-bin-addon).
    fn emit(
        &self,
        lir_source: &str,
        extra_objects: &[std::path::PathBuf],
    ) -> Result<Vec<u8>, BackendError>;
}

/// Map a target architecture name to a clang/gcc `-march` value.
pub fn target_march(arch: &str) -> &'static str {
    match arch {
        "aarch64" | "arm64" => "-march=armv8-a",
        _ => "-march=x86-64",
    }
}

/// Map a target architecture name to an LLVM target triple for the host OS.
pub fn target_triple(arch: &str) -> String {
    let arch_part = if arch == "aarch64" || arch == "arm64" {
        "aarch64"
    } else {
        "x86_64"
    };
    let os_part = if cfg!(target_os = "windows") {
        "pc-windows-msvc"
    } else if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "unknown-linux-gnu"
    };
    format!("{}-{}", arch_part, os_part)
}

/// Select a backend by name.
pub fn select_backend(name: &str) -> Box<dyn Backend> {
    match name {
        "c" | "x86_64-via-c" => Box::new(c::CBackend::new()),
        "x86_64" | "native" => Box::new(x86_64::X86_64Backend::new()),
        "llvm" | "llvm-ir" => Box::new(llvm::LlvmBackend::new()),
        "qasm3" | "quantum" => Box::new(c::CBackend::new()), // QASM handled separately
        _ => panic!("Unknown backend: {}", name),
    }
}

/// Candidate C compiler executables, in preference order.
///
/// Bare names are resolved via `PATH`. Absolute paths are only included when
/// the file actually exists on this machine, so every entry is safe to try.
pub fn compiler_candidates() -> Vec<String> {
    let mut candidates: Vec<String> = vec![
        "clang".to_string(),
        "gcc".to_string(),
        "cc".to_string(),
        "tcc".to_string(),
    ];
    let mut install_paths: Vec<String> = Vec::new();
    #[cfg(target_os = "windows")]
    {
        install_paths.push(r"C:\Program Files\LLVM\bin\clang.exe".to_string());
        install_paths.push(r"C:\Program Files (x86)\LLVM\bin\clang.exe".to_string());
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            install_paths.push(format!(r"{}\Programs\LLVM\bin\clang.exe", local));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        install_paths.push("/usr/bin/clang".to_string());
        install_paths.push("/usr/local/bin/clang".to_string());
        install_paths.push("/opt/homebrew/bin/clang".to_string());
        install_paths.push("/usr/bin/gcc".to_string());
        install_paths.push("/usr/local/bin/gcc".to_string());
    }
    for path in install_paths {
        if std::path::Path::new(&path).exists() {
            candidates.push(path);
        }
    }
    candidates
}

pub mod c;
pub mod temp;
pub mod x86_64;
pub mod llvm;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiler_candidates_are_usable() {
        let candidates = compiler_candidates();
        assert_eq!(candidates[0], "clang", "PATH names come first");
        // Any absolute path offered as a fallback must exist on disk.
        for p in &candidates {
            if p.contains('/') || p.contains('\\') {
                assert!(
                    std::path::Path::new(p).exists(),
                    "stale compiler path: {}",
                    p
                );
            }
        }
    }
}
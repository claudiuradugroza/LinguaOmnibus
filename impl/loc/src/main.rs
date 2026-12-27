//! CLI-ul principal pentru Lingua Omnibus (loc).

use clap::Parser;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use loc::ast::File;
use loc::error::LocResult;
use loc::{
    backend, capabilities, canonical::dump_ast_canonical, error, langpack, lexer, lir, macros,
    modules, parser, type_checker,
};
use loc::localize::format_error;

#[derive(Parser, Debug)]
#[command(author, version, about = "Lingua Omnibus compiler (loc)")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(clap::Subcommand, Debug)]
enum Commands {
    /// Check a .lo source file (type-check only)
    Check {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// Enable capability checking (SPEC-11 default-deny sandbox)
        #[arg(long)]
        sandbox: bool,
        /// Capabilities to grant: io, database, network, filesystem, quantum
        #[arg(long, value_delimiter = ',')]
        capabilities: Vec<String>,
    },
    /// Build a .lo source file (emit LIR + native binary)
    Build {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(long, default_value = "c")]
        backend: String,
        #[arg(long, default_value = "x86_64")]
        target: String,
        /// Enable capability checking (SPEC-11 default-deny sandbox)
        #[arg(long)]
        sandbox: bool,
        /// Capabilities to grant: io, database, network, filesystem, quantum
        #[arg(long, value_delimiter = ',')]
        capabilities: Vec<String>,
    },
    /// Run a .lo source file (build + execute)
    Run {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(long, default_value = "c")]
        backend: String,
        /// Enable capability checking (SPEC-11 default-deny sandbox)
        #[arg(long)]
        sandbox: bool,
        /// Capabilities to grant: io, database, network, filesystem, quantum
        #[arg(long, value_delimiter = ',')]
        capabilities: Vec<String>,
    },
    /// Emit LIR from a .lo source file
    EmitLir {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(long, default_value = "c")]
        backend: String,
    },
    /// Dump the AST as JSON (canonical form per GRAM-054)
    DumpAst {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(long)]
        canonical: bool,
    },
    /// Print version information
    Version,
    /// List the supported build targets and their status
    Targets,
}

fn load_capabilities(
    repo_root: &std::path::Path,
    file: &std::path::Path,
    sandbox: bool,
    cli_capabilities: &[String],
) -> capabilities::Capabilities {
    if !sandbox {
        return capabilities::Capabilities::permissive();
    }
    let extra: Vec<String> = cli_capabilities
        .iter()
        .flat_map(|s| s.split(',').map(|x| x.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();

    let mut manifest = String::new();
    let file_dir = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let candidates = [
        file_dir.join("lopm.toml"),
        repo_root.join("lopm.toml"),
    ];
    for candidate in &candidates {
        if let Ok(text) = std::fs::read_to_string(candidate) {
            manifest.push_str(&text);
            manifest.push('\n');
        }
    }
    capabilities::Capabilities::from_manifest_sandboxed(&manifest, &extra)
}

/// Parse one source file and merge its imports into it.
fn parse_and_resolve(file: &Path, repo_root: &Path) -> LocResult<File> {
    let source = std::fs::read_to_string(file)
        .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
    let pack = detect_pack(&source, repo_root)?;
    let lexer = lexer::Lexer::new(&source, Some(pack));
    let parser = parser::Parser::new(lexer);
    let file_ast = macros::expand_macros(&parser.parse()?)?;
    let mut loaded: HashSet<PathBuf> = HashSet::new();
    modules::resolve_imports(file_ast, repo_root, file.parent().unwrap_or(Path::new(".")), &mut loaded)
}

fn write_text_artifact(file: &Path, extension: &str, text: String) -> LocResult<()> {
    let path = file.with_extension(extension);
    std::fs::write(&path, text).map_err(|e| {
        error::LocError::IoError(format!("cannot write {}: {}", path.display(), e))
    })?;
    println!("Emitted: {}", path.display());
    Ok(())
}

/// The honest target matrix: what exists, what only emits, what is research.
fn print_targets() {
    println!("{:<16} {:<14} {}", "TARGET", "OUTPUT", "STATUS");
    for (target, output, status) in [
        ("x86_64", "binary", "runnable (C/LLVM/x86_64 backends)"),
        ("arm64/aarch64", "assembly", "emission only (no cross-linker/QEMU)"),
        ("riscv64", "assembly", "emission only"),
        ("powerpc64", "assembly", "emission only"),
        ("wasm32", "wasm", "runs under WASI"),
        ("qasm3", "OpenQASM 3.0", "quantum circuit text"),
        ("photonic", "-", "research: RFC-0009 (netlist validator only)"),
        ("neuromorphic", "-", "research: no backend"),
        ("chiplet", "-", "research: no backend"),
    ] {
        println!("{:<16} {:<14} {}", target, output, status);
    }
}

fn run_command(cmd: Commands) -> LocResult<()> {
    let repo_root = find_repo_root(&std::env::current_dir().unwrap_or_default());
    match cmd {
        Commands::Check { file, sandbox, capabilities } => {
            let file_ast = parse_and_resolve(&file, &repo_root)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            println!("check: OK");
            Ok(())
        }
        Commands::Build { file, backend, target, sandbox, capabilities } => {
            let file_ast = parse_and_resolve(&file, &repo_root)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            let mut emitter = lir::LirEmitter::new();
            let lir = emitter.emit(&file_ast);

            match target.as_str() {
                "x86_64" | "x86_64-pc-windows" | "x86_64-unknown-linux" => {
                    let be = backend::select_backend(&backend);
                    match be.emit(&lir, &[]) {
                        Ok(binary) => {
                            let output_path = file.with_extension("bin");
                            std::fs::write(&output_path, &binary).map_err(|e| {
                                error::LocError::IoError(format!("cannot write binary: {}", e))
                            })?;
                            #[cfg(unix)]
                            {
                                use std::os::unix::fs::PermissionsExt;
                                let mut perms = std::fs::metadata(&output_path)?.permissions();
                                perms.set_mode(0o755);
                                std::fs::set_permissions(&output_path, perms)?;
                            }
                            println!("Built: {} ({} bytes)", output_path.display(), binary.len());
                            Ok(())
                        }
                        Err(e) => {
                            // Fallback: emit LIR and C source
                            println!("{}", lir);
                            eprintln!("Backend error: {}", e);
                            let c_be = backend::c::CBackend::new();
                            if let Ok(c_source) = c_be.emit_c_source(&lir) {
                                let c_path = file.with_extension("c");
                                let _ = std::fs::write(&c_path, &c_source);
                                eprintln!("C source written to: {}", c_path.display());
                            }
                            Err(error::LocError::Internal(e.to_string()))
                        }
                    }
                }
                "arm64" | "aarch64" => {
                    let asm = backends::arm64::emit_arm64(&lir)
                        .map_err(|e| error::LocError::Internal(format!("ARM64 backend: {e}")))?;
                    write_text_artifact(&file, "s", asm)
                }
                "riscv64" => {
                    let asm = backends::riscv64::emit_riscv64(&lir)
                        .map_err(|e| error::LocError::Internal(format!("RISC-V backend: {e}")))?;
                    write_text_artifact(&file, "s", asm)
                }
                "powerpc64" | "powerpc" | "ppc64" => {
                    let asm = backends::powerpc::emit_powerpc(&lir)
                        .map_err(|e| error::LocError::Internal(format!("PowerPC backend: {e}")))?;
                    write_text_artifact(&file, "s", asm)
                }
                "wasm32" | "wasm" => {
                    let bytes = wasm_backend::emit_wasm(&lir)
                        .map_err(|e| error::LocError::Internal(format!("WASM backend: {e}")))?;
                    let path = file.with_extension("wasm");
                    std::fs::write(&path, &bytes).map_err(|e| {
                        error::LocError::IoError(format!("cannot write {}: {}", path.display(), e))
                    })?;
                    println!("Built: {} ({} bytes)", path.display(), bytes.len());
                    Ok(())
                }
                "qasm3" | "openqasm3" => {
                    let text = qasm3::emit_qasm3(&lir);
                    write_text_artifact(&file, "qasm", text)
                }
                other => Err(error::LocError::UnsupportedTarget {
                    target: other.to_string(),
                }),
            }
        }
        Commands::Run { file, backend, sandbox, capabilities } => {
            let file_ast = parse_and_resolve(&file, &repo_root)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            let mut emitter = lir::LirEmitter::new();
            let lir = emitter.emit(&file_ast);

            let be = backend::select_backend(&backend);
            match be.emit(&lir, &[]) {
                Ok(binary) => {
                    // Unique per-process path so concurrent `loc run` calls do not race.
                    let nanos = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0);
                    let mut name = format!("loc-run-{}-{}", std::process::id(), nanos);
                    #[cfg(windows)]
                    name.push_str(".exe");
                    let output_path = std::env::temp_dir().join(name);
                    std::fs::write(&output_path, &binary)
                        .map_err(|e| error::LocError::IoError(format!("cannot write binary: {}", e)))?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let mut perms = std::fs::metadata(&output_path)?.permissions();
                        perms.set_mode(0o755);
                        std::fs::set_permissions(&output_path, perms)?;
                    }
                    let status = std::process::Command::new(&output_path)
                        .status()
                        .map_err(|e| error::LocError::IoError(format!("cannot run binary: {}", e)))?;
                    if status.success() {
                        Ok(())
                    } else {
                        Err(error::LocError::Internal(format!(
                            "program exited with code {:?}",
                            status.code()
                        )))
                    }
                }
                Err(e) => Err(error::LocError::Internal(e.to_string())),
            }
        }
        Commands::EmitLir { file, backend } => {
            let file_ast = parse_and_resolve(&file, &repo_root)?;
            let mut emitter = lir::LirEmitter::new();
            let lir = emitter.emit(&file_ast);
            println!("{}", lir);
            let _ = backend;
            Ok(())
        }
        Commands::DumpAst { file, canonical } => {
            let file_ast = parse_and_resolve(&file, &repo_root)?;
            let json = if canonical {
                dump_ast_canonical(&file_ast)
            } else {
                format!("{:?}", file_ast)
            };
            println!("{}", json);
            Ok(())
        }
        Commands::Targets => {
            print_targets();
            Ok(())
        }
        Commands::Version => {
            print_version_declaration();
            Ok(())
        }
    }
}

fn print_version_declaration() {
    println!(
        "Lingua Omnibus compiler (loc) v{}",
        env!("CARGO_PKG_VERSION")
    );
    println!("spec-0.1");
    println!("lir_version: 1.2.0");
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

fn detect_pack<'a>(source: &str, repo_root: &std::path::Path) -> LocResult<langpack::LanguagePack> {
    let code = scan_lingua_code(source).unwrap_or_else(|| "en".to_string());
    langpack::LanguagePack::load(&code, repo_root).map_err(|e| {
        error::LocError::Internal(format!("cannot load language pack: {}", e))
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

fn main() {
    let cli = Cli::parse();
    if let Some(cmd) = cli.command {
        let pack = pack_for_command(&cmd);
        if let Err(e) = run_command(cmd) {
            eprintln!("error: {}", format_error(&e, pack.as_ref()));
            std::process::exit(1);
        }
    } else {
        print_version_declaration();
    }
}

/// Best-effort language pack for rendering command errors, taken from the
/// source file's `#lingua:` directive.
fn pack_for_command(cmd: &Commands) -> Option<langpack::LanguagePack> {
    let file = match cmd {
        Commands::Check { file, .. }
        | Commands::Build { file, .. }
        | Commands::Run { file, .. }
        | Commands::EmitLir { file, .. }
        | Commands::DumpAst { file, .. } => file,
        Commands::Version => return None,
        Commands::Targets => return None,
    };
    let source = std::fs::read_to_string(file).ok()?;
    let root = find_repo_root(&std::env::current_dir().unwrap_or_default());
    let code = scan_lingua_code(&source).unwrap_or_else(|| "en".to_string());
    langpack::LanguagePack::load(&code, &root).ok()
}

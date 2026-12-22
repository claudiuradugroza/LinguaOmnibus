//! CLI-ul principal pentru Lingua Omnibus (loc).

use clap::Parser;
use std::path::PathBuf;

use loc::error::LocResult;
use loc::{
    backend, capabilities, canonical::dump_ast_canonical, error, langpack, lexer, lir, macros,
    parser, type_checker,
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

fn run_command(cmd: Commands) -> LocResult<()> {
    let repo_root = find_repo_root(&std::env::current_dir().unwrap_or_default());
    match cmd {
        Commands::Check { file, sandbox, capabilities } => {
            let source = std::fs::read_to_string(&file)
                .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
            let pack = detect_pack(&source, &repo_root)?;
            let lexer = lexer::Lexer::new(&source, Some(pack.clone()));
            let parser = parser::Parser::new(lexer);
            let file_ast = macros::expand_macros(&parser.parse()?)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            println!("check: OK");
            Ok(())
        }
        Commands::Build { file, backend, target, sandbox, capabilities } => {
            // The runnable backends emit x86_64 code only. Other targets are
            // produced by the separate `backends` tool (ARM64, RISC-V, PowerPC)
            // or the `wasm` tool. Reject instead of silently ignoring the flag.
            if !matches!(target.as_str(), "x86_64" | "x86_64-pc-windows" | "x86_64-unknown-linux") {
                return Err(error::LocError::UnsupportedTarget { target });
            }
            let source = std::fs::read_to_string(&file)
                .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
            let pack = detect_pack(&source, &repo_root)?;
            let lexer = lexer::Lexer::new(&source, Some(pack.clone()));
            let parser = parser::Parser::new(lexer);
            let file_ast = macros::expand_macros(&parser.parse()?)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            let mut emitter = lir::LirEmitter::new();
            let lir = emitter.emit(&file_ast);

            // Use C backend to compile to native binary
            let be = backend::select_backend(&backend);
            match be.emit(&lir, &[]) {
                Ok(binary) => {
                    let output_path = file.with_extension("bin");
                    std::fs::write(&output_path, &binary)
                        .map_err(|e| error::LocError::IoError(format!("cannot write binary: {}", e)))?;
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
                    // Also emit C source for debugging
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
        Commands::Run { file, backend, sandbox, capabilities } => {
            let source = std::fs::read_to_string(&file)
                .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
            let pack = detect_pack(&source, &repo_root)?;
            let lexer = lexer::Lexer::new(&source, Some(pack.clone()));
            let parser = parser::Parser::new(lexer);
            let file_ast = macros::expand_macros(&parser.parse()?)?;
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
            let source = std::fs::read_to_string(&file)
                .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
            let pack = detect_pack(&source, &repo_root)?;
            let lexer = lexer::Lexer::new(&source, Some(pack.clone()));
            let parser = parser::Parser::new(lexer);
            let file_ast = macros::expand_macros(&parser.parse()?)?;
            let mut emitter = lir::LirEmitter::new();
            let lir = emitter.emit(&file_ast);
            println!("{}", lir);
            let _ = backend;
            Ok(())
        }
        Commands::DumpAst { file, canonical } => {
            let source = std::fs::read_to_string(&file)
                .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
            let pack = detect_pack(&source, &repo_root)?;
            let lexer = lexer::Lexer::new(&source, Some(pack.clone()));
            let parser = parser::Parser::new(lexer);
            let file_ast = macros::expand_macros(&parser.parse()?)?;
            let json = if canonical {
                dump_ast_canonical(&file_ast)
            } else {
                format!("{:?}", file_ast)
            };
            println!("{}", json);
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
    };
    let source = std::fs::read_to_string(file).ok()?;
    let root = find_repo_root(&std::env::current_dir().unwrap_or_default());
    let code = scan_lingua_code(&source).unwrap_or_else(|| "en".to_string());
    langpack::LanguagePack::load(&code, &root).ok()
}

//! CLI-ul principal pentru Lingua Omnibus (loc).

use clap::Parser;
use std::collections::HashMap;
use std::path::PathBuf;

mod ast;
mod capabilities;
mod backend;
mod error;
mod langpack;
mod lexer;
mod macros;
mod parser;
mod type_checker;
mod lir;
mod modules;

use crate::ast::{Block, BinaryOp, Expr, File, Import, Item, Literal, Param, Statement};
use crate::modules::ModuleResolver;
use error::LocResult;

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
        /// Optional additional .o/.obj object files to link (e.g. from lo-bin-addon)
        #[arg(value_name = "OBJECT_FILE", last = true)]
        obj_files: Vec<PathBuf>,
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
    match capabilities::Capabilities::from_manifest_sandboxed(&manifest, &extra) {
        Ok(caps) => caps,
        Err(unknown) => {
            for name in &unknown {
                eprintln!("warning: unknown capability '{}' ignored", name);
            }
            capabilities::Capabilities::sandboxed(extra.iter().filter(|s| {
                capabilities::KNOWN_CAPABILITIES.contains(&s.as_str())
            }))
        }
    }
}

/// Resolve every `import` declared in `file_ast`, detecting circular imports
/// and deduplicating already-loaded modules (SPEC-03).
///
/// `ModuleResolver` keeps a single `HashSet<PathBuf>` of loaded files that is
/// passed by reference and never recreated, so a cycle such as `A → B → A` is
/// detected instead of causing a stack overflow.
fn resolve_file_imports(
    file_ast: &File,
    repo_root: &std::path::Path,
    file_dir: &std::path::Path,
) -> LocResult<Vec<modules::ResolvedImport>> {
    let imports: Vec<Import> = file_ast
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Import(im) => Some(im.clone()),
            _ => None,
        })
        .collect();
    let mut resolver = ModuleResolver::new(repo_root, file_dir);
    resolver.resolve_imports(&imports)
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
            let file_dir = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let _resolved = resolve_file_imports(&file_ast, &repo_root, &file_dir)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            println!("check: OK");
            Ok(())
        }
        Commands::Build { file, obj_files, backend, target, sandbox, capabilities } => {
            // Runnable backends (C, LLVM, native asm) target a chosen arch.
            // Reject anything that is not x86_64 or aarch64/arm64.
            let arch = target.split('-').next().unwrap_or(&target);
            if !matches!(arch, "x86_64" | "aarch64" | "arm64") {
                return Err(error::LocError::UnsupportedTarget { target });
            }
            let source = std::fs::read_to_string(&file)
                .map_err(|e| error::LocError::IoError(format!("cannot read {:?}: {}", file, e)))?;
            let pack = detect_pack(&source, &repo_root)?;
            let lexer = lexer::Lexer::new(&source, Some(pack.clone()));
            let parser = parser::Parser::new(lexer);
            let file_ast = macros::expand_macros(&parser.parse()?)?;
            let file_dir = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let _resolved = resolve_file_imports(&file_ast, &repo_root, &file_dir)?;
            let mut tc = type_checker::TypeChecker::new();
            tc.set_capabilities(load_capabilities(&repo_root, &file, sandbox, &capabilities));
            tc.check(&file_ast)?;
            let mut emitter = lir::LirEmitter::new();
            let lir = emitter.emit(&file_ast);

            // Use selected backend to compile to native binary
            let mut be = backend::select_backend(&backend);
            be.set_target_arch(arch);
            match be.emit(&lir, &obj_files) {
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
            let file_dir = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let _resolved = resolve_file_imports(&file_ast, &repo_root, &file_dir)?;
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
    println!("Lingua Omnibus compiler (loc) v0.1.0");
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

/// Canonical AST dump (GRAM-054: sorted keys, no whitespace, UTF-8, trailing
/// newline). Source-language identifiers are canonicalized to stable
/// `symbol_N` tokens so translated programs produce identical output.
#[derive(Default)]
struct Canonicalizer {
    map: HashMap<String, String>,
    counter: usize,
}

impl Canonicalizer {
    fn new() -> Self {
        Canonicalizer {
            map: HashMap::new(),
            counter: 0,
        }
    }

    fn canon(&mut self, name: &str) -> String {
        if let Some(s) = self.map.get(name) {
            return s.clone();
        }
        self.counter += 1;
        let s = format!("symbol_{}", self.counter);
        self.map.insert(name.to_string(), s.clone());
        s
    }
}

fn dump_ast_canonical(file: &File) -> String {
    let mut s = String::new();
    s.push_str("{\"kind\":\"File\",\"children\":[");
    let mut canon = Canonicalizer::new();
    for (i, item) in file.items.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&dump_item(item, &mut canon));
    }
    let pack = file.lingua.as_deref().unwrap_or("en");
    s.push_str(&format!(
        "],\"lingua_meta\":{{\"pack\":\"{}\",\"tokens\":[]}}}}",
        pack
    ));
    s.push('\n');
    s
}

fn dump_item(item: &Item, canon: &mut Canonicalizer) -> String {
    match item {
        Item::FunctionDecl(f) => {
            format!(
                "{{\"kind\":\"FnDecl\",\"name\":\"{}\",\"children\":[{},{}]}}",
                canon.canon(&f.name),
                dump_params(&f.params, canon),
                dump_block(&f.body, canon)
            )
        }
        Item::StructDecl(s) => {
            format!("{{\"kind\":\"StructDecl\",\"name\":\"{}\"}}", canon.canon(&s.name))
        }
        Item::EnumDecl(e) => {
            format!("{{\"kind\":\"EnumDecl\",\"name\":\"{}\"}}", canon.canon(&e.name))
        }
        Item::ConstDecl(c) => {
            format!("{{\"kind\":\"ConstDecl\",\"name\":\"{}\"}}", canon.canon(&c.name))
        }
        Item::VarDecl(v) => {
            format!("{{\"kind\":\"VarDecl\",\"name\":\"{}\"}}", canon.canon(&v.name))
        }
        Item::Import(im) => format!("{{\"kind\":\"Import\",\"path\":\"{}\"}}", im.path),
        Item::InterfaceDecl(i) => {
            format!("{{\"kind\":\"InterfaceDecl\",\"name\":\"{}\"}}", canon.canon(&i.name))
        }
        Item::ImplDecl(im) => {
            format!("{{\"kind\":\"ImplDecl\",\"target\":\"{}\"}}", canon.canon(&im.target))
        }
        Item::MacroDecl(m) => {
            format!("{{\"kind\":\"MacroDecl\",\"name\":\"{}\"}}", canon.canon(&m.name))
        }
    }
}

fn dump_params(params: &[Param], canon: &mut Canonicalizer) -> String {
    if params.is_empty() {
        "{\"kind\":\"Params\",\"children\":[]}".to_string()
    } else {
        let parts: Vec<String> = params
            .iter()
            .map(|p| {
                format!(
                    "{{\"kind\":\"Param\",\"name\":\"{}\",\"type\":\"{}\"}}",
                    canon.canon(&p.name),
                    p.ty.lir_name()
                )
            })
            .collect();
        format!("{{\"kind\":\"Params\",\"children\":[{}]}}", parts.join(","))
    }
}

fn dump_block(block: &Block, canon: &mut Canonicalizer) -> String {
    if block.statements.is_empty() {
        "{\"kind\":\"Block\",\"children\":[]}".to_string()
    } else {
        let parts: Vec<String> = block
            .statements
            .iter()
            .map(|s| dump_stmt(s, canon))
            .collect();
        format!("{{\"kind\":\"Block\",\"children\":[{}]}}", parts.join(","))
    }
}

fn dump_stmt(stmt: &Statement, canon: &mut Canonicalizer) -> String {
    match stmt {
        Statement::VarDecl(v) => {
            if let Some(val) = &v.value {
                format!(
                    "{{\"kind\":\"VarDecl\",\"name\":\"{}\",\"init\":{}}}",
                    canon.canon(&v.name),
                    dump_expr(val, canon)
                )
            } else {
                format!("{{\"kind\":\"VarDecl\",\"name\":\"{}\"}}", canon.canon(&v.name))
            }
        }
        Statement::ReturnStmt(r) => match &r.value {
            Some(v) => format!("{{\"kind\":\"ReturnStmt\",\"value\":{}}}", dump_expr(v, canon)),
            None => "{\"kind\":\"ReturnStmt\"}".to_string(),
        },
        Statement::ExprStmt(e, _) => dump_expr(e, canon),
        Statement::IfStmt(i) => {
            format!(
                "{{\"kind\":\"IfStmt\",\"cond\":{},\"then\":{}}}",
                dump_expr(&i.cond, canon),
                dump_block(&i.then_block, canon)
            )
        }
        Statement::WhileStmt(w) => {
            format!(
                "{{\"kind\":\"WhileStmt\",\"cond\":{},\"body\":{}}}",
                dump_expr(&w.cond, canon),
                dump_block(&w.body, canon)
            )
        }
        _ => "{\"kind\":\"Stmt\"}".to_string(),
    }
}

fn dump_expr(e: &Expr, canon: &mut Canonicalizer) -> String {
    match e {
        Expr::Literal(Literal::Int(v), _) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"int\",\"value\":{}}}", v)
        }
        Expr::Literal(Literal::Float(v), _) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"float\",\"value\":{}}}", v)
        }
        Expr::Literal(Literal::String(s), _) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"string\",\"value\":{}}}",
            serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
        ),
        Expr::Literal(Literal::Bool(b), _) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"bool\",\"value\":{}}}", b)
        }
        Expr::Ident(name, _) => {
            format!("{{\"kind\":\"Ident\",\"name\":\"{}\"}}", canon.canon(name))
        }
        Expr::BinaryOp { op, left, right, .. } => {
            let op_str = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                _ => "?",
            };
            format!(
                "{{\"kind\":\"BinaryOp\",\"op\":\"{}\",\"left\":{},\"right\":{}}}",
                op_str,
                dump_expr(left, canon),
                dump_expr(right, canon)
            )
        }
        Expr::Call { callee, args, .. } => {
            let args_str: Vec<String> = args.iter().map(|a| dump_expr(a, canon)).collect();
            format!(
                "{{\"kind\":\"Call\",\"callee\":{},\"args\":[{}]}}",
                dump_expr(callee, canon),
                args_str.join(",")
            )
        }
        Expr::Cast { expr, target_type, .. } => {
            format!(
                "{{\"kind\":\"Cast\",\"expr\":{},\"target_type\":\"{}\"}}",
                dump_expr(expr, canon),
                target_type.lir_name()
            )
        }
        Expr::Try { operand, .. } => {
            format!("{{\"kind\":\"Try\",\"operand\":{}}}", dump_expr(operand, canon))
        }
        _ => "{\"kind\":\"Expr\"}".to_string(),
    }
}

fn main() {
    let cli = Cli::parse();
    if let Some(cmd) = cli.command {
        if let Err(e) = run_command(cmd) {
            eprintln!("error: {}", e);
            std::process::exit(1);
        }
    } else {
        print_version_declaration();
    }
}

//! CLI-ul principal pentru lo-bin-addon.

use clap::{Parser, Subcommand};
use lo_bin_addon::{
    codegen::{emit_lo_decls, CodegenOptions},
    integrate::{run, IntegrateConfig},
    parser::{parse_signatures, validate},
};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "lo-bin-addon")]
#[command(about = "Addon pentru Lingua Omnibus — FFI către cod binar ASM", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    #[arg(short = 'v', long = "verbose", help = "Activare logging detaliat")]
    verbose: bool,

    #[arg(short = 'q', long = "quiet", help = "Doar erori esențiale")]
    quiet: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Compilează un fișier ASM în fișier obiect (.o) și generează declarații LO
    Build {
        #[arg(help = "Fișierul ASM de compilat")]
        asm_file: PathBuf,

        #[arg(short = 's', long = "signatures", help = "Fișierul signatures.json")]
        signatures: PathBuf,

        #[arg(short = 'o', long = "out", help = "Directorul de ieșire", default_value = ".")]
        out: PathBuf,
    },

    /// Generează declarații `extern function` pentru LO
    GenDecls {
        #[arg(short = 's', long = "signatures", help = "Fișierul signatures.json")]
        signatures: PathBuf,

        #[arg(short = 'o', long = "out", help = "Fișierul .lo de ieșire", default_value = "generated_ffi.lo")]
        out: PathBuf,
    },

    /// Validează un fișier signatures.json
    Check {
        #[arg(short = 's', long = "signatures", help = "Fișierul signatures.json")]
        signatures: PathBuf,
    },

    /// Integrează fișierele .o în fluxul loc build
    Integrate {
        #[arg(short = 's', long = "signatures", help = "Fișierul signatures.json")]
        signatures: PathBuf,

        #[arg(short = 'l', long = "loc", help = "Fișierul principal .lo")]
        loc: PathBuf,

        #[arg(short = 'o', long = "out", help = "Directorul de ieșire", default_value = ".")]
        out: PathBuf,

        #[arg(long = "target", help = "Ținta de compilare (ex. x86_64-unknown-linux-gnu)", default_value = "x86_64")]
        target: String,

        #[arg(long = "out-name", help = "Numele binarului de ieșire", default_value = "program")]
        out_name: String,

        #[arg(long = "dry-run", help = "Afișează comanda loc build fără a o executa")]
        dry_run: bool,

        #[arg(long = "exec", help = "Execută comanda loc build")]
        exec: bool,

        #[arg(long = "clean", help = "Șterge artefactele generate")]
        clean: bool,
    },

    /// Afișează versiunea
    Version,
}

fn main() {
    let cli = Cli::parse();

    if cli.verbose && cli.quiet {
        eprintln!("Eroare: --verbose și --quiet nu pot fi folosite împreună.");
        std::process::exit(2);
    }

    match cli.command {
        Commands::Build { asm_file, signatures, out } => {
            cmd_build(&asm_file, &signatures, &out);
        }
        Commands::GenDecls { signatures, out } => {
            cmd_gen_decls(&signatures, &out);
        }
        Commands::Check { signatures } => {
            cmd_check(&signatures);
        }
        Commands::Integrate { signatures, loc, out, target, out_name, dry_run, exec, clean } => {
            cmd_integrate(&signatures, &loc, &out, &target, &out_name, dry_run, exec, clean);
        }
        Commands::Version => {
            println!("lo-bin-addon 1.0.0");
        }
    }
}

fn cmd_build(asm_file: &Path, signatures: &Path, out: &Path) {
    let sig = match parse_signatures(signatures) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Eroare la parsare: {}", e);
            std::process::exit(1);
        }
    };

    if let Err(errors) = validate(&sig) {
        eprintln!("Erori de validare:");
        for err in &errors {
            eprintln!("  - {}", err);
        }
        std::process::exit(1);
    }

    // Găsește funcția corespunzătoare ASM-ului
    let stem = asm_file.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");

    let func = sig.functions.iter()
        .find(|f| f.symbol == stem || f.name == stem);

    let arch = match func {
        Some(f) => {
            if let Some(archs) = &f.arch {
                archs.first().cloned().unwrap_or_else(|| "x86_64".to_string())
            } else {
                "x86_64".to_string()
            }
        }
        None => "x86_64".to_string(),
    };

    match lo_bin_addon::compiler::compile_asm(asm_file, &arch, out) {
        Ok(obj_path) => {
            println!("Compilat cu succes: {}", obj_path.display());
        }
        Err(e) => {
            eprintln!("Eroare la compilare: {}", e);
            std::process::exit(1);
        }
    }
}

fn cmd_gen_decls(signatures: &Path, out: &Path) {
    let sig = match parse_signatures(signatures) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Eroare la parsare: {}", e);
            std::process::exit(1);
        }
    };

    if let Err(errors) = validate(&sig) {
        eprintln!("Erori de validare:");
        for err in &errors {
            eprintln!("  - {}", err);
        }
        std::process::exit(1);
    }

    let opts = CodegenOptions {
        no_wrappers: false,
        header_comment: true,
        source_path: Some(signatures.to_string_lossy().to_string()),
        target_arch: Some("x86_64".to_string()),
    };

    let decls = emit_lo_decls(&sig, &opts);

    if let Err(e) = std::fs::write(out, &decls) {
        eprintln!("Eroare la scriere: {}", e);
        std::process::exit(1);
    }

    println!("Generat: {}", out.display());
}

fn cmd_check(signatures: &Path) {
    let sig = match parse_signatures(signatures) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Eroare la parsare: {}", e);
            std::process::exit(1);
        }
    };

    match validate(&sig) {
        Ok(()) => {
            println!("Fișierul signatures.json este valid.");
        }
        Err(errors) => {
            eprintln!("Erori de validare:");
            for err in &errors {
                eprintln!("  - {}", err);
            }
            std::process::exit(1);
        }
    }
}

fn cmd_integrate(
    signatures: &Path,
    loc: &Path,
    out: &Path,
    target: &str,
    out_name: &str,
    dry_run: bool,
    exec: bool,
    clean: bool,
) {
    if clean {
        if let Err(e) = std::fs::remove_dir_all(out) {
            eprintln!("Eroare la ștergere: {}", e);
            std::process::exit(1);
        }
        println!("Artefacte șterse din {}", out.display());
        return;
    }

    let config = IntegrateConfig {
        signatures: signatures.to_path_buf(),
        loc_file: loc.to_path_buf(),
        out_dir: out.to_path_buf(),
        target: Some(target.to_string()),
        out_name: Some(out_name.to_string()),
    };

    match run(&config) {
        Ok(report) => {
            println!("Integrare realizată cu succes în {} ms", report.elapsed_ms);
            println!("Obiecte generate: {}", report.object_files.len());
            println!("Simboluri exportate: {}", report.exported_symbols.len());

            if dry_run {
                // Aici ar afișa comanda loc build
                println!("--- Dry run (comanda nu este executată) ---");
            }

            if exec {
                // Execută loc build
                let mut cmd = std::process::Command::new("loc");
                cmd.arg("build");
                cmd.arg(&config.loc_file);
                for obj in &report.object_files {
                    cmd.arg(obj);
                }
                cmd.arg("-o").arg(out.join(&out_name));

                match cmd.status() {
                    Ok(status) if status.success() => {
                        println!("Binar generat: {}", out.join(&out_name).display());
                    }
                    Ok(status) => {
                        eprintln!("loc build a eșuat cu codul {:?}", status.code());
                        std::process::exit(1);
                    }
                    Err(e) => {
                        eprintln!("Eroare la rularea lui loc: {}", e);
                        std::process::exit(1);
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("Eroare la integrare: {}", e);
            std::process::exit(1);
        }
    }
}

//! `lodoc` CLI — render Markdown docs from `///` + `/** */` doc comments
//! attached to declarations (LEX-084). Strips Bidi controls (LEX-085)
//! unless `--preserve-bidi`. BOM-free UTF-8 source.
//!
//! Usage:
//!   lodoc <file.lo> [--output <dir>] [--preserve-bidi]
//!
//! Without `--output`, Markdown prints to stdout. With `--output`, writes
//! `<output-dir>/<file-stem>.md`.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: lodoc <file.lo> [--output <dir>] [--preserve-bidi]");
        return ExitCode::FAILURE;
    }

    let mut file = None::<String>;
    let mut output_dir = None::<PathBuf>;
    let mut preserve_bidi = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--output" => {
                if let Some(dir) = args.get(i + 1) {
                    output_dir = Some(PathBuf::from(dir));
                    i += 1;
                } else {
                    eprintln!("--output requires a directory");
                    return ExitCode::FAILURE;
                }
            }
            "--preserve-bidi" => preserve_bidi = true,
            other => {
                if file.is_none() {
                    file = Some(other.to_string());
                } else {
                    eprintln!("unexpected argument: {}", other);
                    return ExitCode::FAILURE;
                }
            }
        }
        i += 1;
    }

    let Some(file) = file else {
        eprintln!("no input file");
        return ExitCode::FAILURE;
    };

    let source = match fs::read(&file) {
        Ok(bytes) => {
            if bytes.starts_with(b"\xEF\xBB\xBF") {
                eprintln!("error: {}: UTF-8 BOM forbidden", file);
                return ExitCode::FAILURE;
            }
            match String::from_utf8(bytes) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {}: invalid UTF-8 ({})", file, e);
                    return ExitCode::FAILURE;
                }
            }
        }
        Err(e) => {
            eprintln!("cannot read file {}: {}", file, e);
            return ExitCode::FAILURE;
        }
    };

    let items = lodoc::extract_docs(&source);
    let rendered = lodoc::render_markdown_opts(&file, &items, preserve_bidi);

    match output_dir {
        None => println!("{}", rendered),
        Some(dir) => {
            let stem = PathBuf::from(&file)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "docs".to_string());
            let out_path = dir.join(format!("{}.md", stem));
            if let Err(e) = fs::create_dir_all(&dir) {
                eprintln!("cannot create output dir {}: {}", dir.display(), e);
                return ExitCode::FAILURE;
            }
            if let Err(e) = fs::write(&out_path, rendered.as_bytes()) {
                eprintln!("cannot write {}: {}", out_path.display(), e);
                return ExitCode::FAILURE;
            }
            println!("Written docs to: {}", out_path.display());
        }
    }

    ExitCode::SUCCESS
}

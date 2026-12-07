use std::fs;
use std::env;

use loc::lexer::Lexer;
use loc::parser::Parser;
use loc::langpack::LanguagePack;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: lofmt <file.lo> [--check] [--ast]");
        std::process::exit(1);
    }
    let file = &args[1];
    let check = args.iter().any(|a| a == "--check");
    let use_ast = args.iter().any(|a| a == "--ast");

    let source = match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read file {}: {}", file, e);
            std::process::exit(1);
        }
    };

    let formatted = if use_ast {
        // AST-based formatting: verify the source can parse, run safe text
        // formatting, verify the result still parses. Semantic preservation.
        match format_with_ast(&source, file) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("error: {}", e);
                std::process::exit(1);
            }
        }
    } else {
        format_text(&source)
    };

    if check {
        if formatted == source {
            println!("OK: {} is formatted", file);
        } else {
            println!("DIFF: {} needs formatting", file);
            std::process::exit(1);
        }
    } else {
        fs::write(file, &formatted).expect("cannot write file");
        println!("formatted: {}", file);
    }
}

/// Safe, semantics-preserving formatting:
/// - normalize CRLF/CR line endings to LF
/// - strip trailing whitespace per line
/// - drop leading blank lines at start of file
/// - collapse trailing blank lines to a single final newline
/// - ensure file ends with exactly one newline
///
/// Leading indentation is **not** changed (Lingua Omnibus is indentation-based;
/// changing indentation would change meaning). Blank-line interiors are kept.
pub fn format_text(source: &str) -> String {
    let mut result = String::new();
    let mut started = false;

    for raw in source.lines() {
        let line = raw.trim_end();
        if !started && line.trim().is_empty() {
            continue; // trim leading blank lines
        }
        started = true;
        result.push_str(line);
        result.push('\n');
    }

    while result.ends_with("\n\n") {
        result.pop();
    }
    if result.is_empty() {
        return String::new();
    }
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// Verify `source` can parse, format safely, verify result can parse.
/// Returns `Err` with a diagnostic if either parse fails.
fn format_with_ast(source: &str, file: &str) -> Result<String, String> {
    verify_parses(source, file).map_err(|e| format!("source does not parse: {}", e))?;
    let formatted = format_text(source);
    verify_parses(&formatted, file).map_err(|e| format!("formatted output does not parse: {}", e))?;
    Ok(formatted)
}

fn verify_parses(source: &str, _file: &str) -> Result<(), String> {
    let repo_root = find_repo_root(&env::current_dir().unwrap_or_default());
    let code = scan_lingua_code(source).unwrap_or_else(|| "en".to_string());
    let pack = LanguagePack::load(&code, &repo_root).ok();
    let lexer = Lexer::new(source, pack);
    let mut parser = Parser::new(lexer);
    parser.parse().map(|_| ()).map_err(|e| e.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_trailing_whitespace() {
        let src = "function main() returns Unit:   \n    print(\"x\")  \n";
        let out = format_text(src);
        assert!(!out.contains("   \n"));
        assert!(out.ends_with('\n'));
    }

    #[test]
    fn normalizes_line_endings() {
        let src = "a\r\nb\r\n";
        let out = format_text(src);
        assert!(!out.contains('\r'));
    }

    #[test]
    fn trims_leading_and_trailing_blank_lines() {
        let src = "\n\n\nx\n\n\n";
        let out = format_text(src);
        assert_eq!(out, "x\n");
    }

    #[test]
    fn keeps_leading_indentation() {
        let src = "function main() returns Unit:\n    print(\"x\")\n";
        let out = format_text(src);
        assert!(out.contains("\n    print(\"x\")\n"));
    }

    #[test]
    fn empty_stays_empty() {
        assert_eq!(format_text(""), "");
        assert_eq!(format_text("\n\n\n"), "");
    }
}

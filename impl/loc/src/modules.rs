//! Import resolution: merge imported modules into the entry file.
//!
//! `import std.io` loads `stdlib/io/io.lo`; `import pons` loads every `.lo`
//! file under `packages/pons/src` (or `vendor/pons/src`); any other path is
//! looked up next to the importing file. Imports stay markers when nothing is
//! found (the language still type-checks single-file programs).
//!
//! Merging is name-based: an identical re-export is kept once, and two
//! different definitions with the same top-level name are an error
//! (`G0005_ambiguous_import`).
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::ast::*;
use crate::error::{LocError, LocResult};
use crate::langpack::LanguagePack;
use crate::lexer::Lexer;
use crate::macros;
use crate::parser::Parser;

/// Resolve every import of `file`, recursively, and return one merged file.
pub fn resolve_imports(file: File, repo_root: &Path, entry_dir: &Path) -> LocResult<File> {
    let mut merged = File {
        lingua: file.lingua.clone(),
        items: Vec::new(),
    };
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut loaded: HashSet<PathBuf> = HashSet::new();
    for item in file.items {
        match item {
            Item::Import(import) => {
                for path in resolve_module(&import.path, repo_root, entry_dir) {
                    merge_module(&path, repo_root, &mut merged, &mut seen, &mut loaded)?;
                }
            }
            other => merge_item(other, &mut merged, &mut seen)?,
        }
    }
    Ok(merged)
}

fn merge_module(
    path: &Path,
    repo_root: &Path,
    merged: &mut File,
    seen: &mut HashMap<String, String>,
    loaded: &mut HashSet<PathBuf>,
) -> LocResult<()> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !loaded.insert(canonical) {
        return Ok(()); // already imported (also breaks cycles)
    }
    let module = parse_file(path, repo_root)?;
    let entry_dir = path.parent().unwrap_or(Path::new("."));
    let module = resolve_imports(module, repo_root, entry_dir)?;
    for item in module.items {
        merge_item(item, merged, seen)?;
    }
    Ok(())
}

fn merge_item(
    item: Item,
    merged: &mut File,
    seen: &mut HashMap<String, String>,
) -> LocResult<()> {
    if let Some(name) = item_name(&item) {
        let debug = format!("{:?}", item);
        if let Some(existing) = seen.get(&name) {
            if existing == &debug {
                return Ok(()); // identical re-export: keep one
            }
            return Err(LocError::AmbiguousImport { name });
        }
        seen.insert(name, debug);
    }
    merged.items.push(item);
    Ok(())
}

fn item_name(item: &Item) -> Option<String> {
    match item {
        Item::FunctionDecl(f) => Some(f.name.clone()),
        Item::StructDecl(s) => Some(s.name.clone()),
        Item::EnumDecl(e) => Some(e.name.clone()),
        Item::ConstDecl(c) => Some(c.name.clone()),
        Item::VarDecl(v) => Some(v.name.clone()),
        Item::InterfaceDecl(i) => Some(i.name.clone()),
        Item::MacroDecl(m) => Some(m.name.clone()),
        // Two impl blocks for the same target/interface are duplicates only
        // when their full content matches.
        Item::ImplDecl(im) => Some(format!("impl:{}:{:?}", im.target, im.interface)),
        Item::Import(_) => None,
    }
}

fn resolve_module(path: &str, repo_root: &Path, entry_dir: &Path) -> Vec<PathBuf> {
    let segments: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return Vec::new();
    }
    // std.<name> -> stdlib/<name>/<name>.lo
    if segments[0] == "std" && segments.len() >= 2 {
        let name = segments[1];
        let candidate = repo_root
            .join("stdlib")
            .join(name)
            .join(format!("{}.lo", name));
        if candidate.exists() {
            return vec![candidate];
        }
    }
    // <package> -> packages/<package>/src/**/*.lo (or vendor/)
    let package = segments[0];
    for base in [repo_root.join("packages"), repo_root.join("vendor")] {
        let src = base.join(package).join("src");
        if src.is_dir() {
            return lo_files(&src);
        }
    }
    // Relative to the importing file: a/b.lo, a/b/b.lo or b.lo
    let mut candidate = entry_dir.to_path_buf();
    for segment in &segments {
        candidate.push(segment);
    }
    let with_extension = candidate.with_extension("lo");
    if with_extension.exists() {
        return vec![with_extension];
    }
    if let Some(last) = segments.last() {
        let as_directory = candidate.join(format!("{}.lo", last));
        if as_directory.exists() {
            return vec![as_directory];
        }
    }
    Vec::new()
}

fn lo_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_lo_files(dir, &mut files);
    files.sort();
    files
}

fn collect_lo_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lo_files(&path, out);
        } else if path.extension().map_or(false, |e| e == "lo") {
            out.push(path);
        }
    }
}

fn parse_file(path: &Path, repo_root: &Path) -> LocResult<File> {
    let source = std::fs::read_to_string(path)
        .map_err(|error| LocError::IoError(format!("cannot read {:?}: {}", path, error)))?;
    let code = directive_code(&source).unwrap_or_else(|| "en".to_string());
    let pack = LanguagePack::load(&code, repo_root)?;
    let lexer = Lexer::new(&source, Some(pack));
    let parser = Parser::new(lexer);
    macros::expand_macros(&parser.parse()?)
}

/// The language code from a leading `#lingua:` directive, if present.
fn directive_code(source: &str) -> Option<String> {
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#lingua:") {
            return Some(
                trimmed
                    .trim_start_matches("#lingua:")
                    .trim()
                    .to_lowercase(),
            );
        }
        if !trimmed.is_empty()
            && !trimmed.starts_with("//")
            && !trimmed.starts_with("#!")
            && !trimmed.starts_with('#')
        {
            break;
        }
    }
    None
}

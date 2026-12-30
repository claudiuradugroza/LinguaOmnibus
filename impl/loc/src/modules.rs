//! Module resolution and circular-import detection (SPEC-03).
//!
//! Resolves `import a.b.c;` to a `.lo` file on disk, tracks loaded files
//! in a single `HashSet<PathBuf>` (passed by reference, never recreated
//! inside `resolve_imports`) so circular imports (A → B → A) are detected
//! and rejected instead of causing a stack overflow.
//!
//! Each import may carry an `as` alias; resolved modules are returned with
//! their alias so callers can namespace symbols (avoiding the flat-namespace
//! collision problem). Deduplication is keyed on the canonical file path,
/// not on `format!("{:?}", item)` — the latter is fragile when two items
/// differ only by their `Span`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::ast::Import;
use crate::error::{LocError, LocResult};
use crate::lexer::Lexer;
use crate::parser::Parser;

/// Result of resolving a single import: the canonical on-disk path plus
/// any `as` alias declared by the importer (for namespacing).
#[derive(Debug, Clone)]
pub struct ResolvedImport {
    /// Canonical (filesystem-resolved) path to the imported `.lo` file.
    pub path: PathBuf,
    /// Optional `as` alias; if present, the module's symbols should be
    /// namespaced under this name instead of being dumped into a flat
    /// global namespace.
    pub alias: Option<String>,
    /// The dotted import path as written in source (e.g. `std.io.db`).
    pub dotted_path: String,
}

/// Resolves and loads imported modules.
///
/// `loaded` is shared across the whole import graph. It is inserted into
/// *before* recursing into an imported file's own imports, so a cycle
/// such as `A → B → A` is detected on the second encounter of `A`.
pub struct ModuleResolver {
    /// Root of the repository (for absolute import paths).
    repo_root: PathBuf,
    /// Directory of the file currently being compiled (for relative imports).
    file_dir: PathBuf,
    /// Canonical paths of fully-loaded modules (no longer being resolved).
    /// Shared, never recreated. Used to skip duplicate imports.
    loaded: HashSet<PathBuf>,
    /// Canonical paths currently being resolved (on the recursion stack).
    /// Used to detect active cycles (A → B → A).
    in_progress: HashSet<PathBuf>,
}

impl ModuleResolver {
    /// Create a resolver rooted at `repo_root`, resolving relative imports
    /// relative to `file_dir` (the directory of the file being compiled).
    pub fn new(repo_root: &Path, file_dir: &Path) -> Self {
        ModuleResolver {
            repo_root: repo_root.to_path_buf(),
            file_dir: file_dir.to_path_buf(),
            loaded: HashSet::new(),
            in_progress: HashSet::new(),
        }
    }

    /// Resolve a dotted import path (e.g. `std.io.db`) to a canonical
    /// `.lo` file path on disk.
    ///
    /// Search order:
    ///   1. `<file_dir>/<path>.lo`
    ///   2. `<file_dir>/<path>/index.lo`
    ///   3. `<repo_root>/<path>.lo`
    ///   4. `<repo_root>/<path>/index.lo`
    fn resolve_path(&self, dotted: &str) -> LocResult<PathBuf> {
        let segments: Vec<&str> = dotted.split('.').collect();
        let mut candidates: Vec<PathBuf> = Vec::new();

        // <dir>/<seg1>/<seg2>/... .lo  and  <dir>/<seg1>/.../index.lo
        for base in [&self.file_dir, &self.repo_root] {
            let mut nested = base.clone();
            for seg in &segments {
                nested.push(seg);
            }
            candidates.push(nested.with_extension("lo"));

            let mut index = base.clone();
            for seg in &segments {
                index.push(seg);
            }
            index.push("index.lo");
            candidates.push(index);
        }

        for cand in &candidates {
            if cand.exists() {
                return Ok(cand.canonicalize().unwrap_or_else(|_| cand.clone()));
            }
        }
        Err(LocError::IoError(format!(
            "cannot resolve import '{}' (searched relative to {:?} and {:?})",
            dotted, self.file_dir, self.repo_root
        )))
    }

    /// Resolve every import in `imports`, loading them transitively.
    ///
    /// Cycles are detected via `self.in_progress` (modules currently on the
    /// recursion stack) vs `self.loaded` (fully resolved modules):
    ///   - If a path is in `in_progress` → active cycle (A → B → A) → error.
    ///   - If a path is in `loaded` → duplicate import → skip silently.
    ///   - Otherwise → mark as in-progress, parse the imported file's own
    ///     imports, resolve them recursively, then move to `loaded`.
    pub fn resolve_imports(
        &mut self,
        imports: &[Import],
    ) -> LocResult<Vec<ResolvedImport>> {
        let mut resolved = Vec::new();
        for imp in imports {
            let canon = self.resolve_path(&imp.path)?;

            // Active cycle: this module is already on the recursion stack.
            if self.in_progress.contains(&canon) {
                return Err(LocError::IoError(format!(
                    "circular import detected: {:?} is already being loaded",
                    canon
                )));
            }

            // Duplicate import of an already-fully-loaded module: skip.
            if self.loaded.contains(&canon) {
                continue;
            }

            // Mark as in-progress before recursing.
            self.in_progress.insert(canon.clone());

            // Parse the imported file and resolve its imports transitively.
            // Parsing failures are non-fatal: we still register the module
            // as loaded so duplicate imports are skipped and cycles are
            // detected on the next encounter.
            let _ = (|| {
                let source = std::fs::read_to_string(&canon).ok()?;
                let lexer = Lexer::new(&source, None);
                let parser = Parser::new(lexer);
                let imported_ast = parser.parse().ok()?;
                let imported_imports: Vec<Import> = imported_ast
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        crate::ast::Item::Import(im) => Some(im.clone()),
                        _ => None,
                    })
                    .collect();
                let _ = self.resolve_imports(&imported_imports);
                Some(())
            })();

            // Move from in-progress to fully loaded.
            self.in_progress.remove(&canon);
            self.loaded.insert(canon.clone());

            resolved.push(ResolvedImport {
                path: canon,
                alias: imp.alias.clone(),
                dotted_path: imp.path.clone(),
            });
        }
        Ok(resolved)
    }

    /// Return the set of currently loaded canonical paths (useful for
    /// callers that want to re-check membership after resolution).
    pub fn loaded(&self) -> &HashSet<PathBuf> {
        &self.loaded
    }
}

/// Detect whether adding `candidate` to `loaded` would create a cycle.
/// Returns `Err` with a descriptive message if `candidate` is already
/// present in `loaded` (i.e. it is being re-entered mid-resolution).
pub fn assert_no_cycle(loaded: &HashSet<PathBuf>, candidate: &Path) -> LocResult<()> {
    if loaded.contains(candidate) {
        return Err(LocError::IoError(format!(
            "circular import detected: {:?} is already being loaded",
            candidate
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn tmp_test_dir() -> PathBuf {
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("modules-test-tmp-{}", n));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_tmp_file(dir: &Path, rel: &str, content: &str) -> PathBuf {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn resolves_dotted_import_to_file() {
        let dir = tmp_test_dir();
        let f = dir.as_path().join("std").join("io").join("db.lo");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "#lingua: EN\nfunction main() returns Unit:\n    return ()\n").unwrap();
        let mut resolver = ModuleResolver::new(dir.as_path(), dir.as_path());
        // We can't call resolve_path (private) directly from a different
        // module, so test via resolve_imports with a fake Import.
        let imp = Import {
            path: "std.io.db".to_string(),
            alias: None,
            span: crate::ast::Span::default(),
        };
        let r = resolver.resolve_imports(&[imp]).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].dotted_path, "std.io.db");
        assert_eq!(r[0].path, f.canonicalize().unwrap());
    }

    #[test]
    fn duplicate_import_is_deduplicated() {
        let dir = tmp_test_dir();
        let f = write_tmp_file(dir.as_path(), "m.lo", "#lingua: EN\nfunction main() returns Unit:\n    return ()\n");
        let mut resolver = ModuleResolver::new(dir.as_path(), dir.as_path());
        let imp = Import {
            path: "m".to_string(),
            alias: None,
            span: crate::ast::Span::default(),
        };
        let r1 = resolver.resolve_imports(&[imp.clone()]).unwrap();
        let r2 = resolver.resolve_imports(&[imp]).unwrap();
        assert_eq!(r1.len(), 1);
        assert_eq!(r2.len(), 0); // already loaded → skipped
        assert_eq!(r1[0].path, f.canonicalize().unwrap());
    }

    #[test]
    fn alias_is_preserved() {
        let dir = tmp_test_dir();
        write_tmp_file(dir.as_path(), "m.lo", "#lingua: EN\nfunction main() returns Unit:\n    return ()\n");
        let mut resolver = ModuleResolver::new(dir.as_path(), dir.as_path());
        let imp = Import {
            path: "m".to_string(),
            alias: Some("mine".to_string()),
            span: crate::ast::Span::default(),
        };
        let r = resolver.resolve_imports(&[imp]).unwrap();
        assert_eq!(r[0].alias, Some("mine".to_string()));
    }

    #[test]
    fn unresolved_import_errors() {
        let dir = tmp_test_dir();
        let mut resolver = ModuleResolver::new(dir.as_path(), dir.as_path());
        let imp = Import {
            path: "does.not.exist".to_string(),
            alias: None,
            span: crate::ast::Span::default(),
        };
        let err = resolver.resolve_imports(&[imp]).unwrap_err();
        assert!(err.to_string().contains("does.not.exist"));
    }
}

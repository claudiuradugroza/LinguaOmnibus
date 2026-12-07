//! `lodoc` — documentation generator for Lingua Omnibus.
//!
//! Scans `///` line doc-comments and `/** */` block doc-comments (LEX-084)
//! attached to the next non-comment declaration, renders Markdown.
//! Bidi control characters are stripped (LEX-085) unless `preserve_bidi`.
//!
//! Recognized declarations (multi-language keywords where practical):
//! - `function`, `pub function`, `async function`, `extern function`
//! - `funcție`, `funcția`, `fonction`, `async fonction` (RO/FR best effort)
//! - `struct`, `structură`, `structure`, `enum`, `enumerare`, `énumération`
//! - `interface`, `impl`, `const`, `var`
//!
//! Output: single Markdown document. `render_markdown`. Source must be
//! BOM-free UTF-8. No network.

use std::fmt::Write as _;

/// What kind of declaration a doc comment attaches to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocKind {
    Function,
    Struct,
    Enum,
    Interface,
    Impl,
    Const,
    Var,
    Other,
}

impl DocKind {
    pub fn title(&self) -> &'static str {
        match self {
            DocKind::Function => "Functions",
            DocKind::Struct => "Structs",
            DocKind::Enum => "Enums",
            DocKind::Interface => "Interfaces",
            DocKind::Impl => "Impls",
            DocKind::Const => "Constants",
            DocKind::Var => "Variables",
            DocKind::Other => "Other",
        }
    }
}

/// A documented declaration.
#[derive(Debug, Clone)]
pub struct DocItem {
    pub kind: DocKind,
    /// Best-effort declared name.
    pub name: String,
    /// Full single-line signature header (trimmed, trailing `:` removed).
    pub signature: String,
    /// Doc comment body (leading `///`/`/**` markers + `*` stripped).
    pub doc: String,
}

const BIDI_CONTROLS: [char; 11] = [
    '\u{200E}', // LRM
    '\u{200F}', // RLM
    '\u{202A}', // LRE
    '\u{202B}', // RLE
    '\u{202C}', // PDF
    '\u{202D}', // LRO
    '\u{202E}', // RLO
    '\u{2066}', // LRI
    '\u{2067}', // RLI
    '\u{2068}', // FSI
    '\u{2069}', // PDI
];

/// Strip Bidi controls per LEX-085. `preserve` keeps them.
pub fn sanitize_doc(text: &str, preserve_bidi: bool) -> String {
    if preserve_bidi {
        return text.to_string();
    }
    text.chars().filter(|c| !BIDI_CONTROLS.contains(c)).collect()
}

fn is_doc_line(trimmed: &str) -> bool {
    trimmed.starts_with("///")
}

fn is_blank(trimmed: &str) -> bool {
    trimmed.is_empty()
}

fn is_regular_comment(trimmed: &str) -> bool {
    trimmed.starts_with("//") && !trimmed.starts_with("///")
}

/// Strip `///` marker + one optional leading space.
fn strip_line_doc(trimmed: &str) -> String {
    let rest = trimmed.trim_start_matches("///");
    rest.strip_prefix(' ').unwrap_or(rest).to_string()
}

fn declaration_kind(trimmed: &str) -> Option<DocKind> {
    // Strip leading `pub`.
    let t = trimmed.strip_prefix("pub ").unwrap_or(trimmed).trim_start();
    // Strip leading `async`.
    let t = t.strip_prefix("async ").unwrap_or(t).trim_start();
    let first = t.split_whitespace().next().unwrap_or("");
    let second = t.split_whitespace().nth(1).unwrap_or("");

    let fn_keywords = ["function", "funcție", "funcția", "fonction", "funkcja"];
    let struct_keywords = ["struct", "structură", "structure", "structura"];
    let enum_keywords = ["enum", "enumerare", "énumération", "enumeration"];
    let interface_keywords = ["interface", "interfață", "interface"];

    if fn_keywords.contains(&first) || (first == "extern" && fn_keywords.contains(&second)) {
        return Some(DocKind::Function);
    }
    // `extern function name` etc.
    if first == "extern" && fn_keywords.iter().any(|k| t.contains(k)) {
        return Some(DocKind::Function);
    }
    if struct_keywords.contains(&first) {
        return Some(DocKind::Struct);
    }
    if enum_keywords.contains(&first) {
        return Some(DocKind::Enum);
    }
    if interface_keywords.contains(&first) {
        return Some(DocKind::Interface);
    }
    if first == "impl" {
        return Some(DocKind::Impl);
    }
    if first == "const" || first == "constant" || first == "constantă" {
        return Some(DocKind::Const);
    }
    if first == "var" || first == "variabilă" {
        return Some(DocKind::Var);
    }
    Some(DocKind::Other).filter(|_| false)   // no match
}

fn extract_name(trimmed: &str, kind: &DocKind) -> String {
    let t = trimmed.strip_prefix("pub ").unwrap_or(trimmed).trim_start();
    let t = t.strip_prefix("async ").unwrap_or(t).trim_start();
    let t = t.strip_prefix("extern ").unwrap_or(t).trim_start();

    // Remove leading keyword.
    let rest = match kind {
        DocKind::Function => {
            let mut r = t;
            for kw in ["function", "funcție", "funcția", "fonction", "funkcja"] {
                if let Some(stripped) = r.strip_prefix(kw) {
                    r = stripped.trim_start();
                    break;
                }
            }
            r
        }
        DocKind::Struct => {
            let mut r = t;
            for kw in ["struct", "structură", "structure", "structura"] {
                if let Some(stripped) = r.strip_prefix(kw) {
                    r = stripped.trim_start();
                    break;
                }
            }
            r
        }
        DocKind::Enum => {
            let mut r = t;
            for kw in ["enum", "enumerare", "énumération", "enumeration"] {
                if let Some(stripped) = r.strip_prefix(kw) {
                    r = stripped.trim_start();
                    break;
                }
            }
            r
        }
        DocKind::Interface => {
            let mut r = t;
            for kw in ["interface", "interfață"] {
                if let Some(stripped) = r.strip_prefix(kw) {
                    r = stripped.trim_start();
                    break;
                }
            }
            r
        }
        DocKind::Impl => t.strip_prefix("impl").unwrap_or(t).trim_start(),
        DocKind::Const => {
            let mut r = t;
            for kw in ["const", "constant", "constantă"] {
                if let Some(stripped) = r.strip_prefix(kw) {
                    r = stripped.trim_start();
                    break;
                }
            }
            r
        }
        DocKind::Var => {
            let mut r = t;
            for kw in ["var", "variabilă"] {
                if let Some(stripped) = r.strip_prefix(kw) {
                    r = stripped.trim_start();
                    break;
                }
            }
            r
        }
        DocKind::Other => t,
    };

    // Name is up to first of `(`, `:`, `{`, `<`, ` `, end.
    let mut name = String::new();
    for c in rest.chars() {
        if c == '(' || c == ':' || c == '{' || c == '<' || c.is_whitespace() {
            break;
        }
        name.push(c);
    }
    name
}

fn one_line_signature(trimmed: &str) -> String {
    let mut sig = trimmed.trim().to_string();
    // Strip trailing colon that opens a block.
    if sig.ends_with(':') {
        sig.pop();
    }
    sig
}

/// Extract documented declarations from LO source.
pub fn extract_docs(source: &str) -> Vec<DocItem> {
    let mut items = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();

        // ── `///` line docs ────────────────────────────────────────────
        if is_doc_line(trimmed) {
            let mut doc_lines: Vec<String> = Vec::new();
            while i < lines.len() && is_doc_line(lines[i].trim()) {
                doc_lines.push(strip_line_doc(lines[i].trim()));
                i += 1;
            }
            // Attach to next non-blank, non-comment line.
            let mut k = i;
            while k < lines.len() {
                let t = lines[k].trim();
                if is_blank(t) || is_regular_comment(t) {
                    k += 1;
                    continue;
                }
                break;
            }
            if k < lines.len() {
                let decl = lines[k].trim();
                if let Some(kind) = declaration_kind(decl) {
                    let name = extract_name(decl, &kind);
                    items.push(DocItem {
                        kind,
                        name,
                        signature: one_line_signature(decl),
                        doc: doc_lines.join("\n"),
                    });
                }
            }
            i = k;   // continue scanning from declaration
            continue;
        }

        // ── `/** */` block docs ────────────────────────────────────────
        if trimmed.starts_with("/**") {
            let mut doc_content: Vec<String> = Vec::new();
            // Single-line `/** ... */`.
            if let Some(end) = trimmed[3..].find("*/") {
                let inner = &trimmed[3..3 + end];
                doc_content.push(inner.trim().to_string());
                i += 1;
            } else {
                // First line may have content after `/**`.
                let first_rest = trimmed[3..].trim();
                if !first_rest.is_empty() {
                    doc_content.push(first_rest.to_string());
                }
                i += 1;
                while i < lines.len() {
                    let raw = lines[i];
                    if let Some(end) = raw.find("*/") {
                        let before = &raw[..end];
                        let cleaned = strip_star(before);
                        if !cleaned.trim().is_empty() {
                            doc_content.push(cleaned);
                        }
                        i += 1;
                        break;
                    }
                    doc_content.push(strip_star(raw));
                    i += 1;
                }
            }
            // Attach to next non-blank, non-comment line.
            let mut k = i;
            while k < lines.len() {
                let t = lines[k].trim();
                if is_blank(t) || is_regular_comment(t) || t.starts_with("///") {
                    k += 1;
                    continue;
                }
                break;
            }
            if k < lines.len() {
                let decl = lines[k].trim();
                if let Some(kind) = declaration_kind(decl) {
                    let name = extract_name(decl, &kind);
                    items.push(DocItem {
                        kind,
                        name,
                        signature: one_line_signature(decl),
                        doc: doc_content.join("\n").trim_end().to_string(),
                    });
                }
            }
            i = k;
            continue;
        }

        i += 1;
    }

    items
}

fn strip_star(line: &str) -> String {
    let trimmed_start = line.trim_start();
    let rest = trimmed_start.strip_prefix('*').unwrap_or(trimmed_start);
    let rest = rest.strip_prefix(' ').unwrap_or(rest);
    rest.trim_end().to_string()
}

/// Render extracted items as Markdown.
pub fn render_markdown(file: &str, items: &[DocItem]) -> String {
    render_markdown_opts(file, items, false)
}

pub fn render_markdown_opts(file: &str, items: &[DocItem], preserve_bidi: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Documentation for {}", file);
    let _ = writeln!(out);

    if items.is_empty() {
        let _ = writeln!(out, "No documented declarations found.");
        return out;
    }

    // Group by kind, preserving encounter order within kind.
    let kinds = [
        DocKind::Function,
        DocKind::Struct,
        DocKind::Enum,
        DocKind::Interface,
        DocKind::Impl,
        DocKind::Const,
        DocKind::Var,
        DocKind::Other,
    ];

    for kind in kinds {
        let group: Vec<&DocItem> = items.iter().filter(|i| i.kind == kind).collect();
        if group.is_empty() {
            continue;
        }
        let _ = writeln!(out, "## {}", kind.title());
        let _ = writeln!(out);
        for item in group {
            let title = if item.name.is_empty() {
                item.signature.clone()
            } else {
                item.name.clone()
            };
            let _ = writeln!(out, "### `{}`", title);
            let _ = writeln!(out);
            let _ = writeln!(out, "```lo");
            let _ = writeln!(out, "{}", sanitize_doc(&item.signature, preserve_bidi));
            let _ = writeln!(out, "```");
            let _ = writeln!(out);
            let body = sanitize_doc(&item.doc, preserve_bidi);
            if !body.trim().is_empty() {
                let _ = writeln!(out, "{}", body.trim_end());
                let _ = writeln!(out);
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_docs_attach_to_function() {
        let src = "#lingua: EN\n/// Add two numbers.\n/// More detail.\nfunction add(a: int32, b: int32) returns int32:\n    return a + b\n";
        let items = extract_docs(src);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, DocKind::Function);
        assert_eq!(items[0].name, "add");
        assert!(items[0].doc.contains("Add two numbers."));
        assert!(items[0].doc.contains("More detail."));
        assert!(items[0].signature.contains("function add("));
    }

    #[test]
    fn pub_async_and_struct_enum() {
        let src = "/// s\npub struct Foo:\n    x: int32\n/// e\nenum Bar:\n    A\n/// a\nasync function fetch() returns Unit:\n    return Unit\n";
        let items = extract_docs(src);
        let kinds: Vec<DocKind> = items.iter().map(|i| i.kind.clone()).collect();
        assert!(kinds.contains(&DocKind::Struct));
        assert!(kinds.contains(&DocKind::Enum));
        assert!(kinds.contains(&DocKind::Function));
    }

    #[test]
    fn block_docs_attach() {
        let src = "/** Block doc.\n * Line two.\n */\nfunction main() returns Unit:\n    return Unit\n";
        let items = extract_docs(src);
        assert_eq!(items.len(), 1);
        assert!(items[0].doc.contains("Block doc."));
        assert!(items[0].doc.contains("Line two."));
    }

    #[test]
    fn blank_and_regular_comment_lines_between_doc_and_decl() {
        let src = "/// doc\n\n// note\nfunction x() returns Unit:\n    return Unit\n";
        let items = extract_docs(src);
        assert_eq!(items.len(), 1);
        assert!(items[0].doc.contains("doc"));
    }

    #[test]
    fn bidi_strip_and_preserve() {
        let src = "/// \u{202E}evil\nfunction x() returns Unit:\n    return Unit\n";
        let items = extract_docs(src);
        let md_plain = render_markdown("x.lo", &items);
        let md_keep = render_markdown_opts("x.lo", &items, true);
        assert!(!md_plain.contains('\u{202E}'));
        assert!(md_keep.contains('\u{202E}'));
    }

    #[test]
    fn no_docs_message() {
        let out = render_markdown("x.lo", &[]);
        assert!(out.contains("No documented declarations found."));
    }

    #[test]
    fn ro_keywords() {
        let src = "/// adaugă\nfuncție adauga(a: int32) returnează int32:\n    returnează a\n";
        let items = extract_docs(src);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, DocKind::Function);
        assert_eq!(items[0].name, "adauga");
    }
}

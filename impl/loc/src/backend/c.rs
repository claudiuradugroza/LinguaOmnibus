//! C backend for Lingua Omnibus.
//!
//! Transpiles LIR to portable C99. This is the Phase 1 backend (see
//! RFC-0003). It is intentionally simple: no optimization, no
//! register allocation, no SSA — gcc/clang handles all of that.
//!
//! The generated C is designed to be:
//! - Readable (preserves LIR names, adds comments)
//! - Bootstrappable (compiles with TCC + gcc)
//! - Reproducible (byte-identical given identical LIR)

use crate::backend::{Backend, BackendError};
use crate::backend::temp::TempDir;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::process::Command;

/// Extended std.string kernels shared with the LLVM backend; the LLVM backend
/// compiles and links the same C file next to its IR.
pub const STRING_KERNELS_C: &str = include_str!("../../../../stdlib/string/string_kernels.c");
/// option<T>/result<T, E> runtime: shared C source (lo_box), linked by both
/// the C and LLVM backends.
pub const OPTION_RUNTIME_C: &str = include_str!("../../../../stdlib/core/option_kernels.c");
/// Monotonic clock kernels for `std.profile`; also linked by the LLVM and
/// x86_64 backends.
pub const PROFILE_KERNELS_C: &str = include_str!("../../../../stdlib/profile/profile_kernels.c");

/// Conservative mark-and-sweep GC emitted into every C program (mirrors
/// `impl/runtime`). Allocations go through `lo_alloc`; generated functions
/// register their locals as roots with `lo_gc_root_add`. Also used by the
/// LLVM backend.
pub const GC_RUNTIME_C: &str = include_str!("../../../../stdlib/core/gc_kernels.c");

/// Embedded string kernels for `std.string`. Returned strings are freshly
/// allocated (never freed in spec-0.1; process-lifetime allocations).
const STRING_RUNTIME_C: &str = r#"
static int32_t lo_str_len(const char* s) {
    if (!s) return 0;
    int32_t n = 0;
    const unsigned char* p = (const unsigned char*)s;
    while (*p) {
        if (*p < 0x80) p += 1;
        else if ((*p >> 5) == 0x6) p += 2;
        else if ((*p >> 4) == 0xE) p += 3;
        else if ((*p >> 3) == 0x1E) p += 4;
        else p += 1;  /* invalid byte counts as one */
        n++;
    }
    return n;
}

static char* lo_str_concat(const char* a, const char* b) {
    if (!a) a = "";
    if (!b) b = "";
    size_t la = strlen(a);
    size_t lb = strlen(b);
    char* out = (char*)malloc(la + lb + 1);
    if (!out) return (char*)a;
    memcpy(out, a, la);
    memcpy(out + la, b, lb + 1);
    return out;
}

static char* lo_char_to_str(int32_t cp) {
    char* out = (char*)malloc(5);
    int n = 0;
    if (!out) return (char*)"";
    if (cp < 0x80) { out[n++] = (char)cp; }
    else if (cp < 0x800) { out[n++] = (char)(0xC0 | (cp >> 6)); out[n++] = (char)(0x80 | (cp & 0x3F)); }
    else if (cp < 0x10000) { out[n++] = (char)(0xE0 | (cp >> 12)); out[n++] = (char)(0x80 | ((cp >> 6) & 0x3F)); out[n++] = (char)(0x80 | (cp & 0x3F)); }
    else { out[n++] = (char)(0xF0 | (cp >> 18)); out[n++] = (char)(0x80 | ((cp >> 12) & 0x3F)); out[n++] = (char)(0x80 | ((cp >> 6) & 0x3F)); out[n++] = (char)(0x80 | (cp & 0x3F)); }
    out[n] = '\0';
    return out;
}

/* i-th Unicode code point of a UTF-8 string: lo_str_char_at is provided by
   the shared std.string kernels (stdlib/string/string_kernels.c). */

static int lo_str_contains(const char* s, const char* sub) {
    if (!s || !sub) return 0;
    return strstr(s, sub) != NULL ? 1 : 0;
}

static char* lo_str_to_upper(const char* s) {
    if (!s) return (char*)"";
    size_t n = strlen(s);
    char* out = (char*)malloc(n + 1);
    if (!out) return (char*)s;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c >= 'a' && c <= 'z') c = (unsigned char)(c - 'a' + 'A');
        out[i] = (char)c;
    }
    out[n] = '\0';
    return out;
}

static char* lo_str_to_lower(const char* s) {
    if (!s) return (char*)"";
    size_t n = strlen(s);
    char* out = (char*)malloc(n + 1);
    if (!out) return (char*)s;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c >= 'A' && c <= 'Z') c = (unsigned char)(c - 'A' + 'a');
        out[i] = (char)c;
    }
    out[n] = '\0';
    return out;
}
"#;

pub struct CBackend;

/// Embedded in-memory keyed-table database for `std.db`. Spec-0.1 subset:
/// string values keyed by (table, key); no schema, WHERE, persistence, or
/// full ACID. Allocations returned/owned are process-lifetime (not freed).
const DB_RUNTIME_C: &str = r#"
#define LO_DB_MAX 1024
#define LO_DB_TABLES_MAX 128

static char* lo_db_tables[LO_DB_TABLES_MAX];
static int lo_db_table_len = 0;
static char* lo_db_tbl[LO_DB_MAX];
static char* lo_db_key[LO_DB_MAX];
static char* lo_db_val[LO_DB_MAX];
static int lo_db_row_len = 0;

static char* lo_db_dup(const char* s) {
    size_t n;
    char* out;
    if (!s) s = "";
    n = strlen(s);
    out = (char*)malloc(n + 1);
    if (!out) return (char*)s;
    memcpy(out, s, n + 1);
    return out;
}

static int lo_db_table_exists(const char* name) {
    int i;
    if (!name) return 0;
    for (i = 0; i < lo_db_table_len; i++) {
        if (strcmp(lo_db_tables[i], name) == 0) return 1;
    }
    return 0;
}

static int lo_db_create_table(const char* name) {
    if (!name) return 0;
    if (lo_db_table_exists(name)) return 0;
    if (lo_db_table_len >= LO_DB_TABLES_MAX) return 0;
    lo_db_tables[lo_db_table_len++] = lo_db_dup(name);
    return 1;
}

static int lo_db_find(const char* table, const char* key) {
    int i;
    if (!table || !key) return -1;
    for (i = 0; i < lo_db_row_len; i++) {
        if (strcmp(lo_db_tbl[i], table) == 0 && strcmp(lo_db_key[i], key) == 0) return i;
    }
    return -1;
}

static int lo_db_insert(const char* table, const char* key, const char* value) {
    if (!table || !key || !value) return 0;
    if (!lo_db_table_exists(table)) return 0;
    if (lo_db_find(table, key) >= 0) return 0;
    if (lo_db_row_len >= LO_DB_MAX) return 0;
    lo_db_tbl[lo_db_row_len] = lo_db_dup(table);
    lo_db_key[lo_db_row_len] = lo_db_dup(key);
    lo_db_val[lo_db_row_len] = lo_db_dup(value);
    lo_db_row_len++;
    return 1;
}

static const char* lo_db_select(const char* table, const char* key) {
    int idx = lo_db_find(table, key);
    if (idx < 0) return "";
    return lo_db_val[idx];
}

static int lo_db_update(const char* table, const char* key, const char* value) {
    int idx = lo_db_find(table, key);
    if (idx < 0 || !value) return 0;
    lo_db_val[idx] = lo_db_dup(value);   /* replace; previous copy not reclaimed in spec-0.1 */
    return 1;
}

static int lo_db_delete(const char* table, const char* key) {
    int idx = lo_db_find(table, key);
    if (idx < 0) return 0;
    lo_db_tbl[idx] = lo_db_tbl[lo_db_row_len - 1];
    lo_db_key[idx] = lo_db_key[lo_db_row_len - 1];
    lo_db_val[idx] = lo_db_val[lo_db_row_len - 1];
    lo_db_row_len--;
    return 1;
}
"#;

/// Deterministic state-vector quantum simulator embedded in generated C.
///
/// Measurement returns the most probable basis outcome (ties resolve to 0)
/// and collapses the state, so repeated runs are reproducible. This is a
/// simulation path for the C backend, not a claim of quantum speedup.
const QUANTUM_RUNTIME_C: &str = r#"
/* Deterministic quantum state-vector simulator (up to 20 qubits). */
#define LO_QUBIT_LIMIT 20
#define LO_QUBIT_DIM (1 << LO_QUBIT_LIMIT)
static double lo_q_re[LO_QUBIT_DIM];
static double lo_q_im[LO_QUBIT_DIM];
static int lo_q_count = 0;
static int lo_q_ready = 0;

static int lo_q_alloc(void) {
    if (!lo_q_ready) {
        lo_q_ready = 1;
        lo_q_re[0] = 1.0;
    }
    if (lo_q_count >= LO_QUBIT_LIMIT) {
        return -1;
    }
    return lo_q_count++;
}

static int lo_q_h(int q) {
    int n = lo_q_count;
    int size = 1 << n;
    int mask = 1 << q;
    const double inv = 0.70710678118654752440;
    for (int i = 0; i < size; i++) {
        if ((i & mask) == 0) {
            int j = i | mask;
            double are = lo_q_re[i], aim = lo_q_im[i];
            double bre = lo_q_re[j], bim = lo_q_im[j];
            lo_q_re[i] = (are + bre) * inv;
            lo_q_im[i] = (aim + bim) * inv;
            lo_q_re[j] = (are - bre) * inv;
            lo_q_im[j] = (aim - bim) * inv;
        }
    }
    return q;
}

static int lo_q_cnot(int c, int t) {
    int n = lo_q_count;
    int size = 1 << n;
    int cmask = 1 << c;
    int tmask = 1 << t;
    for (int i = 0; i < size; i++) {
        if ((i & cmask) != 0 && (i & tmask) == 0) {
            int j = i ^ tmask;
            double re = lo_q_re[i], im = lo_q_im[i];
            lo_q_re[i] = lo_q_re[j];
            lo_q_im[i] = lo_q_im[j];
            lo_q_re[j] = re;
            lo_q_im[j] = im;
        }
    }
    return c;
}

static int lo_q_measure(int q) {
    int n = lo_q_count;
    int size = 1 << n;
    int mask = 1 << q;
    double prob0 = 0.0;
    for (int i = 0; i < size; i++) {
        if ((i & mask) == 0) {
            prob0 += lo_q_re[i] * lo_q_re[i] + lo_q_im[i] * lo_q_im[i];
        }
    }
    int result = (prob0 >= 0.5) ? 0 : 1;
    double pr = result == 0 ? prob0 : 1.0 - prob0;
    double scale = pr > 0.0 ? 1.0 / sqrt(pr) : 0.0;
    int rmask = result << q;
    for (int i = 0; i < size; i++) {
        if ((i & mask) == rmask) {
            lo_q_re[i] *= scale;
            lo_q_im[i] *= scale;
        } else {
            lo_q_re[i] = 0.0;
            lo_q_im[i] = 0.0;
        }
    }
    return result;
}
"#;

/// C-level type used to declare registers and slots.
#[derive(Clone, Debug, PartialEq)]
enum CType {
    Void,
    Unit,
    Bool,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Char,
    Str,
    Ptr(Box<CType>),
    Array(Box<CType>, usize),
    /// (intrinsic type name, element kind: "f32", "f64", "i32", "i64")
    Simd(String, String),
    Opaque,
    /// option<T>: int64_t; 0 = None, else pointer to {i32 tag, i32 pad, i64 payload}.
    Option(Box<CType>),
    /// result<T, E>: same representation as option (tag 0 = Err, 1 = Ok).
    Result(Box<CType>, Box<CType>),
    /// User-defined struct type (by name).
    Struct(String),
    /// First-class function value (TYPE-017): a code pointer.
    Function(Vec<CType>, Box<CType>),
    /// Map<K, V>: a GC-managed handle (string keys, 8-byte values).
    Map(Box<CType>, Box<CType>),
}

#[derive(Clone, Debug)]
struct FnSig {
    params: Vec<(CType, String)>,
    ret: CType,
}

#[derive(Default)]
struct GenCtx {
    externs: HashSet<String>,
    defined: HashSet<String>,
    sigs: HashMap<String, FnSig>,
    values: HashMap<String, CType>,
    current_ret: Option<CType>,
    // Struct type declarations: name -> [(field_name, c_type), ...]
    struct_types: HashMap<String, Vec<(String, CType)>>,
    /// Unique ids for environment descriptor definitions.
    env_map_counter: usize,
    /// Monotonic counter for generated tuple struct names.
    tuple_counter: usize,
}

#[allow(unused_variables)]
impl CBackend {
    pub fn new() -> Self {
        Self
    }

    /// Sanitize an identifier for C (ASCII alphanumeric + underscore only).
    /// C identifiers are ASCII; non-ASCII letters (e.g. Romanian ă/ț or
    /// Japanese) are replaced with `_`.
    /// C99/C11 reserved keywords that must not be used as identifiers.
    const C_RESERVED: &[&str] = &[
        "auto", "break", "case", "char", "const", "continue", "default", "do",
        "double", "else", "enum", "extern", "float", "for", "goto", "if",
        "inline", "int", "long", "register", "restrict", "return", "short",
        "signed", "sizeof", "static", "struct", "switch", "typedef", "union",
        "unsigned", "void", "volatile", "while", "_Bool", "_Complex",
        "_Imaginary", "_Alignas", "_Alignof", "_Atomic", "_Generic",
        "_Noreturn", "_Static_assert", "_Thread_local",
        // Common C library entry points that would shadow generated code.
        "main", "printf", "scanf", "malloc", "free", "calloc", "realloc",
        "exit", "abort", "assert", "strlen", "strcmp", "strcpy",
    ];

    /// Sanitize an identifier for emission as a C identifier.
    ///
    /// ASCII alphanumerics and underscore pass through unchanged. Every other
    /// character (including non-ASCII letters such as Romanian ă/ț or CJK
    /// Han) is replaced with `_uXXXX_` where XXXX is the lowercase hex code
    /// point, so distinct source identifiers can never collide. If the result
    /// starts with a digit or matches a C reserved word, a leading `_` is
    /// prepended.
    fn sanitize_ident(&self, name: &str) -> String {
        let mut out = String::with_capacity(name.len());
        for ch in name.chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                out.push(ch);
            } else {
                out.push_str(&format!("_u{:x}_", ch as u32));
            }
        }
        // A leading digit is not a valid C identifier start.
        if out.starts_with(|c: char| c.is_ascii_digit()) {
            out.insert(0, '_');
        }
        // Avoid colliding with C reserved words / library entry points.
        if Self::C_RESERVED.contains(&out.as_str()) {
            out.insert(0, '_');
        }
        out
    }

    /// Emit C header.
    fn emit_header(&self) -> String {
        let mut header = String::from(
            "// Generated by loc 0.1.0 — do not edit\n\
             #ifndef _WIN32\n\
             #ifndef _POSIX_C_SOURCE\n\
             #define _POSIX_C_SOURCE 200809L\n\
             #endif\n\
             #ifndef _DEFAULT_SOURCE\n\
             #define _DEFAULT_SOURCE\n\
             #endif\n\
             #endif\n\
             #ifdef _WIN32\n\
             #include <winsock2.h>\n\
             #endif\n\
             #include <stdint.h>\n\
             #include <stdio.h>\n\
             #include <stdlib.h>\n\
             #include <string.h>\n\
             #include <math.h>\n"
        );
        header.push_str(QUANTUM_RUNTIME_C);
        header.push_str(GC_RUNTIME_C);
        header.push_str(include_str!("../../../../stdlib/core/map_kernels.c"));
        header.push('\n');
        // Strings and I/O buffers are leaf objects (no pointers inside).
        header.push_str("#define malloc(size) lo_alloc_typed((size), 8, LO_MAP_LEAF)\n");
        header.push_str(STRING_RUNTIME_C);
        header.push_str("#undef malloc\n");
        header.push_str("#define malloc(size) lo_alloc_typed((size), 8, LO_MAP_LEAF)\n");
        header.push_str(STRING_KERNELS_C);
        header.push_str("#undef malloc\n");
        // Option/result payloads may hold pointers: stay conservative.
        header.push_str("#define malloc(size) lo_alloc((size), 8)\n");
        header.push_str(OPTION_RUNTIME_C);
        header.push_str("#undef malloc\n");
        header.push_str(DB_RUNTIME_C);
        header.push_str(PROFILE_KERNELS_C);
        header
    }

    /// Parse LIR and emit C source.
    pub fn emit_c_source(&self, lir_source: &str) -> Result<String, BackendError> {
        let mut ctx = GenCtx::default();
        let mut extern_decls: Vec<String> = Vec::new();
        let mut has_simd = false;
        let mut function_order: Vec<String> = Vec::new();

        // First pass: discover signatures, externs, structs and SIMD usage.
        for line in lir_source.lines() {
            let t = line.trim();
            if t.starts_with("extern fn ") {
                if let Some((name, sig)) = parse_fn_header(&mut ctx, &t["extern ".len()..]) {
                    ctx.externs.insert(name.clone());
                    ctx.sigs.insert(name, sig);
                }
            } else if t.starts_with("fn ") {
                if let Some((name, sig)) = parse_fn_header(&mut ctx, t) {
                    ctx.defined.insert(name.clone());
                    ctx.sigs.insert(name.clone(), sig);
                    function_order.push(name);
                }
            } else if let Some((name, fields)) = parse_struct_decl(t) {
                let c_fields: Vec<(String, CType)> = fields
                    .into_iter()
                    .map(|(fname, fty_str)| (fname, parse_lir_type(&mut ctx, &fty_str)))
                    .collect();
                ctx.struct_types.insert(name, c_fields);
            }
            if contains_simd_type(t) {
                has_simd = true;
            }
        }

        // Emit extern declarations in a deterministic order.
        let mut extern_names: Vec<String> = ctx.externs.iter().cloned().collect();
        extern_names.sort();
        for name in &extern_names {
            if let Some(sig) = ctx.sigs.get(name) {
                extern_decls.push(format!(
                    "extern {} {}({});",
                    c_type_name(&sig.ret),
                    self.sanitize_ident(name),
                    c_param_list(&sig.params)
                ));
            }
        }

        // Forward declarations let functions call each other in any order.
        let mut prototypes: Vec<String> = Vec::new();
        let mut defined_names: Vec<String> = ctx.defined.iter().cloned().collect();
        defined_names.sort();
        for name in &defined_names {
            if let Some(sig) = ctx.sigs.get(name) {
                prototypes.push(format!(
                    "static {} lo_{}({});",
                    c_return_type(&sig.ret),
                    self.sanitize_ident(name),
                    c_param_list(&sig.params)
                ));
            }
        }

        let mut functions: Vec<String> = Vec::new();
        let mut current_func: Option<String> = None;
        let mut current_sig: Option<FnSig> = None;
        let mut current_body = String::new();
        let mut top_level_body = String::new();
        let mut in_function = false;

        for line in lir_source.lines() {
            let trimmed = line.trim();

            if trimmed.is_empty()
                || trimmed.starts_with("lir ")
                || trimmed.starts_with("module ")
            {
                continue;
            }

            if trimmed.starts_with("extern fn ") {
                continue;
            }

            if trimmed.starts_with("fn ") {
                if let Some((name, sig)) = parse_fn_header(&mut ctx, trimmed) {
                    in_function = true;
                    current_body.clear();
                    ctx.values.clear();
                    ctx.current_ret = Some(sig.ret.clone());
                    for (ty, pname) in &sig.params {
                        ctx.values.insert(self.sanitize_ident(pname), ty.clone());
                    }
                    current_func = Some(name);
                    current_sig = Some(sig);
                }
                continue;
            }

            if trimmed == "}" {
                if in_function {
                    if let (Some(func_name), Some(sig)) =
                        (current_func.take(), current_sig.take())
                    {
                        current_body.push_str("}\n\n");
                        let sanitized = self.sanitize_ident(&func_name);
                        let params: Vec<(CType, String)> = sig
                            .params
                            .iter()
                            .map(|(ty, name)| (ty.clone(), self.sanitize_ident(name)))
                            .collect();
                        let body = instrument_roots(
                            &current_body,
                            &params,
                            &ctx.struct_types,
                            &ctx.values,
                        );
                        functions.push(format!(
                            "// Function: {}\nstatic {} lo_{}({}) {{\n{}",
                            func_name,
                            c_return_type(&sig.ret),
                            sanitized,
                            c_param_list(&sig.params),
                            body
                        ));
                        current_body.clear();
                    }
                    in_function = false;
                }
                continue;
            }

            let c_instr = self.emit_instruction(
                trimmed,
                &current_func.clone().unwrap_or_default(),
                &mut ctx,
            )?;
            if !c_instr.is_empty() {
                if in_function {
                    current_body.push_str(&c_instr);
                    current_body.push('\n');
                } else {
                    top_level_body.push_str(&c_instr);
                    top_level_body.push('\n');
                }
            }
        }

        // Build final C source.
        let mut result = self.emit_header();
        result.push_str("#define malloc(size) lo_alloc_typed((size), 8, LO_MAP_LEAF)\n");
        result.push_str(include_str!("../../../../stdlib/io/io_kernels.c"));
        result.push_str("\n#undef malloc\n");
        result.push('\n');
        // Sockets before thread kernels: winsock2.h must precede windows.h.
        result.push_str(include_str!("../../../../stdlib/net/net_kernels.c"));
        result.push('\n');
        result.push_str("#define LO_GC 1\n");
        result.push_str(include_str!("../../../../stdlib/thread/thread_kernels.c"));
        result.push_str("#undef LO_GC\n");
        result.push('\n');
        if has_simd {
            result.push_str("#include <immintrin.h>\n");
        }
        for decl in &extern_decls {
            result.push_str(decl);
            result.push('\n');
        }
        if !extern_decls.is_empty() {
            result.push('\n');
        }
        // Struct typedefs must precede the function prototypes that use them.
        if !ctx.struct_types.is_empty() {
            result.push_str("// Struct types\n");
            let mut struct_names: Vec<&String> = ctx.struct_types.keys().collect();
            struct_names.sort();
            struct_names.iter().cloned().for_each(|_name| {
                let fields = &ctx.struct_types[_name];
                result.push_str("typedef struct { ");
                for (fname, fty) in fields {
                    result.push_str(&format!("{} {}; ", c_type_name(fty), fname));
                }
                result.push_str(&format!("}} {};\n", _name));
            });
            result.push('\n');
        }
        for proto in &prototypes {
            result.push_str(proto);
            result.push('\n');
        }
        if !prototypes.is_empty() {
            result.push('\n');
        }
        // Top-level constant declarations (e.g. `symbol_1 = const.int 42`)
        if !top_level_body.is_empty() {
            result.push_str("// Top-level constants\n");
            result.push_str(&top_level_body);
            result.push('\n');
        }
        for func in &functions {
            result.push_str(func);
            result.push('\n');
        }

        result.push_str("// Entry point\n");
        result.push_str("int main(void) {\n");
        // Globals with program lifetime are roots: the DB tables/rows live
        // outside the stack and may point into the GC heap.
        result.push_str("    lo_gc_root_begin();\n");
        result.push_str("    lo_gc_root_add(lo_db_tables, sizeof(lo_db_tables));\n");
        result.push_str("    lo_gc_root_add(lo_db_tbl, sizeof(lo_db_tbl));\n");
        result.push_str("    lo_gc_root_add(lo_db_key, sizeof(lo_db_key));\n");
        result.push_str("    lo_gc_root_add(lo_db_val, sizeof(lo_db_val));\n");
        result.push_str("    int lo_status = 0;\n");
        if let Some(main_sig) = ctx.sigs.get("main") {
            if c_return_type(&main_sig.ret) == "void" {
                result.push_str("    lo_main();\n");
            } else {
                result.push_str("    lo_status = lo_main();\n");
            }
        } else if let Some(first) = function_order.first() {
            result.push_str(&format!("    lo_{}();\n", self.sanitize_ident(first)));
        }
        result.push_str("    lo_gc_root_end();\n");
        result.push_str("    return lo_status;\n");
        result.push_str("}\n");

        Ok(result)
    }

    /// Emit a single LIR instruction as C.
    #[allow(unused_variables)]
    fn emit_instruction(
        &self,
        instr: &str,
        func_name: &str,
        ctx: &mut GenCtx,
    ) -> Result<String, BackendError> {
        let instr = instr.trim();
        if instr.is_empty() {
            return Ok(String::new());
        }

        // Label: L1: → main_L1:
        if instr.ends_with(':') && !instr.contains('=') && !instr.contains('(') {
            let label = instr.trim_end_matches(':').trim();
            return Ok(format!(
                "    {}:\n",
                self.c_label(func_name, label)
            ));
        }

        // Struct declaration: struct Name : { type field, ... }
        if instr.starts_with("struct ") {
            return Self::emit_struct_decl(ctx, instr);
        }

        if let Some((lhs_raw, rhs)) = split_assignment(instr) {
            let lhs = self.sanitize_reg(lhs_raw);
            let op = rhs.split_whitespace().next().unwrap_or("");

            match op {
                "alloca" => {
                    let type_str = rhs["alloca".len()..].trim();
                    let ty = if ctx.struct_types.contains_key(type_str) {
                        CType::Struct(type_str.to_string())
                    } else {
                        parse_lir_type(ctx, type_str)
                    };
                    if matches!(ty, CType::Opaque) {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "unsupported alloca type `{}` in `{}",
                            rhs["alloca".len()..].trim(),
                            instr
                        )));
                    }
                    ctx.values.insert(lhs.clone(), ty.clone());
                    return Ok(format!("    {}{}", c_decl(&lhs, &ty), c_default_init(&ty)));
                }
                "getfield" => {
                    let rest = rhs["getfield".len()..].trim();
                    let parts: Vec<&str> = rest.split(',').map(|s| s.trim()).collect();
                    if parts.len() >= 2 {
                        let obj = self.sanitize_reg(parts[0]);
                        let field = parts[1];
                        let field_type = self.get_field_type(ctx, &obj, field).map_err(|error| {
                            BackendError::UnsupportedInstruction(format!(
                                "in function {}: {}",
                                func_name, error
                            ))
                        })?;
                        ctx.values.insert(lhs.clone(), field_type.clone());
                        return Ok(format!("    {} = {}.{};", c_decl(&lhs, &field_type), obj, field));
                    }
                    return Err(BackendError::ParseError(format!(
                        "malformed getfield: {}",
                        instr
                    )));
                }
                "gettupleelem" => {
                    let rest = rhs["gettupleelem".len()..].trim();
                    let parts: Vec<&str> = rest.split(',').map(|s| s.trim()).collect();
                    if parts.len() >= 2 {
                        let obj = self.sanitize_reg(parts[0]);
                        let index: usize = parts[1].parse().map_err(|_| {
                            BackendError::ParseError(format!(
                                "malformed gettupleelem index: {}",
                                instr
                            ))
                        })?;
                        let obj_ty = ctx.values.get(&obj).cloned().unwrap_or(CType::Opaque);
                        if let CType::Struct(name) = &obj_ty {
                            let fields = ctx.struct_types.get(name).ok_or_else(|| {
                                BackendError::UnsupportedInstruction(format!(
                                    "in function {}: unknown struct type `{}`",
                                    func_name, name
                                ))
                            })?;
                            let (_, field_type) = fields.get(index).ok_or_else(|| {
                                BackendError::UnsupportedInstruction(format!(
                                    "in function {}: tuple index {} out of range (have {} fields)",
                                    func_name,
                                    index,
                                    fields.len()
                                ))
                            })?;
                            ctx.values.insert(lhs.clone(), field_type.clone());
                            let field_name = format!("f{}", index);
                            return Ok(format!(
                                "    {} = {}.{};",
                                c_decl(&lhs, field_type),
                                obj,
                                field_name
                            ));
                        }
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "in function {}: gettupleelem on non-tuple variable `{}` (type {:?})",
                            func_name, obj, obj_ty
                        )));
                    }
                    return Err(BackendError::ParseError(format!(
                        "malformed gettupleelem: {}",
                        instr
                    )));
                }
                "const.int" => {
                    let val = rhs["const.int".len()..].trim();
                    ctx.values.insert(lhs.clone(), CType::I32);
                    return Ok(format!("    int32_t {} = {};", lhs, val));
                }
                "const.int64" => {
                    let val = rhs["const.int64".len()..].trim();
                    ctx.values.insert(lhs.clone(), CType::I64);
                    return Ok(format!("    int64_t {} = {};", lhs, val));
                }
                "const.float" => {
                    let val = rhs["const.float".len()..].trim();
                    ctx.values.insert(lhs.clone(), CType::F64);
                    return Ok(format!("    double {} = {};", lhs, val));
                }
                "const.str" => {
                    let val = extract_string_literal(rhs);
                    ctx.values.insert(lhs.clone(), CType::Str);
                    return Ok(format!("    const char* {} = {};", lhs, val));
                }
                "const.bool" => {
                    let val = rhs["const.bool".len()..].trim();
                    ctx.values.insert(lhs.clone(), CType::Bool);
                    return Ok(format!("    int {} = {};", lhs, val));
                }
                "const.char" => {
                    let raw = rhs["const.char".len()..].trim();
                    let cp = parse_lir_char(raw).ok_or_else(|| {
                        BackendError::ParseError(format!("bad char literal: {}", instr))
                    })?;
                    ctx.values.insert(lhs.clone(), CType::Char);
                    return Ok(format!("    int32_t {} = {};", lhs, cp));
                }
                "const.byte" => {
                    let val = rhs["const.byte".len()..].trim();
                    ctx.values.insert(lhs.clone(), CType::U8);
                    return Ok(format!("    uint8_t {} = {};", lhs, val));
                }
                "const.unit" => {
                    ctx.values.insert(lhs.clone(), CType::Unit);
                    return Ok(format!("    int32_t {} = 0; /* unit */", lhs));
                }
                "const.fn" => {
                    // TYPE-017: a named function used as a value.
                    let fname = rhs["const.fn".len()..].trim();
                    let ty = match ctx.sigs.get(fname).cloned() {
                        Some(sig) => CType::Function(
                            sig.params.iter().map(|(ty, _)| ty.clone()).collect(),
                            Box::new(sig.ret.clone()),
                        ),
                        None => CType::Function(Vec::new(), Box::new(CType::Void)),
                    };
                    ctx.values.insert(lhs.clone(), ty);
                    return Ok(format!(
                        "    int64_t {} = (int64_t)(intptr_t)lo_{};",
                        lhs,
                        self.sanitize_ident(fname)
                    ));
                }
                "alloc.env" => {
                    // Environment record: n words, word 0 is the code pointer
                    // and word 1+i is capture i. The mask says which capture
                    // words can hold GC pointers.
                    let rest = rhs["alloc.env".len()..].trim();
                    let mut parts = rest.split_whitespace();
                    let n: usize = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    let mask: u64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    ctx.env_map_counter += 1;
                    let id = ctx.env_map_counter;
                    let mut bits = vec![0u8; ((n + 7) / 8).max(1)];
                    for word in 0..n.min(64) {
                        if mask & (1u64 << word) != 0 {
                            bits[word / 8] |= 1 << (word % 8);
                        }
                    }
                    let bits_literal = bits
                        .iter()
                        .map(|byte| byte.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    ctx.values.insert(lhs.clone(), CType::I64);
                    return Ok(format!(
                        "    static const uint8_t lo_env_bits_{id}[] = {{ {bits} }};\n\
                         \x20   static const lo_gc_map lo_env_map_{id} = {{ {words}, lo_env_bits_{id} }};\n\
                         \x20   int64_t {lhs} = (int64_t)(intptr_t)lo_alloc_map({bytes}, 8, &lo_env_map_{id});",
                        id = id,
                        bits = bits_literal,
                        words = n,
                        bytes = n * 8,
                        lhs = lhs
                    ));
                }
                "untag.env" => {
                    let src = self.sanitize_reg(rhs["untag.env".len()..].trim());
                    ctx.values.insert(lhs.clone(), CType::I64);
                    return Ok(format!(
                        "    int64_t {} = {} & ~(int64_t)1;",
                        lhs, src
                    ));
                }
                "map.new" => {
                    ctx.values.insert(
                        lhs.clone(),
                        CType::Map(Box::new(CType::Str), Box::new(CType::Str)),
                    );
                    return Ok(format!("    int64_t {} = lo_map_new();", lhs));
                }
                "map.get" => {
                    let args = split_args(rhs["map.get".len()..].trim());
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed map.get: {}",
                            instr
                        )));
                    }
                    let map = self.sanitize_reg(args[0]);
                    let key = self.sanitize_reg(args[1]);
                    let value_ty = match ctx.values.get(&map) {
                        Some(CType::Map(_, value)) => (**value).clone(),
                        _ => CType::I64,
                    };
                    let raw = format!("lo_map_get({}, {})", map, key);
                    let code = match &value_ty {
                        CType::Str => {
                            format!("    const char* {} = (const char*)(intptr_t){};", lhs, raw)
                        }
                        CType::Ptr(inner) => format!(
                            "    {}* {} = ({}*)(intptr_t){};",
                            c_type_name(inner),
                            lhs,
                            c_type_name(inner),
                            raw
                        ),
                        CType::I32 => format!("    int32_t {} = (int32_t){};", lhs, raw),
                        CType::Bool => format!("    int {} = (int){};", lhs, raw),
                        CType::Char => format!("    int32_t {} = (int32_t){};", lhs, raw),
                        CType::U8 => format!("    uint8_t {} = (uint8_t){};", lhs, raw),
                        CType::F64 => format!(
                            "    {{ int64_t _w = {}; double {}; memcpy(&{}, &_w, 8); }}",
                            raw, lhs, lhs
                        ),
                        _ => format!("    int64_t {} = {};", lhs, raw),
                    };
                    ctx.values.insert(lhs.clone(), value_ty);
                    return Ok(code);
                }
                "map.has" => {
                    let args = split_args(rhs["map.has".len()..].trim());
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed map.has: {}",
                            instr
                        )));
                    }
                    let map = self.sanitize_reg(args[0]);
                    let key = self.sanitize_reg(args[1]);
                    ctx.values.insert(lhs.clone(), CType::Bool);
                    return Ok(format!(
                        "    int {} = lo_map_has({}, {});",
                        lhs, map, key
                    ));
                }
                "map.len" => {
                    let map = self.sanitize_reg(rhs["map.len".len()..].trim());
                    ctx.values.insert(lhs.clone(), CType::I32);
                    return Ok(format!("    int32_t {} = lo_map_len({});", lhs, map));
                }
                "map.key_at" => {
                    let args = split_args(rhs["map.key_at".len()..].trim());
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed map.key_at: {}",
                            instr
                        )));
                    }
                    let map = self.sanitize_reg(args[0]);
                    let index = self.sanitize_reg(args[1]);
                    ctx.values.insert(lhs.clone(), CType::Str);
                    return Ok(format!(
                        "    const char* {} = lo_map_key_at({}, {});",
                        lhs, map, index
                    ));
                }
                "map.remove" => {
                    let args = split_args(rhs["map.remove".len()..].trim());
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed map.remove: {}",
                            instr
                        )));
                    }
                    let map = self.sanitize_reg(args[0]);
                    let key = self.sanitize_reg(args[1]);
                    ctx.values.insert(lhs.clone(), CType::Bool);
                    return Ok(format!(
                        "    int {} = lo_map_remove({}, {});",
                        lhs, map, key
                    ));
                }
                "const.null" => {
                    // None: the option/result representation uses 0.
                    ctx.values.insert(lhs.clone(), CType::I64);
                    return Ok(format!("    int64_t {} = 0;", lhs));
                }
                "cast" => {
                    // `%r = cast %x as option<i32>` boxes the value (tag 1).
                    let rest = rhs["cast".len()..].trim();
                    let parts: Vec<&str> = rest.splitn(3, ' ').collect();
                    if parts.len() < 3 || parts[1] != "as" {
                        return Err(BackendError::ParseError(format!(
                            "malformed cast: {}",
                            instr
                        )));
                    }
                    let src = self.sanitize_reg(parts[0]);
                    let target = parse_lir_type(ctx, parts[2].trim());
                    let src_ty = ctx.values.get(&src).cloned().unwrap_or(CType::I64);
                    match target {
                        CType::Option(_) | CType::Result(_, _) => {
                            if src_ty == CType::F64 {
                                return Err(BackendError::UnsupportedInstruction(format!(
                                    "cast of a float into option/result (payload is i64): {}",
                                    instr
                                )));
                            }
                            let map = if may_hold_pointer(&src_ty) {
                                "LO_MAP_BOX_POINTER"
                            } else {
                                "LO_MAP_BOX_LEAF"
                            };
                            ctx.values.insert(lhs.clone(), target);
                            return Ok(format!(
                                "    int64_t {} = lo_box_typed(1, {}, {});",
                                lhs, src, map
                            ));
                        }
                        _ => {
                            return Err(BackendError::UnsupportedInstruction(format!(
                                "cast to a non-option/result type: {}",
                                instr
                            )))
                        }
                    }
                }
                "try" => {
                    // TYPE-035 propagation: if None/Err, return the same
                    // representation; otherwise extract the payload.
                    let src = self.sanitize_reg(rhs["try".len()..].trim());
                    let src_ty = ctx.values.get(&src).cloned().unwrap_or(CType::I64);
                    let inner = match &src_ty {
                        CType::Option(t) => (**t).clone(),
                        CType::Result(ok, _) => (**ok).clone(),
                        _ => CType::I64,
                    };
                    ctx.values.insert(lhs.clone(), inner.clone());
                    if inner == CType::Str {
                        return Ok(format!(
                            "    if ({} == 0 || ((int32_t*)(intptr_t){})[0] == 0) {{ return {}; }} \
                             const char* {} = (const char*)(intptr_t)((int64_t*)(intptr_t){})[1];",
                            src, src, src, lhs, src
                        ));
                    }
                    let cty = c_type_name(&inner);
                    return Ok(format!(
                        "    if ({} == 0 || ((int32_t*)(intptr_t){})[0] == 0) {{ return {}; }} \
                         {} {} = ({}) ((int64_t*)(intptr_t){})[1];",
                        src, src, src, cty, lhs, cty, src
                    ));
                }
                "load" => {
                    let slot = self.sanitize_reg(rhs["load".len()..].trim());
                    let slot_ty = ctx.values.get(&slot).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for slot `%{}` in `{}`",
                            slot, instr
                        ))
                    })?;
                    let value_ty = match &slot_ty {
                        CType::Array(elem, _) => CType::Ptr(elem.clone()),
                        other => other.clone(),
                    };
                    ctx.values.insert(lhs.clone(), value_ty.clone());
                    return Ok(format!("    {} = {};", c_decl(&lhs, &value_ty), slot));
                }
                "index" => {
                    let args = split_args(rhs["index".len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed index: {}",
                            instr
                        )));
                    }
                    let obj = self.sanitize_reg(args[0]);
                    let idx = self.sanitize_reg(args[1]);
                    // Strings are UTF-8: index yields the i-th code point
                    // (TYPE-004), matching len() which counts code points.
                    if matches!(ctx.values.get(&obj), Some(CType::Str)) {
                        ctx.values.insert(lhs.clone(), CType::Char);
                        return Ok(format!(
                            "    int32_t {} = lo_str_char_at({}, {});",
                            lhs, obj, idx
                        ));
                    }
                    let elem_ty = match ctx.values.get(&obj).cloned() {
                        Some(CType::Array(elem, _)) => (*elem).clone(),
                        Some(CType::Ptr(elem)) => (*elem).clone(),
                        _ => CType::I32,
                    };
                    ctx.values.insert(lhs.clone(), elem_ty.clone());
                    return Ok(format!(
                        "    {} = {}[{}];",
                        c_decl(&lhs, &elem_ty),
                        obj,
                        idx
                    ));
                }
                "add" | "sub" | "mul" | "div" | "rem" | "bitand" | "bitor" | "bitxor"
                | "shl" | "shr" => {
                    let args = split_args(rhs[op.len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "malformed binary op (expected 2 args): {}",
                            instr
                        )));
                    }
                    let a = self.sanitize_reg(args[0]);
                    let b = self.sanitize_reg(args[1]);
                    let a_ty = ctx.values.get(&a).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for operand `%{}` in `{}`",
                            a, instr
                        ))
                    })?;
                    let b_ty = ctx.values.get(&b).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for operand `%{}` in `{}`",
                            b, instr
                        ))
                    })?;
                    let res_ty = c_promote(&a_ty, &b_ty);
                    if matches!(a_ty, CType::Option(_) | CType::Result(_, _))
                        || matches!(b_ty, CType::Option(_) | CType::Result(_, _))
                    {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "arithmetic on option/result values: {}",
                            instr
                        )));
                    }
                    // String concatenation: string + string, string + char,
                    // char + string.
                    if op == "add"
                        && matches!(a_ty, CType::Str | CType::Char)
                        && matches!(b_ty, CType::Str | CType::Char)
                        && (a_ty == CType::Str || b_ty == CType::Str)
                    {
                        let a_expr = if a_ty == CType::Char {
                            format!("lo_char_to_str({})", a)
                        } else {
                            a.clone()
                        };
                        let b_expr = if b_ty == CType::Char {
                            format!("lo_char_to_str({})", b)
                        } else {
                            b.clone()
                        };
                        ctx.values.insert(lhs.clone(), CType::Str);
                        return Ok(format!(
                            "    {} = lo_str_concat({}, {});",
                            c_decl(&lhs, &CType::Str),
                            a_expr,
                            b_expr
                        ));
                    }
                    let c_op = match op {
                        "add" => "+",
                        "sub" => "-",
                        "mul" => "*",
                        "div" => "/",
                        "rem" => "%",
                        "bitand" => "&",
                        "bitor" => "|",
                        "bitxor" => "^",
                        "shl" => "<<",
                        "shr" => ">>",
                        _ => unreachable!(),
                    };
                    ctx.values.insert(lhs.clone(), res_ty.clone());
                    return Ok(format!(
                        "    {} = {} {} {};",
                        c_decl(&lhs, &res_ty),
                        a,
                        c_op,
                        b
                    ));
                }
                "and" | "or" => {
                    let args = split_args(rhs[op.len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "malformed boolean op (expected 2 args): {}",
                            instr
                        )));
                    }
                    let a = self.sanitize_reg(args[0]);
                    let b = self.sanitize_reg(args[1]);
                    let c_op = if op == "and" { "&&" } else { "||" };
                    ctx.values.insert(lhs.clone(), CType::Bool);
                    return Ok(format!("    int {} = ({} {} {});", lhs, a, c_op, b));
                }
                "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                    let args = split_args(rhs[op.len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "malformed comparison op (expected 2 args): {}",
                            instr
                        )));
                    }
                    let a = self.sanitize_reg(args[0]);
                    let b = self.sanitize_reg(args[1]);
                    let a_ty = ctx.values.get(&a).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for operand `%{}` in `{}`",
                            a, instr
                        ))
                    })?;
                    let b_ty = ctx.values.get(&b).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for operand `%{}` in `{}`",
                            b, instr
                        ))
                    })?;
                    let a_str = matches!(a_ty, CType::Str);
                    let b_str = matches!(b_ty, CType::Str);
                    // Option/Result have no structural comparison: only
                    // identity against a non-option value (e.g. `o == null`)
                    // is meaningful.
                    let a_opt = matches!(a_ty, CType::Option(_) | CType::Result(_, _));
                    let b_opt = matches!(b_ty, CType::Option(_) | CType::Result(_, _));
                    if (a_opt && b_opt)
                        || (op != "eq" && op != "ne" && (a_opt || b_opt))
                    {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "comparison on option/result values (no structural equality): {}",
                            instr
                        )));
                    }
                    ctx.values.insert(lhs.clone(), CType::Bool);
                    if a_str && b_str && (op == "eq" || op == "ne") {
                        let cmp_op = if op == "eq" { "==" } else { "!=" };
                        return Ok(format!(
                            "    int {} = (strcmp({}, {}) {} 0);",
                            lhs, a, b, cmp_op
                        ));
                    }
                    let c_op = match op {
                        "eq" => "==",
                        "ne" => "!=",
                        "lt" => "<",
                        "le" => "<=",
                        "gt" => ">",
                        "ge" => ">=",
                        _ => unreachable!(),
                    };
                    return Ok(format!(
                        "    int {} = ({} {} {});",
                        lhs, a, c_op, b
                    ));
                }
                "neg" => {
                    let a = self.sanitize_reg(rhs["neg".len()..].trim());
                    let ty = ctx.values.get(&a).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for operand `%{}` in `{}`",
                            a, instr
                        ))
                    })?;
                    ctx.values.insert(lhs.clone(), ty.clone());
                    return Ok(format!(
                        "    {} = -{};",
                        c_decl(&lhs, &ty),
                        a
                    ));
                }
                "not" => {
                    let a = self.sanitize_reg(rhs["not".len()..].trim());
                    ctx.values.insert(lhs.clone(), CType::Bool);
                    return Ok(format!("    int {} = !{};", lhs, a));
                }
                "bitnot" => {
                    let a = self.sanitize_reg(rhs["bitnot".len()..].trim());
                    let ty = ctx.values.get(&a).cloned().unwrap_or(CType::I64);
                    ctx.values.insert(lhs.clone(), ty.clone());
                    return Ok(format!(
                        "    {} = ~{};",
                        c_decl(&lhs, &ty),
                        a
                    ));
                }
                "move" | "copy" => {
                    let src = self.sanitize_reg(rhs[op.len()..].trim());
                    let ty = ctx.values.get(&src).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown type for source `%{}` in `{}`",
                            src, instr
                        ))
                    })?;
                    ctx.values.insert(lhs.clone(), ty.clone());
                    if let CType::Array(_, _) = ty {
                        return Ok(format!(
                            "    memcpy({}, {}, sizeof({}));",
                            lhs, src, lhs
                        ));
                    }
                    return Ok(format!("    {} = {};", c_decl(&lhs, &ty), src));
                }
                "spawn_thread" => {
                    // spawn_thread(func, arg) -> thread handle (intptr_t)
                    let args = split_args(rhs["spawn_thread".len()..].trim());
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed spawn_thread: {}",
                            instr
                        )));
                    }
                    let func = self.sanitize_reg(args[0]);
                    let arg = self.sanitize_reg(args[1]);
                    ctx.values.insert(lhs.clone(), CType::I64);
                    // Resolve function name: local functions get lo_ prefix
                    let callee = if ctx.defined.contains(&func) {
                        format!("lo_{}", self.sanitize_ident(&func))
                    } else {
                        self.sanitize_ident(&func)
                    };
                    // Cast closure function to thread function signature via intptr_t.
                    // Suppress -Wincompatible-function-pointer-types.
                    return Ok(format!(
                        "    #pragma GCC diagnostic push\n    #pragma GCC diagnostic ignored \"-Wincompatible-function-pointer-types\"\n    int64_t {} = spawn_thread((intptr_t (*)(void*))(intptr_t){}, (void*)(intptr_t){});\n    #pragma GCC diagnostic pop\n",
                        lhs, callee, arg
                    ));
                }
                "join_thread" => {
                    // join_thread(handle) -> result (int, since thread func returns int)
                    let args = split_args(rhs["join_thread".len()..].trim());
                    if args.len() != 1 {
                        return Err(BackendError::ParseError(format!(
                            "malformed join_thread: {}",
                            instr
                        )));
                    }
                    let handle = self.sanitize_reg(args[0]);
                    ctx.values.insert(lhs.clone(), CType::I32);
                    return Ok(format!(
                        "    int32_t {} = join_thread({});",
                        lhs, handle
                    ));
                }
                "call" => {
                    return self.emit_call(Some(&lhs), instr, ctx);
                }
                "call.indirect" => {
                    return self.emit_call(Some(&lhs), instr, ctx);
                }
                "vconst" | "vadd" | "vsub" | "vmul" | "vdiv" => {
                    let args = split_args(rhs[op.len()..].trim());

                    match op {
                        "vconst" => {
                            if args.is_empty() {
                                return Err(BackendError::UnsupportedInstruction(format!(
                                    "vconst requires at least one element: {}",
                                    instr
                                )));
                            }
                            // Infer SIMD type from the first operand's type + element count.
                            let first = self.sanitize_reg(args[0]);
                            let first_ty = ctx.values.get(&first).cloned().ok_or_else(|| {
                                BackendError::UnsupportedInstruction(format!(
                                    "unknown type for operand `%{}` in `{}`",
                                    first, instr
                                ))
                            })?;

                            let (simd_name, elem_kind) = match &first_ty {
                                CType::F32 | CType::F64 => match args.len() {
                                    4 => ("__m128".to_string(), "f32".to_string()),
                                    2 => ("__m128d".to_string(), "f64".to_string()),
                                    8 => ("__m256".to_string(), "f32".to_string()),
                                    n => {
                                        return Err(BackendError::UnsupportedInstruction(format!(
                                            "unsupported float vector size {} for vconst",
                                            n
                                        )))
                                    }
                                },
                                CType::I32 => match args.len() {
                                    4 => ("__m128i".to_string(), "i32".to_string()),
                                    8 => ("__m256i".to_string(), "i32".to_string()),
                                    n => {
                                        return Err(BackendError::UnsupportedInstruction(format!(
                                            "unsupported int32 vector size {} for vconst",
                                            n
                                        )))
                                    }
                                },
                                CType::I64 => match args.len() {
                                    2 => ("__m128i".to_string(), "i64".to_string()),
                                    n => {
                                        return Err(BackendError::UnsupportedInstruction(format!(
                                            "unsupported int64 vector size {} for vconst",
                                            n
                                        )))
                                    }
                                },
                                _ => {
                                    return Err(BackendError::UnsupportedInstruction(format!(
                                        "unsupported element type `{:?}` for vconst",
                                        first_ty
                                    )))
                                }
                            };

                            // _mm_set_* intrinsics take arguments in reverse order:
                            // first argument becomes the last vector element.
                            let reversed: Vec<String> = args
                                .iter()
                                .rev()
                                .map(|s| self.sanitize_reg(s))
                                .collect();
                            let elem_list = reversed.join(", ");

                            let intrinsic = match simd_name.as_str() {
                                "__m128" => "_mm_set_ps",
                                "__m256" => "_mm256_set_ps",
                                "__m128d" => "_mm_set_pd",
                                "__m128i" if args.len() == 4 => "_mm_set_epi32",
                                "__m128i" if args.len() == 2 => "_mm_set_epi64x",
                                "__m256i" => "_mm256_set_epi32",
                                _ => {
                                    return Err(BackendError::UnsupportedInstruction(format!(
                                        "unsupported SIMD type `{}` with {} elements for vconst",
                                        simd_name, args.len()
                                    )))
                                }
                            };

                            let ty = CType::Simd(simd_name.clone(), elem_kind.clone());
                            ctx.values.insert(lhs.clone(), ty.clone());
                            return Ok(format!(
                                "    {} = {}({});",
                                c_decl(&lhs, &ty),
                                intrinsic,
                                elem_list
                            ));
                        }
                        "vadd" | "vsub" | "vmul" | "vdiv" => {
                            if args.len() < 2 {
                                return Err(BackendError::UnsupportedInstruction(format!(
                                    "malformed SIMD op (expected 2 args): {}",
                                    instr
                                )));
                            }
                            let a = self.sanitize_reg(args[0]);
                            let b = self.sanitize_reg(args[1]);
                            let a_ty = ctx.values.get(&a).cloned().ok_or_else(|| {
                                BackendError::UnsupportedInstruction(format!(
                                    "unknown type for operand `%{}` in `{}`",
                                    a, instr
                                ))
                            })?;
                            let b_ty = ctx.values.get(&b).cloned().ok_or_else(|| {
                                BackendError::UnsupportedInstruction(format!(
                                    "unknown type for operand `%{}` in `{}`",
                                    b, instr
                                ))
                            })?;

                            // Both operands must have the same SIMD type.
                            if a_ty != b_ty {
                                return Err(BackendError::UnsupportedInstruction(format!(
                                    "type mismatch in SIMD op `{}`", instr
                                )));
                            }

                            let (simd_name, elem_kind) = match &a_ty {
                                CType::Simd(name, kind) => (name.clone(), kind.clone()),
                                _ => {
                                    return Err(BackendError::UnsupportedInstruction(format!(
                                        "expected SIMD type for operands in `{}`",
                                        instr
                                    )))
                                }
                            };

                            // Result type matches operand type.
                            let ty = a_ty.clone();
                            ctx.values.insert(lhs.clone(), ty.clone());

                            let (add_intrinsic, sub_intrinsic, mul_intrinsic, div_intrinsic) =
                                match simd_name.as_str() {
                                    "__m128" => (
                                        "_mm_add_ps",
                                        "_mm_sub_ps",
                                        "_mm_mul_ps",
                                        Some("_mm_div_ps"),
                                    ),
                                    "__m256" => (
                                        "_mm256_add_ps",
                                        "_mm256_sub_ps",
                                        "_mm256_mul_ps",
                                        Some("_mm256_div_ps"),
                                    ),
                                    "__m128d" => (
                                        "_mm_add_pd",
                                        "_mm_sub_pd",
                                        "_mm_mul_pd",
                                        Some("_mm_div_pd"),
                                    ),
                                    "__m128i" => match elem_kind.as_str() {
                                        "i32" => (
                                            "_mm_add_epi32",
                                            "_mm_sub_epi32",
                                            "_mm_mullo_epi32",
                                            None,
                                        ),
                                        "i64" => (
                                            "_mm_add_epi64",
                                            "_mm_sub_epi64",
                                            "_mm_mul_epi64",
                                            None,
                                        ),
                                        _ => {
                                            return Err(BackendError::UnsupportedInstruction(format!(
                                                "unsupported element kind `{}` for `__m128i`",
                                                elem_kind
                                            )))
                                        }
                                    },
                                    "__m256i" => (
                                        "_mm256_add_epi32",
                                        "_mm256_sub_epi32",
                                        "_mm256_mullo_epi32",
                                        None,
                                    ),
                                    _ => {
                                        return Err(BackendError::UnsupportedInstruction(format!(
                                            "unsupported SIMD type `{}` for `{}`",
                                            simd_name, op
                                        )))
                                    }
                                };

                            let intrinsic = match op {
                                "vadd" => add_intrinsic.to_string(),
                                "vsub" => sub_intrinsic.to_string(),
                                "vmul" => mul_intrinsic.to_string(),
                                "vdiv" => match div_intrinsic {
                                    Some(d) => d.to_string(),
                                    None => {
                                        return Err(BackendError::UnsupportedInstruction(format!(
                                            "vector integer division (`vdiv`) has no SIMD intrinsic for `{}`",
                                            simd_name
                                        )))
                                    }
                                },
                                _ => unreachable!(),
                            };

                            return Ok(format!(
                                "    {} = {}({}, {});",
                                c_decl(&lhs, &ty),
                                intrinsic,
                                a,
                                b
                            ));
                        }
                        _ => unreachable!(),
                    }
                }
                other => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "{} (opcode {})",
                        instr, other
                    )));
                }
            }
        }

        let parts: Vec<&str> = instr.split_whitespace().collect();
        let op = parts.first().copied().unwrap_or("");

        match op {
            "load.env" => {
                let args = split_args(instr["load.env".len()..].trim());
                if args.len() != 3 {
                    return Err(BackendError::ParseError(format!(
                        "malformed load.env: {}",
                        instr
                    )));
                }
                let env = self.sanitize_reg(args[0]);
                let index: usize = args[1].trim().parse().unwrap_or(0);
                let slot = self.sanitize_reg(args[2]);
                let slot_ty = ctx.values.get(&slot).cloned().ok_or_else(|| {
                    BackendError::UnsupportedInstruction(format!(
                        "unknown type for capture slot `%{}`",
                        slot
                    ))
                })?;
                let word = format!("((int64_t*)(intptr_t){})[{}]", env, index);
                let code = match &slot_ty {
                    CType::Str => format!("    {} = (const char*)(intptr_t){};", slot, word),
                    CType::Ptr(inner) => format!(
                        "    {} = ({}*)(intptr_t){};",
                        slot,
                        c_type_name(inner),
                        word
                    ),
                    CType::Option(_) | CType::Result(_, _) | CType::I64 | CType::Function(_, _) => {
                        format!("    {} = {};", slot, word)
                    }
                    CType::I32 => format!("    {} = (int32_t){};", slot, word),
                    CType::Bool => format!("    {} = (int){};", slot, word),
                    CType::Char => format!("    {} = (int32_t){};", slot, word),
                    CType::U8 => format!("    {} = (uint8_t){};", slot, word),
                    CType::F64 => format!(
                        "    {{ int64_t _w = {}; memcpy(&{}, &_w, 8); }}",
                        word, slot
                    ),
                    CType::F32 => format!(
                        "    {{ int64_t _w = {}; int32_t _v = (int32_t)_w; memcpy(&{}, &_v, 4); }}",
                        word, slot
                    ),
                    CType::Unit => format!("    {} = 0;", slot),
                    other => {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "load.env capture of type {} is not supported",
                            c_type_name(other)
                        )))
                    }
                };
                return Ok(code);
            }
            "store.env" => {
                let args = split_args(instr["store.env".len()..].trim());
                if args.len() != 3 {
                    return Err(BackendError::ParseError(format!(
                        "malformed store.env: {}",
                        instr
                    )));
                }
                let env = self.sanitize_reg(args[0]);
                let index: usize = args[1].trim().parse().unwrap_or(0);
                let value = self.sanitize_reg(args[2]);
                let value_ty = ctx.values.get(&value).cloned().unwrap_or(CType::I64);
                let target = format!("((int64_t*)(intptr_t){})[{}]", env, index);
                let code = match &value_ty {
                    CType::F64 => format!(
                        "    {{ int64_t _w; memcpy(&_w, &{}, 8); {} = _w; }}",
                        value, target
                    ),
                    CType::F32 => format!(
                        "    {{ float _f = {}; int32_t _w; memcpy(&_w, &_f, 4); {} = (int64_t)_w; }}",
                        value, target
                    ),
                    CType::Str
                    | CType::Ptr(_)
                    | CType::Option(_)
                    | CType::Result(_, _)
                    | CType::Function(_, _) => {
                        format!("    {} = (int64_t)(intptr_t){};", target, value)
                    }
                    CType::Unit => format!("    {} = 0;", target),
                    CType::Struct(_) | CType::Array(_, _) => {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "store.env of an aggregate capture is not supported: {}",
                            instr
                        )))
                    }
                    _ => format!("    {} = (int64_t){};", target, value),
                };
                return Ok(code);
            }
            "map.set" => {
                let args = split_args(instr["map.set".len()..].trim());
                if args.len() != 3 {
                    return Err(BackendError::ParseError(format!(
                        "malformed map.set: {}",
                        instr
                    )));
                }
                let map = self.sanitize_reg(args[0]);
                let key = self.sanitize_reg(args[1]);
                let value = self.sanitize_reg(args[2]);
                let value_ty = ctx.values.get(&value).cloned().unwrap_or(CType::I64);
                let code = match &value_ty {
                    CType::F64 => format!(
                        "    {{ int64_t _w; memcpy(&_w, &{}, 8); lo_map_set({}, {}, _w); }}",
                        value, map, key
                    ),
                    CType::Str
                    | CType::Ptr(_)
                    | CType::Option(_)
                    | CType::Result(_, _)
                    | CType::Function(_, _)
                    | CType::Map(_, _) => format!(
                        "    lo_map_set({}, {}, (int64_t)(intptr_t){});",
                        map, key, value
                    ),
                    _ => format!("    lo_map_set({}, {}, (int64_t){});", map, key, value),
                };
                return Ok(code);
            }
            "store" => {
                let args = split_args(instr["store".len()..].trim());
                if args.len() >= 3 {
                    let obj = self.sanitize_reg(args[0]);
                    let idx = self.sanitize_reg(args[1]);
                    let val = self.sanitize_reg(args[2]);
                    return Ok(format!("    {}[{}] = {};", obj, idx, val));
                }
                if args.len() == 2 {
                    let slot = self.sanitize_reg(args[0]);
                    let val = self.sanitize_reg(args[1]);
                    if matches!(ctx.values.get(&slot), Some(CType::Array(_, _))) {
                        return Ok(format!(
                            "    memcpy({}, {}, sizeof({}));",
                            slot, val, slot
                        ));
                    }
                    // If storing to a struct variable, assign the whole value
                    // when it is the same struct; otherwise the scalar goes to
                    // the first field (field-construction paths).
                    if let Some(CType::Struct(name)) = ctx.values.get(&slot).cloned() {
                        if matches!(ctx.values.get(&val), Some(CType::Struct(vname)) if vname == &name) {
                            return Ok(format!("    {} = {};", slot, val));
                        }
                        if let Some(fields) = ctx.struct_types.get(&name) {
                            if let Some((fname, _)) = fields.first() {
                                return Ok(format!("    {}.{} = {};", slot, fname, val));
                            }
                        }
                    }
                    return Ok(format!("    {} = {};", slot, val));
                }
                return Err(BackendError::ParseError(format!("malformed store: {}", instr)));
            }
            "ret" => {
                let val = instr["ret".len()..].trim();
                if val.is_empty() || val == "unit" {
                    return Ok("    return;".to_string());
                }
                return Ok(format!("    return {};", self.sanitize_reg(val)));
            }
            "setfield" => {
                let rest = instr["setfield".len()..].trim();
                let parts: Vec<&str> = rest.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 3 {
                    let obj = self.sanitize_reg(parts[0]);
                    let field = parts[1];
                    let val = self.sanitize_reg(parts[2]);
                    return Ok(format!("    {}.{} = {};", obj, field, val));
                }
                return Err(BackendError::ParseError(format!(
                    "malformed setfield: {}",
                    instr
                )));
            }
            "br" => {
                if let Some(label) = parts.get(1) {
                    return Ok(format!(
                        "    goto {};",
                        self.c_label(func_name, label)
                    ));
                }
                return Err(BackendError::UnsupportedInstruction(format!(
                    "malformed br (missing label): {}",
                    instr
                )));
            }
            "br.cond" => {
                if parts.len() >= 4 {
                    let cond = self.sanitize_reg(parts[1].trim_end_matches(','));
                    let t = self.c_label(func_name, parts[2].trim_end_matches(','));
                    let f = self.c_label(func_name, parts[3]);
                    return Ok(format!("    if ({}) goto {}; else goto {};", cond, t, f));
                }
                return Err(BackendError::UnsupportedInstruction(format!(
                    "malformed br.cond (expected 3 args): {}",
                    instr
                )));
            }
            "call" => {
                return self.emit_call(None, instr, ctx);
            }
            "call.indirect" => {
                return self.emit_call(None, instr, ctx);
            }
            "effect.enter" | "effect.exit" => {
                // Quantum effect scopes are compile-time markers; the
                // deterministic simulator tracks allocated qubits itself.
                return Ok(format!("    /* {} */", instr));
            }
            "asm" => {
                let code = instr["asm".len()..].trim();
                return Ok(format!("    __asm__(\"{}\");", code.trim_matches('"')));
            }
            _ => {}
        }

        if instr.ends_with(':') && !instr.contains('=') && !instr.starts_with('%') {
            let label = instr.trim_end_matches(':');
            return Ok(format!("{}:", self.c_label(func_name, label)));
        }

        Err(BackendError::UnsupportedInstruction(instr.to_string()))
    }

    fn emit_indirect_call(
        &self,
        lhs: Option<&str>,
        rhs: &str,
        ctx: &mut GenCtx,
    ) -> Result<String, BackendError> {
        let Some(paren_start) = rhs.find('(') else {
            return Err(BackendError::ParseError(format!(
                "malformed indirect call: {}",
                rhs
            )));
        };
        let Some(paren_end) = rhs.rfind(')') else {
            return Err(BackendError::ParseError(format!(
                "malformed indirect call: {}",
                rhs
            )));
        };
        let callee = self.sanitize_reg(rhs[..paren_start].trim());
        let args: Vec<String> = split_args(&rhs[paren_start + 1..paren_end])
            .iter()
            .map(|arg| self.sanitize_reg(arg))
            .collect();
        let fn_ty = ctx.values.get(&callee).cloned().ok_or_else(|| {
            BackendError::UnsupportedInstruction(format!(
                "unknown type for indirect callee `%{}`",
                callee
            ))
        })?;
        let (params, ret) = match fn_ty {
            CType::Function(params, ret) => (params, *ret),
            other => (Vec::new(), other),
        };
        let param_list = params
            .iter()
            .map(c_type_name)
            .collect::<Vec<_>>()
            .join(", ");
        let untagged_call = format!(
            "(({} (*)({})){})({})",
            c_return_type(&ret),
            param_list,
            callee,
            args.join(", ")
        );
        // A tagged value (low bit set) is a heap environment: word 0 is the
        // code pointer and the environment itself is the hidden first argument.
        let env_expr = format!("((void*)(intptr_t)({} & ~(int64_t)1))", callee);
        let code_expr = format!("((int64_t*)(intptr_t)({} & ~(int64_t)1))[0]", callee);
        let fn_ptr_ty = format!(
            "{} (*)(void*{})",
            c_return_type(&ret),
            if param_list.is_empty() {
                String::new()
            } else {
                format!(", {}", param_list)
            }
        );
        let tagged_call = format!(
            "(({}){})({}{})",
            fn_ptr_ty,
            code_expr,
            env_expr,
            if args.is_empty() {
                String::new()
            } else {
                format!(", {}", args.join(", "))
            }
        );
        let condition = format!("((int64_t)(intptr_t){} & 1)", callee);
        match lhs {
            Some(lhs) if ret == CType::Unit || ret == CType::Void => {
                ctx.values.insert(lhs.to_string(), CType::I32);
                Ok(format!(
                    "    if ({}) {{ {}; }} else {{ {}; }}\n    int32_t {} = 0;",
                    condition, tagged_call, untagged_call, lhs
                ))
            }
            Some(lhs) => {
                ctx.values.insert(lhs.to_string(), ret.clone());
                Ok(format!(
                    "    {} {};\n    if ({}) {{ {} = {}; }} else {{ {} = {}; }}",
                    c_type_name(&ret),
                    lhs,
                    condition,
                    lhs,
                    tagged_call,
                    lhs,
                    untagged_call
                ))
            }
            None => Ok(format!(
                "    if ({}) {{ {}; }} else {{ {}; }}",
                condition, tagged_call, untagged_call
            )),
        }
    }

    fn emit_call(
        &self,
        lhs: Option<&str>,
        instr: &str,
        ctx: &mut GenCtx,
    ) -> Result<String, BackendError> {
        let rhs = if let Some(pos) = instr.find("call.indirect") {
            return self.emit_indirect_call(
                lhs,
                instr[pos + "call.indirect".len()..].trim(),
                ctx,
            );
        } else if let Some(pos) = instr.find("call") {
            instr[pos + "call".len()..].trim()
        } else {
            return Err(BackendError::ParseError(format!("malformed call: {}", instr)));
        };

        let Some(paren_start) = rhs.find('(') else {
            return Err(BackendError::ParseError(format!("malformed call: {}", instr)));
        };
        let raw_name = rhs[..paren_start].trim().trim_start_matches('%');
        // std.string builtins map to embedded lo_str_* kernels.
        let call_name = match raw_name {
            "len" => "lo_str_len",
            "concat" => "lo_str_concat",
            "contains" => "lo_str_contains",
            "to_upper" => "lo_str_to_upper",
            "to_lower" => "lo_str_to_lower",
            "trim" => "lo_str_trim",
            "index_of" => "lo_str_index_of",
            "substring" => "lo_str_substring",
            "repeat" => "lo_str_repeat",
            "char_at" => "lo_str_char_at",
            "to_string" => "lo_i64_to_str",
            "parse_int" => "lo_str_parse_int",
            // std.db
            "db_create_table" => "lo_db_create_table",
            "db_insert" => "lo_db_insert",
            "db_select" => "lo_db_select",
            "db_update" => "lo_db_update",
            "db_delete" => "lo_db_delete",
            other => other,
        };
        let args_inner = rhs[paren_start + 1..]
            .trim_end()
            .trim_end_matches(')')
            .trim();
        let args: Vec<String> = split_args(args_inner)
            .into_iter()
            .map(|a| self.sanitize_reg(a))
            .collect();

        if let Some((c_func, arity)) = quantum_intrinsic(raw_name) {
            let call_args = args.iter().take(arity).cloned().collect::<Vec<_>>().join(", ");
            if let Some(lhs) = lhs {
                ctx.values.insert(lhs.to_string(), CType::I32);
                return Ok(format!(
                    "    int {} = {}({});",
                    lhs, c_func, call_args
                ));
            }
            return Ok(format!("    {}({});", c_func, call_args));
        }

        if raw_name == "print" {
            if args.is_empty() {
                return Err(BackendError::UnsupportedInstruction(format!(
                    "print requires an argument: {}",
                    instr
                )));
            }
            let arg = args.first().cloned().unwrap();
            let ty = ctx.values.get(&arg).cloned().ok_or_else(|| {
                BackendError::UnsupportedInstruction(format!(
                    "unknown type for print argument `%{}` in `{}`",
                    arg, instr
                ))
            })?;
            let (fmt, expr) = c_print_format(&ty, &arg);
            if let Some(lhs) = lhs {
                ctx.values.insert(lhs.to_string(), CType::I32);
                return Ok(format!("    int {} = printf(\"{}\", {});", lhs, fmt, expr));
            }
            return Ok(format!("    printf(\"{}\", {});", fmt, expr));
        }

        if matches!(raw_name, "Some" | "Ok" | "Err") {
            // Option/Result constructors: box the payload.
            let tag = if raw_name == "Err" { 0 } else { 1 };
            let payload = args.first().cloned().unwrap_or_else(|| "0".to_string());
            let payload_ty = ctx.values.get(&payload).cloned().unwrap_or(CType::I64);
            let ty = match raw_name {
                "Some" => CType::Option(Box::new(payload_ty.clone())),
                "Ok" => CType::Result(Box::new(payload_ty.clone()), Box::new(CType::I64)),
                _ => CType::Result(Box::new(CType::I64), Box::new(payload_ty.clone())),
            };
            let map = if may_hold_pointer(&payload_ty) {
                "LO_MAP_BOX_POINTER"
            } else {
                "LO_MAP_BOX_LEAF"
            };
            if let Some(lhs) = lhs {
                ctx.values.insert(lhs.to_string(), ty);
                return Ok(format!(
                    "    int64_t {} = lo_box_typed({}, (int64_t)(intptr_t){}, {});",
                    lhs, tag, payload, map
                ));
            }
            return Ok(format!(
                "    lo_box_typed({}, (int64_t)(intptr_t){}, {});",
                tag, payload, map
            ));
        }

        let sanitized = self.sanitize_ident(call_name);
        let c_func = if ctx.externs.contains(raw_name) || ctx.externs.contains(call_name) || !ctx.defined.contains(call_name) {
            sanitized.clone()
        } else {
            format!("lo_{}", sanitized)
        };

        let ret = ctx
            .sigs
            .get(raw_name)
            .map(|s| s.ret.clone())
            .unwrap_or_else(|| match raw_name {
                "len" | "index_of" | "parse_int" => CType::I32,
                "concat" | "to_upper" | "to_lower" | "trim" | "substring" | "repeat"
                | "to_string" => CType::Str,
                "char_at" => CType::Char,
                "contains" => CType::Bool,
                // std.db
                "db_create_table" | "db_insert" | "db_update" | "db_delete" => CType::Bool,
                "db_select" => CType::Str,
                _ => extern_return_type(raw_name),
            });
        let c_args = args.join(", ");

        if let Some(lhs) = lhs {
            if ret == CType::Void {
                return Ok(format!("    {}({});", c_func, c_args));
            }
            ctx.values.insert(lhs.to_string(), ret.clone());
            return Ok(format!(
                "    {} = {}({});",
                c_decl(lhs, &ret),
                c_func,
                c_args
            ));
        }

        Ok(format!("    {}({});", c_func, c_args))
    }

    /// Sanitize a register reference (%r1 → r1, %msg → msg).
    fn sanitize_reg(&self, reg: &str) -> String {
        let reg = reg.trim().trim_end_matches(',');
        if reg.starts_with('%') {
            self.sanitize_ident(&reg[1..])
        } else {
            self.sanitize_ident(reg)
        }
    }

    fn c_label(&self, func_name: &str, label: &str) -> String {
        let label = label.trim();
        if label.starts_with('L') {
            format!(
                "{}_{}",
                self.sanitize_ident(func_name),
                self.sanitize_ident(label)
            )
        } else {
            self.sanitize_ident(label)
        }
    }

    /// Emit a struct type declaration from LIR syntax:
    ///   `struct Point : { i32 symbol_1, i32 symbol_2 }`
    /// produces:
    ///   `struct Point { int32_t symbol_1; int32_t symbol_2; };`
    /// Emit a struct type declaration from LIR syntax:
    ///   `struct Point : { i32 symbol_1, i32 symbol_2 }`
    /// produces:
    ///   `struct Point { int32_t symbol_1; int32_t symbol_2; };`
    fn emit_struct_decl(ctx: &mut GenCtx, instr: &str) -> Result<String, BackendError> {
        let instr = instr.trim();
        // Parse: `struct Name : { type1 field1, type2 field2, ... }`
        let rest = instr.strip_prefix("struct ").unwrap_or(instr);
        let colon_pos = rest.find(':').ok_or_else(|| {
            BackendError::ParseError(format!("malformed struct declaration: {}", instr))
        })?;
        let name = rest[..colon_pos].trim().to_string();
        let brace_start = rest.find('{').ok_or_else(|| {
            BackendError::ParseError(format!("malformed struct declaration: {}", instr))
        })?;
        let brace_end = rest.rfind('}').ok_or_else(|| {
            BackendError::ParseError(format!("malformed struct declaration: {}", instr))
        })?;
        let fields_str = &rest[brace_start + 1..brace_end];

        let mut fields: Vec<(String, CType)> = Vec::new();
        for field_str in split_top_level(fields_str) {
            let field_str = field_str.trim();
            if field_str.is_empty() {
                continue;
            }
            // Types may contain commas and spaces: map<string, string>,
            // fn(i32, i32) -> i32. Split before the last space instead.
            let Some((field_type, field_name)) = field_str.rsplit_once(' ') else {
                return Err(BackendError::ParseError(format!(
                    "malformed struct field: `{}`",
                    field_str
                )));
            };
            fields.push((
                field_name.trim().to_string(),
                parse_lir_type(ctx, field_type.trim()),
            ));
        }

        // Store struct definition for later field type lookup
        ctx.struct_types.insert(name.clone(), fields.clone());

        // Emit C struct definition
        let mut out = String::new();
        out.push_str(&format!("struct {} {{\n", name));
        for (fname, fty) in &fields {
            out.push_str(&format!("    {} {};\n", c_type_name(fty), fname));
        }
        out.push_str("};\n");

        Ok(out)
    }

    /// Look up the C type of a struct field, given the object register name
    /// and the field name.
    #[allow(unused_variables)]
    fn get_field_type(
        &self,
        ctx: &GenCtx,
        obj: &str,
        field: &str,
    ) -> Result<CType, BackendError> {
        let obj_ty = ctx.values.get(obj).cloned().unwrap_or(CType::Opaque);
        match obj_ty {
            CType::Struct(name) => {
                let fields = ctx.struct_types.get(&name).ok_or_else(|| {
                    BackendError::UnsupportedInstruction(format!(
                        "unknown struct type `{}`",
                        name
                    ))
                })?;
                fields
                    .iter()
                    .find(|(fname, _)| fname == field)
                    .map(|(_, fty)| fty.clone())
                    .ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown field `{}` in struct `{}` (have {:?})",
                            field,
                            name,
                            fields.iter().map(|(field_name, _)| field_name).collect::<Vec<_>>()
                        ))
                    })
            }
            _ => Err(BackendError::UnsupportedInstruction(format!(
                "getfield `{}` on non-struct variable `{}` (type {:?})",
                field, obj, obj_ty
            ))),
        }
    }
}

fn parse_lir_type(ctx: &mut GenCtx, raw: &str) -> CType {
    let t = raw.trim();
    // Tuple type (T1, T2, ...): lowered to an anonymous struct with fields
    // f0, f1, ... registered under a generated name.
    if let Some(inner) = t.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        if inner.is_empty() {
            return CType::Unit;
        }
        let parts = split_top_level(inner);
        let mut fields = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            let elem_ty = parse_lir_type(ctx, part.trim());
            fields.push((format!("f{}", i), elem_ty));
        }
        let struct_name = format!("__tuple_{}", ctx.tuple_counter);
        ctx.tuple_counter += 1;
        ctx.struct_types.insert(struct_name.clone(), fields);
        return CType::Struct(struct_name);
    }
    if let Some(inner) = t.strip_prefix("map<").and_then(|rest| rest.strip_suffix('>')) {
        let parts = split_top_level(inner);
        let key = parts.first().map(|p| parse_lir_type(ctx, p)).unwrap_or(CType::Str);
        let value = parts.get(1).map(|p| parse_lir_type(ctx, p)).unwrap_or(CType::I64);
        return CType::Map(Box::new(key), Box::new(value));
    }
    if let Some(rest) = t.strip_prefix("fn(") {
        // Find the matching ')' for the parameter list (types nest).
        let mut depth = 1i32;
        let mut close = None;
        for (index, ch) in rest.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(close) = close {
            let params = split_top_level(&rest[..close])
                .into_iter()
                .map(|p| parse_lir_type(ctx, p))
                .collect();
            let after = rest[close + 1..].trim();
            let ret = match after.strip_prefix("->") {
                Some(ret) => parse_lir_type(ctx, ret),
                None => CType::Void,
            };
            return CType::Function(params, Box::new(ret));
        }
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = &t[1..t.len() - 1];
        if let Some(semi) = inner.rfind(';') {
            let elem = parse_lir_type(ctx, &inner[..semi]);
            let len = inner[semi + 1..].trim().parse::<usize>().unwrap_or(1);
            return CType::Array(Box::new(elem), len.max(1));
        }
        return CType::Ptr(Box::new(parse_lir_type(ctx, inner)));
    }
    if let Some(rest) = t.strip_prefix("&mut ") {
        return CType::Ptr(Box::new(parse_lir_type(ctx, rest)));
    }
    if let Some(rest) = t.strip_prefix('&') {
        return CType::Ptr(Box::new(parse_lir_type(ctx, rest)));
    }
    match t {
        "i8" | "int8" => CType::I8,
        "i16" | "int16" => CType::I16,
        "i32" | "int32" => CType::I32,
        "i64" | "int64" => CType::I64,
        "i128" | "int128" => CType::I64,
        "u8" => CType::U8,
        "u16" => CType::U16,
        "u32" => CType::U32,
        "u64" | "u128" => CType::U64,
        "f32" => CType::F32,
        "f64" | "double" => CType::F64,
        "bool" => CType::Bool,
        "char" => CType::Char,
        "byte" => CType::U8,
        "unit" => CType::Void,
        "string" | "str" => CType::Str,
        "v4f32" => CType::Simd("__m128".into(), "f32".into()),
        "v8f32" => CType::Simd("__m256".into(), "f32".into()),
        "v2f64" => CType::Simd("__m128d".into(), "f64".into()),
        "v4i32" => CType::Simd("__m128i".into(), "i32".into()),
        "v8i32" => CType::Simd("__m256i".into(), "i32".into()),
        "v2i64" => CType::Simd("__m128i".into(), "i64".into()),
        t if t.starts_with("option<") => {
            let inner = t.trim_start_matches("option<").trim_end_matches('>');
            CType::Option(Box::new(parse_lir_type(ctx, inner)))
        }
        t if t.starts_with("result<") => {
            let inner = t.trim_start_matches("result<").trim_end_matches('>');
            let (ok, err) = inner.split_once(',').unwrap_or((inner, "unit"));
            CType::Result(
                Box::new(parse_lir_type(ctx, ok)),
                Box::new(parse_lir_type(ctx, err)),
            )
        }
        _ => CType::Struct(t.to_string()),
    }
}

/// Parse a LIR struct declaration: `struct Name : { type field; type field; }`
/// Returns (name, [(field_name, field_type_str), ...]).
fn parse_struct_decl(line: &str) -> Option<(String, Vec<(String, String)>)> {
    let t = line.trim();
    if !t.starts_with("struct ") {
        return None;
    }
    let rest = t["struct ".len()..].trim();
    let colon_pos = rest.find(':')?;
    let name = rest[..colon_pos].trim().to_string();
    let brace_start = rest.find('{')?;
    let brace_end = rest.rfind('}')?;
    let fields_str = &rest[brace_start + 1..brace_end];
    let mut fields = Vec::new();
    for field_str in split_top_level(fields_str) {
        let field_str = field_str.trim();
        if field_str.is_empty() {
            continue;
        }
        // The type may contain spaces (map<string, string>, fn(i32) -> i32),
        // so split before the last space (the field name).
        if let Some((ftype, fname)) = field_str.rsplit_once(' ') {
            fields.push((fname.trim().to_string(), ftype.trim().to_string()));
        }
    }
    Some((name, fields))
}

fn c_type_name(ty: &CType) -> String {
    match ty {
        CType::Void => "void".into(),
        CType::Unit => "int32_t".into(),
        CType::Bool => "int".into(),
        CType::I8 => "int8_t".into(),
        CType::I16 => "int16_t".into(),
        CType::I32 => "int32_t".into(),
        CType::I64 => "int64_t".into(),
        CType::U8 => "uint8_t".into(),
        CType::U16 => "uint16_t".into(),
        CType::U32 => "uint32_t".into(),
        CType::U64 => "uint64_t".into(),
        CType::F32 => "float".into(),
        CType::F64 => "double".into(),
        CType::Char => "int32_t".into(),
        CType::Str => "const char*".into(),
        CType::Ptr(inner) => format!("{}*", c_type_name(inner)),
        CType::Array(elem, len) => format!("{}[{}]", c_type_name(elem), len.max(&1)),
        CType::Simd(name, _) => name.clone(),
        CType::Opaque => "int64_t".into(),
        CType::Option(_) | CType::Result(_, _) => "int64_t".into(),
        CType::Struct(name) => name.clone(),
        CType::Function(_, _) => "int64_t".into(),
        CType::Map(_, _) => "int64_t".into(),
    }
}

fn c_decl(name: &str, ty: &CType) -> String {
    match ty {
        CType::Array(elem, len) => {
            format!("{} {}[{}]", c_type_name(elem), name, len.max(&1))
        }
        _ => format!("{} {}", c_type_name(ty), name),
    }
}

fn c_default_init(ty: &CType) -> &'static str {
    match ty {
        CType::Array(_, _) | CType::Struct(_) => " = {0};",
        CType::Simd(name, _) if name.contains("256") && name.contains('i') => {
            " = _mm256_setzero_si256();"
        }
        CType::Simd(name, _) if name.contains("256") => " = _mm256_setzero_ps();",
        CType::Simd(name, _) if name.contains("128d") => " = _mm_setzero_pd();",
        CType::Simd(name, _) if name.contains("128i") => " = _mm_setzero_si128();",
        CType::Simd(_, _) => " = _mm_setzero_ps();",
        _ => " = 0;",
    }
}

fn c_return_type(ty: &CType) -> String {
    match ty {
        CType::Void => "void".into(),
        CType::Unit => "void".into(),
        CType::Bool => "int".into(),
        CType::I8 => "int8_t".into(),
        CType::I16 => "int16_t".into(),
        CType::I32 => "int32_t".into(),
        CType::I64 => "int64_t".into(),
        CType::U8 => "uint8_t".into(),
        CType::U16 => "uint16_t".into(),
        CType::U32 => "uint32_t".into(),
        CType::U64 => "uint64_t".into(),
        CType::F32 => "float".into(),
        CType::F64 => "double".into(),
        CType::Char => "int32_t".into(),
        CType::Str => "const char*".into(),
        CType::Ptr(_) => "void*".into(),
        CType::Array(_, _) => "void*".into(),
        CType::Simd(_, _) => "void*".into(),
        CType::Opaque => "int64_t".into(),
        CType::Option(_) | CType::Result(_, _) => "int64_t".into(),
        CType::Struct(name) => name.clone(),
        CType::Function(_, _) => "int64_t".into(),
        CType::Map(_, _) => "int64_t".into(),
    }
}

fn c_param_list(params: &[(CType, String)]) -> String {
    if params.is_empty() {
        return "void".to_string();
    }
    params
        .iter()
        .map(|(ty, name)| {
            let safe: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                .collect();
            match ty {
                CType::Array(elem, len) => format!("{} {}[{}]", c_type_name(elem), safe, len.max(&1)),
                _ => format!("{} {}", c_type_name(ty), safe),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn c_promote(a: &CType, b: &CType) -> CType {
    if matches!(a, CType::F64) || matches!(b, CType::F64) {
        return CType::F64;
    }
    if matches!(a, CType::F32) || matches!(b, CType::F32) {
        return CType::F32;
    }
    if matches!(a, CType::U64) || matches!(b, CType::U64) {
        return CType::U64;
    }
    if matches!(a, CType::I64) || matches!(b, CType::I64) {
        return CType::I64;
    }
    CType::I32
}

/// Decode a LIR char literal (`'\n'`, `'\u{103}'`, `'a'`) to a code point.
fn parse_lir_char(raw: &str) -> Option<u32> {
    let inner = raw.trim().trim_start_matches('\'').trim_end_matches('\'');
    let mut chars = inner.chars();
    let c = chars.next()?;
    if c != '\\' {
        return Some(c as u32);
    }
    match chars.next()? {
        'n' => Some('\n' as u32),
        't' => Some('\t' as u32),
        'r' => Some('\r' as u32),
        '0' => Some(0),
        '\\' => Some('\\' as u32),
        '\'' => Some('\'' as u32),
        '"' => Some('"' as u32),
        'u' => {
            let rest: String = chars.collect();
            let hex = rest.trim_start_matches('{').trim_end_matches('}');
            u32::from_str_radix(hex, 16).ok()
        }
        other => Some(other as u32),
    }
}

fn c_print_format(ty: &CType, name: &str) -> (String, String) {    match ty {
        CType::Str => ("%s\\n".into(), name.into()),
        CType::F32 => ("%g\\n".into(), format!("(double){}", name)),
        CType::F64 => ("%g\\n".into(), name.into()),
        CType::Char => ("%c\\n".into(), format!("(char){}", name)),
        CType::I64 => ("%lld\\n".into(), format!("(long long){}", name)),
        CType::U64 => ("%llu\\n".into(), format!("(unsigned long long){}", name)),
        CType::Ptr(_) | CType::Array(_, _) => ("%p\\n".into(), format!("(void*)({})", name)),
        CType::Bool | CType::I8 | CType::I16 | CType::I32 | CType::U8 | CType::U16
        | CType::U32 | CType::Unit => ("%d\\n".into(), format!("(int){}", name)),
        CType::Void => ("%d\\n".into(), "0".into()),
        CType::Simd(_, _) => ("%d\\n".into(), "0".into()),
        CType::Opaque => ("%lld\\n".into(), format!("(long long){}", name)),
        CType::Struct(_) => ("%s\\n".into(), format!("(struct {})", name)),
        CType::Option(_) | CType::Result(_, _) => {
            ("%lld\\n".into(), format!("(long long){}", name))
        }
        CType::Function(_, _) => ("%p\\n".into(), format!("(void*){}", name)),
        CType::Map(_, _) => ("%lld\\n".into(), format!("(long long){}", name)),
    }
}

fn extern_return_type(name: &str) -> CType {
    match name {
        "read_file" | "c_read_file" | "generate" | "generate_text" => CType::Str,
        "write_file"
        | "c_write_file"
        | "stdout"
        | "c_puts"
        | "train_model"
        | "train_from_file"
        | "reset_model" => CType::Void,
        _ => CType::I64,
    }
}

/// Map quantum LIR intrinsics to the embedded deterministic simulator.
fn quantum_intrinsic(name: &str) -> Option<(&'static str, usize)> {
    match name {
        "alloc_qubit" => Some(("lo_q_alloc", 0)),
        "KW_MEASURE" | "measure" => Some(("lo_q_measure", 1)),
        "H" => Some(("lo_q_h", 1)),
        "CNOT" => Some(("lo_q_cnot", 2)),
        _ => None,
    }
}

fn contains_simd_type(line: &str) -> bool {
    ["v4f32", "v8f32", "v2f64", "v4i32", "v8i32", "v2i64"]
        .iter()
        .any(|t| line.contains(t))
}

fn split_assignment(instr: &str) -> Option<(&str, &str)> {
    if instr.starts_with('%') {
        if let Some(eq) = instr.find(" = ") {
            return Some((instr[..eq].trim(), instr[eq + 3..].trim()));
        }
    }
    None
}

fn split_args(s: &str) -> Vec<&str> {
    s.split(',')
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .collect()
}

/// Split on top-level commas, respecting `<...>`, `(...)` and `[...]`.
fn split_top_level(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (index, ch) in s.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' => {
                // `->` is an arrow, not a closing angle bracket.
                if !(index > 0 && s.as_bytes()[index - 1] == b'-') {
                    depth -= 1;
                }
            }
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(s[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    let last = s[start..].trim();
    if !last.is_empty() {
        parts.push(last);
    }
    parts
}

fn extract_string_literal(rhs: &str) -> String {
    if let (Some(start), Some(end)) = (rhs.find('"'), rhs.rfind('"')) {
        if end > start {
            return rhs[start..=end].to_string();
        }
    }
    "\"\"".to_string()
}

fn parse_fn_header(ctx: &mut GenCtx, line: &str) -> Option<(String, FnSig)> {
    let line = line.trim();
    if !line.starts_with("fn ") {
        return None;
    }
    let rest = &line[3..];
    let colon = rest.find(" : ")?;
    let name = rest[..colon].trim().to_string();

    let paren_start = rest.find('(')?;
    // Find the matching ')' - parameter types may themselves contain
    // parentheses, e.g. fn(i32, i32) -> i32.
    let mut depth = 0i32;
    let mut paren_end = None;
    for (offset, ch) in rest[paren_start..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    paren_end = Some(paren_start + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let paren_end = paren_end?;
    let params_inner = rest[paren_start + 1..paren_end].trim();
    let mut params = Vec::new();
    if !params_inner.is_empty() {
        for (i, p) in split_top_level(params_inner).into_iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            let (ty, pname) = split_type_and_name(p, i);
            params.push((parse_lir_type(ctx, &ty), pname));
        }
    }

    let arrow = rest[paren_end..].find("->")? + paren_end;
    let ret = rest[arrow + 2..].trim().trim_end_matches('{').trim();

    Some((
        name,
        FnSig {
            params,
            ret: parse_lir_type(ctx, ret),
        },
    ))
}

fn split_type_and_name(raw: &str, index: usize) -> (String, String) {
    if let Some(pos) = raw.rfind(' ') {
        let ty = raw[..pos].trim();
        let name = raw[pos + 1..].trim();
        if !ty.is_empty() && !name.is_empty() {
            return (ty.to_string(), name.to_string());
        }
    }
    (raw.trim().to_string(), format!("arg{}", index))
}

impl Backend for CBackend {
    fn name(&self) -> &'static str {
        "c"
    }

    fn emit(
        &self,
        lir_source: &str,
        extra_objects: &[std::path::PathBuf],
    ) -> Result<Vec<u8>, BackendError> {
        let c_source = self.emit_c_source(lir_source)?;

        // Unique temp directory per invocation: avoids races between
        // concurrent `loc run`/`loc build` calls on shared %TEMP% paths.
        let td = TempDir::new("loc")?;
        let temp_c = td.path().join("loc-gen.c");
        let temp_bin = td.path().join("loc-gen");

        fs::write(&temp_c, &c_source).map_err(BackendError::IoError)?;

        // Explicit x86-64 target instead of `-march=native`: reproducible
        // across machines (no host-tuned instructions).
        let march = "-march=x86-64";

        // Try multiple compilers: PATH names first, then existing install paths.
        let compilers = crate::backend::compiler_candidates();
        let mut compiled = false;
        for compiler in &compilers {
            let mut args = vec![
                "-O3",
                march,
                "-flto",
                "-fuse-ld=lld",
                "-fomit-frame-pointer",
                "-std=c99",
                "-D_CRT_SECURE_NO_WARNINGS",
                "-o",
                temp_bin.to_str().unwrap(),
                temp_c.to_str().unwrap(),
            ];
            #[cfg(target_os = "windows")]
            args.push("-lws2_32");
            #[cfg(not(target_os = "windows"))]
            args.push("-pthread");
            // Append extra object files (e.g. from lo-bin-addon) for linking.
            for obj in extra_objects {
                args.push(obj.to_str().unwrap_or(""));
            }
            let result = Command::new(compiler).args(&args).status();
            match result {
                Ok(status) if status.success() => {
                    compiled = true;
                    break;
                }
                _ => continue,
            }
        }

        if !compiled {
            return Err(BackendError::LinkerError(format!(
                "no C compiler found (tried clang, gcc, cc, tcc); C source at {}",
                temp_c.display()
            )));
        }

        fs::read(&temp_bin).map_err(BackendError::IoError)
    }
}

/// Register a function's locals as GC roots: one frame per call, a root entry
/// after each register declaration, and a frame pop before every return.
fn instrument_roots(
    body: &str,
    params: &[(CType, String)],
    structs: &HashMap<String, Vec<(String, CType)>>,
    values: &HashMap<String, CType>,
) -> String {
    let mut out = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed == "}" || trimmed == "return;" {
            out.push_str("    lo_gc_safepoint();\n");
            out.push_str("    lo_gc_root_end();\n");
            out.push_str(line);
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
        if trimmed == "entry:" {
            out.push_str("    lo_gc_root_begin();\n");
            for (ty, name) in params {
                root_lines(name, ty, structs, &mut out);
            }
            out.push_str("    lo_gc_safepoint();\n");
        } else if is_label(trimmed) {
            // Park at block boundaries so a collection can stop the world.
            out.push_str("    lo_gc_safepoint();\n");
        } else if let Some(register) = declared_register(line) {
            match values.get(&register) {
                Some(ty) => root_lines(&register, ty, structs, &mut out),
                // Unknown type: stay conservative (never under-mark).
                None => out.push_str(&format!(
                    "    lo_gc_root_add(&{register}, sizeof({register}));\n"
                )),
            }
        }
    }
    out
}

/// Emit root registrations for one slot. Pointer words are registered with a
/// precise descriptor; aggregates are walked field by field; anything whose
/// layout we cannot describe stays conservative.
fn root_lines(
    name: &str,
    ty: &CType,
    structs: &HashMap<String, Vec<(String, CType)>>,
    out: &mut String,
) {
    match ty {
        CType::Str | CType::Ptr(_) | CType::Option(_) | CType::Result(_, _) | CType::Function(_, _) | CType::Map(_, _) => {
            out.push_str(&format!(
                "    lo_gc_root_add_typed(&{name}, LO_MAP_POINTER);\n"
            ));
        }
        CType::Struct(struct_name) => match structs.get(struct_name) {
            Some(fields) => {
                for (field, field_ty) in fields {
                    root_lines(&format!("{name}.{field}"), field_ty, structs, out);
                }
            }
            None => out.push_str(&format!(
                "    lo_gc_root_add(&{name}, sizeof({name}));\n"
            )),
        },
        CType::Array(elem, len) => {
            for index in 0..*len {
                root_lines(&format!("{name}[{index}]"), elem, structs, out);
            }
        }
        CType::Opaque | CType::Simd(_, _) => {
            out.push_str(&format!(
                "    lo_gc_root_add(&{name}, sizeof({name}));\n"
            ));
        }
        // Scalars with no pointer representation do not need a root at all.
        _ => {}
    }
}

/// Could a value of this C type contain a GC pointer? Used to choose the
/// option/result box descriptor. Only scalars answer `false`.
fn may_hold_pointer(ty: &CType) -> bool {
    !matches!(
        ty,
        CType::Void
            | CType::Unit
            | CType::Bool
            | CType::I8
            | CType::I16
            | CType::I32
            | CType::U8
            | CType::U16
            | CType::U32
            | CType::F32
            | CType::F64
            | CType::Char
    )
}

fn is_label(trimmed: &str) -> bool {
    trimmed.len() > 1
        && trimmed.ends_with(':')
        && !trimmed.contains(' ')
        && !trimmed.contains('=')
}

/// Name of a register declared by this C line (`int32_t r1 = ...;`,
/// `const char* r2;`, ...), ignoring assignments and control flow.
fn declared_register(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//")
        || trimmed.starts_with("goto")
        || trimmed.starts_with("return")
        || trimmed.starts_with("if ")
        || trimmed.starts_with("while ")
        || trimmed.starts_with("case ")
        || trimmed.starts_with('}')
    {
        return None;
    }
    let bytes = trimmed.as_bytes();
    // Assignments start with the register itself: `r1 = r2;`.
    if bytes.first() == Some(&b'r') && bytes.get(1).map_or(false, u8::is_ascii_digit) {
        return None;
    }
    // A register never appears at the very start of a declaration.
    for i in 1..bytes.len().saturating_sub(1) {
        if bytes[i] != b'r'
            || !bytes[i + 1].is_ascii_digit()
            || bytes[i - 1].is_ascii_alphanumeric()
            || bytes[i - 1] == b'_'
        {
            continue;
        }
        let mut end = i + 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let mut next = end;
        loop {
            while next < bytes.len() && bytes[next] == b' ' {
                next += 1;
            }
            if next < bytes.len() && bytes[next] == b'[' {
                while next < bytes.len() && bytes[next] != b']' {
                    next += 1;
                }
                if next < bytes.len() {
                    next += 1;
                }
            } else {
                break;
            }
        }
        if next < bytes.len() && (bytes[next] == b'=' || bytes[next] == b';') {
            return Some(trimmed[i..end].to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> GenCtx {
        GenCtx::default()
    }

    #[test]
    fn test_sanitize_ident() {
        let backend = CBackend::new();
        assert_eq!(backend.sanitize_ident("hello"), "hello");
        assert_eq!(backend.sanitize_ident("foo_bar"), "foo_bar");
        assert_eq!(backend.sanitize_ident("msg"), "msg");
    }

    #[test]
    fn test_emit_header() {
        let backend = CBackend::new();
        let header = backend.emit_header();
        assert!(header.contains("Generated by loc"));
        assert!(header.contains("#include <stdio.h>"));
    }

    #[test]
    fn test_emit_instruction_const_int() {
        let backend = CBackend::new();
        let result = backend.emit_instruction("    %r1 = const.int 42", "test", &mut ctx());
        assert!(result.is_ok());
        assert!(result.unwrap().contains("int32_t r1 = 42"));
    }

    #[test]
    fn test_emit_instruction_add() {
        let backend = CBackend::new();
        let mut c = ctx();
        c.values.insert("r1".into(), CType::I32);
        c.values.insert("r2".into(), CType::I32);
        let result = backend.emit_instruction("    %r3 = add %r1, %r2", "test", &mut c);
        assert!(result.is_ok());
        assert!(result.unwrap().contains("int32_t r3 = r1 + r2"));
    }

    #[test]
    fn test_emit_instruction_call() {
        let backend = CBackend::new();
        let mut ctx = ctx();
        ctx.values.insert("r1".to_string(), CType::I64);
        let result = backend.emit_instruction("    %r2 = call %print(%r1)", "test", &mut ctx);
        assert!(result.is_ok());
        assert!(result.unwrap().contains("printf"));
    }

    #[test]
    fn test_emit_instruction_ret() {
        let backend = CBackend::new();
        let result = backend.emit_instruction("    ret %r1", "test", &mut ctx());
        assert!(result.is_ok());
        assert!(result.unwrap().contains("return r1"));
    }

    #[test]
    fn test_emit_instruction_ret_unit() {
        let backend = CBackend::new();
        let result = backend.emit_instruction("    ret unit", "test", &mut ctx());
        assert!(result.is_ok());
        assert!(result.unwrap().contains("return;"));
    }

    #[test]
    fn test_parse_fn_header_with_function_param() {
        let mut ctx = GenCtx::default();
        let (name, sig) = parse_fn_header(
            &mut ctx,
            "fn apply : (fn(i32, i32) -> i32 symbol_3, i32 symbol_1) -> i32",
        )
        .expect("header");
        assert_eq!(name, "apply");
        assert_eq!(sig.params.len(), 2);
        assert_eq!(sig.params[0].1, "symbol_3");
        assert_eq!(
            sig.params[0].0,
            CType::Function(vec![CType::I32, CType::I32], Box::new(CType::I32))
        );
        assert_eq!(sig.ret, CType::I32);
    }

    #[test]
    fn test_declared_register() {
        assert_eq!(declared_register("    int32_t r1 = 0;").as_deref(), Some("r1"));
        assert_eq!(declared_register("    const char* r2 = \"x\";").as_deref(), Some("r2"));
        assert_eq!(declared_register("    int64_t r3;").as_deref(), Some("r3"));
        assert_eq!(declared_register("    int64_t r4[8];").as_deref(), Some("r4"));
        assert_eq!(declared_register("    r1 = r2;"), None);
        assert_eq!(declared_register("    if (r1) goto L1;"), None);
        assert_eq!(declared_register("    printf(\"%d\", r1);"), None);
    }

    #[test]
    fn test_instrument_roots() {
        let body = "    entry:\n\n    int32_t r1 = 0;\n    return;\n}\n";
        let params = vec![(CType::Str, "symbol_1".to_string())];
        let mut values = HashMap::new();
        values.insert("r1".to_string(), CType::I32);
        let out = instrument_roots(body, &params, &HashMap::new(), &values);
        assert!(out.contains("lo_gc_root_begin();"));
        assert!(out.contains("lo_gc_root_add_typed(&symbol_1, LO_MAP_POINTER);"));
        assert!(!out.contains("&r1"));
        assert!(out.contains("lo_gc_root_end();\n    return;"));
        assert!(out.trim_end().ends_with("lo_gc_root_end();\n}"));
    }

    #[test]
    fn test_instrument_roots_struct_fields() {
        let mut structs = HashMap::new();
        structs.insert(
            "Holder".to_string(),
            vec![
                ("text".to_string(), CType::Str),
                ("count".to_string(), CType::I32),
            ],
        );
        let mut values = HashMap::new();
        values.insert("r2".to_string(), CType::Struct("Holder".to_string()));
        let body = "    entry:\n\n    Holder r2 = {0};\n    return;\n}\n";
        let out = instrument_roots(body, &[], &structs, &values);
        assert!(out.contains("lo_gc_root_add_typed(&r2.text, LO_MAP_POINTER);"));
        assert!(!out.contains("&r2.count"));
    }
}

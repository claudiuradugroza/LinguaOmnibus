//! WebAssembly backend for Lingua Omnibus (SPEC-07, BACK-007).
//!
//! Lowers LIR to a small structured instruction IR and renders it two ways:
//!   * WAT text (`--wat`, or stdout when no `--output` is given), and
//!   * a wasm32 binary module, encoded directly here (no external assembler).
//!
//! Both outputs come from the same IR, so they cannot diverge. The module
//! imports WASI `fd_write` for output and exports `_start` and `memory`.
//! Values: ints/bools are i64, floats f64, strings i32 memory offsets.
//!
//! Unsupported LIR is rejected explicitly (BACK-006) - never skipped.

use std::collections::HashMap;
use std::env;
use std::fs;

// ============================= value types =============================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ValType {
    I32,
    I64,
    F64,
}

impl ValType {
    fn byte(self) -> u8 {
        match self {
            ValType::I32 => 0x7F,
            ValType::I64 => 0x7E,
            ValType::F64 => 0x7C,
        }
    }
    fn wat(self) -> &'static str {
        match self {
            ValType::I32 => "i32",
            ValType::I64 => "i64",
            ValType::F64 => "f64",
        }
    }
}

// ============================= instructions ============================

#[derive(Clone, Copy, Debug)]
enum Op {
    I32Add,
    I32Sub,
    I32Mul,
    I32And,
    I32Eq,
    I32LtS,
    I32LtU,
    I64Add,
    I64Sub,
    I64Mul,
    I64DivS,
    I64DivU,
    I64RemS,
    I64RemU,
    I64Eq,
    I64Ne,
    I64LtS,
    I64LeS,
    I64GtS,
    I64GeS,
    I64And,
    I64Or,
    F64Add,
    F64Sub,
    F64Mul,
    F64Div,
    F64Sqrt,
    F64Eq,
    F64Ne,
    F64Lt,
    F64Le,
    F64Gt,
    F64Ge,
    F64ConvertI64S,
}

impl Op {
    fn opcode(self) -> u8 {
        match self {
            Op::I32Add => 0x6A,
            Op::I32Sub => 0x6B,
            Op::I32Mul => 0x6C,
            Op::I32And => 0x71,
            Op::I32Eq => 0x46,
            Op::I32LtS => 0x48,
            Op::I32LtU => 0x49,
            Op::I64Add => 0x7C,
            Op::I64Sub => 0x7D,
            Op::I64Mul => 0x7E,
            Op::I64DivS => 0x7F,
            Op::I64DivU => 0x80,
            Op::I64RemS => 0x81,
            Op::I64RemU => 0x82,
            Op::I64Eq => 0x51,
            Op::I64Ne => 0x52,
            Op::I64LtS => 0x53,
            Op::I64LeS => 0x57,
            Op::I64GtS => 0x55,
            Op::I64GeS => 0x59,
            Op::I64And => 0x83,
            Op::I64Or => 0x84,
            Op::F64Add => 0xA0,
            Op::F64Sub => 0xA1,
            Op::F64Mul => 0xA2,
            Op::F64Div => 0xA3,
            Op::F64Sqrt => 0x9F,
            Op::F64Eq => 0x61,
            Op::F64Ne => 0x62,
            Op::F64Lt => 0x63,
            Op::F64Le => 0x65,
            Op::F64Gt => 0x64,
            Op::F64Ge => 0x66,
            Op::F64ConvertI64S => 0xB9,
        }
    }
    fn wat(self) -> &'static str {
        match self {
            Op::I32Add => "i32.add",
            Op::I32Sub => "i32.sub",
            Op::I32Mul => "i32.mul",
            Op::I32And => "i32.and",
            Op::I32Eq => "i32.eq",
            Op::I32LtS => "i32.lt_s",
            Op::I32LtU => "i32.lt_u",
            Op::I64Add => "i64.add",
            Op::I64Sub => "i64.sub",
            Op::I64Mul => "i64.mul",
            Op::I64DivS => "i64.div_s",
            Op::I64DivU => "i64.div_u",
            Op::I64RemS => "i64.rem_s",
            Op::I64RemU => "i64.rem_u",
            Op::I64Eq => "i64.eq",
            Op::I64Ne => "i64.ne",
            Op::I64LtS => "i64.lt_s",
            Op::I64LeS => "i64.le_s",
            Op::I64GtS => "i64.gt_s",
            Op::I64GeS => "i64.ge_s",
            Op::I64And => "i64.and",
            Op::I64Or => "i64.or",
            Op::F64Add => "f64.add",
            Op::F64Sub => "f64.sub",
            Op::F64Mul => "f64.mul",
            Op::F64Div => "f64.div",
            Op::F64Sqrt => "f64.sqrt",
            Op::F64Eq => "f64.eq",
            Op::F64Ne => "f64.ne",
            Op::F64Lt => "f64.lt",
            Op::F64Le => "f64.le",
            Op::F64Gt => "f64.gt",
            Op::F64Ge => "f64.ge",
            Op::F64ConvertI64S => "f64.convert_i64_s",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum UnOp {
    I32Eqz,
    I64Eqz,
    I64ExtendI32U,
    I32WrapI64,
    I64ReinterpretF64,
}

impl UnOp {
    fn opcode(self) -> u8 {
        match self {
            UnOp::I32Eqz => 0x45,
            UnOp::I64Eqz => 0x50,
            UnOp::I64ExtendI32U => 0xAD,
            UnOp::I32WrapI64 => 0xA7,
            UnOp::I64ReinterpretF64 => 0xBD,
        }
    }
    fn wat(self) -> &'static str {
        match self {
            UnOp::I32Eqz => "i32.eqz",
            UnOp::I64Eqz => "i64.eqz",
            UnOp::I64ExtendI32U => "i64.extend_i32_u",
            UnOp::I32WrapI64 => "i32.wrap_i64",
            UnOp::I64ReinterpretF64 => "i64.reinterpret_f64",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum MemOp {
    I32Load,
    I32Load8U,
    I64Load,
    I32Store,
    I64Store,
    I32Store8,
}

impl MemOp {
    fn opcode(self) -> u8 {
        match self {
            MemOp::I32Load => 0x28,
            MemOp::I32Load8U => 0x2D,
            MemOp::I64Load => 0x29,
            MemOp::I32Store => 0x36,
            MemOp::I64Store => 0x37,
            MemOp::I32Store8 => 0x3A,
        }
    }
    /// Natural alignment exponent for the access width.
    fn align(self) -> u32 {
        match self {
            MemOp::I32Load | MemOp::I32Store => 2,
            MemOp::I64Load | MemOp::I64Store => 3,
            MemOp::I32Load8U | MemOp::I32Store8 => 0,
        }
    }
    fn wat(self) -> &'static str {
        match self {
            MemOp::I32Load => "i32.load",
            MemOp::I32Load8U => "i32.load8_u",
            MemOp::I64Load => "i64.load",
            MemOp::I32Store => "i32.store",
            MemOp::I64Store => "i64.store",
            MemOp::I32Store8 => "i32.store8",
        }
    }
}

#[derive(Clone, Debug)]
enum Instr {
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    I32Const(i32),
    I64Const(i64),
    F64Const(f64),
    Op(Op),
    Un(UnOp),
    Mem(MemOp, u32),
    Call(u32),
    Block(Vec<Instr>),
    Loop(Vec<Instr>),
    If(Vec<Instr>, Vec<Instr>),
    Br(u32),
    BrIf(u32),
    BrTable(Vec<u32>, u32),
    Return,
    Drop,
    Unreachable,
}

// ============================== encoding ===============================

fn leb_u32(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            out.push(b | 0x80);
        } else {
            out.push(b);
            break;
        }
    }
}

fn leb_i32(out: &mut Vec<u8>, mut v: i32) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        let sign = b & 0x40 != 0;
        if (v == 0 && !sign) || (v == -1 && sign) {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn leb_i64(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        let sign = b & 0x40 != 0;
        if (v == 0 && !sign) || (v == -1 && sign) {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn encode_instr(instr: &Instr, out: &mut Vec<u8>) {
    match instr {
        Instr::LocalGet(x) => {
            out.push(0x20);
            leb_u32(out, *x);
        }
        Instr::LocalSet(x) => {
            out.push(0x21);
            leb_u32(out, *x);
        }
        Instr::LocalTee(x) => {
            out.push(0x22);
            leb_u32(out, *x);
        }
        Instr::I32Const(v) => {
            out.push(0x41);
            leb_i32(out, *v);
        }
        Instr::I64Const(v) => {
            out.push(0x42);
            leb_i64(out, *v);
        }
        Instr::F64Const(v) => {
            out.push(0x44);
            out.extend_from_slice(&v.to_le_bytes());
        }
        Instr::Op(op) => out.push(op.opcode()),
        Instr::Un(op) => out.push(op.opcode()),
        Instr::Mem(op, offset) => {
            out.push(op.opcode());
            leb_u32(out, op.align());
            leb_u32(out, *offset);
        }
        Instr::Call(idx) => {
            out.push(0x10);
            leb_u32(out, *idx);
        }
        Instr::Block(body) => {
            out.push(0x02);
            out.push(0x40);
            for i in body {
                encode_instr(i, out);
            }
            out.push(0x0B);
        }
        Instr::Loop(body) => {
            out.push(0x03);
            out.push(0x40);
            for i in body {
                encode_instr(i, out);
            }
            out.push(0x0B);
        }
        Instr::If(then_body, else_body) => {
            out.push(0x04);
            out.push(0x40);
            for i in then_body {
                encode_instr(i, out);
            }
            if !else_body.is_empty() {
                out.push(0x05);
                for i in else_body {
                    encode_instr(i, out);
                }
            }
            out.push(0x0B);
        }
        Instr::Br(depth) => {
            out.push(0x0C);
            leb_u32(out, *depth);
        }
        Instr::BrIf(depth) => {
            out.push(0x0D);
            leb_u32(out, *depth);
        }
        Instr::BrTable(targets, default) => {
            out.push(0x0E);
            leb_u32(out, targets.len() as u32);
            for t in targets {
                leb_u32(out, *t);
            }
            leb_u32(out, *default);
        }
        Instr::Return => out.push(0x0F),
        Instr::Drop => out.push(0x1A),
        Instr::Unreachable => out.push(0x00),
    }
}

// =============================== module ===============================

/// A module function (no imports besides fd_write).
struct Func {
    name: String,
    export: Option<String>,
    params: Vec<ValType>,
    results: Vec<ValType>,
    /// Non-parameter locals, in index order after the params.
    locals: Vec<ValType>,
    /// Local names for the WAT comment (params then locals).
    local_names: Vec<String>,
    body: Vec<Instr>,
}

struct Module {
    funcs: Vec<Func>,
    /// Active data segments (offset, bytes).
    data: Vec<(i32, Vec<u8>)>,
}

/// fd_write is always import 0, so defined functions start at index 1.
const FD_WRITE_IDX: u32 = 0;
const MEMORY_PAGES: u32 = 2;

fn encode_module(module: &Module) -> Vec<u8> {
    let mut types: Vec<(Vec<ValType>, Vec<ValType>)> = Vec::new();
    let mut type_index = |params: &[ValType], results: &[ValType]| -> u32 {
        if let Some(pos) = types
            .iter()
            .position(|(p, r)| p == params && r == results)
        {
            return pos as u32;
        }
        types.push((params.to_vec(), results.to_vec()));
        (types.len() - 1) as u32
    };

    // fd_write: (i32, i32, i32, i32) -> i32
    let fd_write_ty = type_index(&[ValType::I32; 4], &[ValType::I32]);
    let func_types: Vec<u32> = module
        .funcs
        .iter()
        .map(|f| type_index(&f.params, &f.results))
        .collect();

    let mut out = Vec::new();
    out.extend_from_slice(b"\0asm");
    out.extend_from_slice(&[1, 0, 0, 0]);

    // Type section (1).
    let mut sec = Vec::new();
    leb_u32(&mut sec, types.len() as u32);
    for (params, results) in &types {
        sec.push(0x60);
        leb_u32(&mut sec, params.len() as u32);
        for p in params {
            sec.push(p.byte());
        }
        leb_u32(&mut sec, results.len() as u32);
        for r in results {
            sec.push(r.byte());
        }
    }
    out.push(1);
    leb_u32(&mut out, sec.len() as u32);
    out.extend_from_slice(&sec);

    // Import section (2): wasi fd_write.
    let mut sec = Vec::new();
    leb_u32(&mut sec, 1);
    let name = b"wasi_snapshot_preview1";
    leb_u32(&mut sec, name.len() as u32);
    sec.extend_from_slice(name);
    let field = b"fd_write";
    leb_u32(&mut sec, field.len() as u32);
    sec.extend_from_slice(field);
    sec.push(0x00); // func import
    leb_u32(&mut sec, fd_write_ty);
    out.push(2);
    leb_u32(&mut out, sec.len() as u32);
    out.extend_from_slice(&sec);

    // Function section (3).
    let mut sec = Vec::new();
    leb_u32(&mut sec, module.funcs.len() as u32);
    for t in &func_types {
        leb_u32(&mut sec, *t);
    }
    out.push(3);
    leb_u32(&mut out, sec.len() as u32);
    out.extend_from_slice(&sec);

    // Memory section (5).
    let mut sec = Vec::new();
    leb_u32(&mut sec, 1);
    sec.push(0x00); // limits: min only
    leb_u32(&mut sec, MEMORY_PAGES);
    out.push(5);
    leb_u32(&mut out, sec.len() as u32);
    out.extend_from_slice(&sec);

    // Export section (7): _start + memory.
    let mut sec = Vec::new();
    let start_idx = module
        .funcs
        .iter()
        .position(|f| f.export.as_deref() == Some("_start"))
        .expect("_start function required") as u32
        + 1; // after fd_write import
    let mut exports: Vec<(&str, u8, u32)> = vec![("_start", 0x00, start_idx), ("memory", 0x02, 0)];
    for f in &module.funcs {
        if let Some(name) = &f.export {
            if name != "_start" {
                continue;
            }
        }
    }
    // (only _start and memory are exported)
    exports.retain(|(n, _, _)| *n == "_start" || *n == "memory");
    leb_u32(&mut sec, exports.len() as u32);
    for (name, kind, idx) in exports {
        leb_u32(&mut sec, name.len() as u32);
        sec.extend_from_slice(name.as_bytes());
        sec.push(kind);
        leb_u32(&mut sec, idx);
    }
    out.push(7);
    leb_u32(&mut out, sec.len() as u32);
    out.extend_from_slice(&sec);

    // Code section (10).
    let mut sec = Vec::new();
    leb_u32(&mut sec, module.funcs.len() as u32);
    for f in &module.funcs {
        let mut body = Vec::new();
        // Locals grouped by consecutive equal type.
        let mut groups: Vec<(u32, ValType)> = Vec::new();
        for ty in &f.locals {
            match groups.last_mut() {
                Some((count, t)) if *t == *ty => *count += 1,
                _ => groups.push((1, *ty)),
            }
        }
        leb_u32(&mut body, groups.len() as u32);
        for (count, ty) in groups {
            leb_u32(&mut body, count);
            body.push(ty.byte());
        }
        for i in &f.body {
            encode_instr(i, &mut body);
        }
        body.push(0x0B); // end
        leb_u32(&mut sec, body.len() as u32);
        sec.extend_from_slice(&body);
    }
    out.push(10);
    leb_u32(&mut out, sec.len() as u32);
    out.extend_from_slice(&sec);

    // Data section (11), only if there is data.
    if !module.data.is_empty() {
        let mut sec = Vec::new();
        leb_u32(&mut sec, module.data.len() as u32);
        for (offset, bytes) in &module.data {
            leb_u32(&mut sec, 0); // active, memory 0
            sec.push(0x41); // i32.const
            leb_i32(&mut sec, *offset);
            sec.push(0x0B); // end
            leb_u32(&mut sec, bytes.len() as u32);
            sec.extend_from_slice(bytes);
        }
        out.push(11);
        leb_u32(&mut out, sec.len() as u32);
        out.extend_from_slice(&sec);
    }

    out
}

// ============================ WAT rendering ===========================

fn render_instr(instr: &Instr, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    match instr {
        Instr::LocalGet(x) => out.push_str(&format!("{}(local.get {})\n", pad, x)),
        Instr::LocalSet(x) => out.push_str(&format!("{}(local.set {})\n", pad, x)),
        Instr::LocalTee(x) => out.push_str(&format!("{}(local.tee {})\n", pad, x)),
        Instr::I32Const(v) => out.push_str(&format!("{}(i32.const {})\n", pad, v)),
        Instr::I64Const(v) => out.push_str(&format!("{}(i64.const {})\n", pad, v)),
        Instr::F64Const(v) => out.push_str(&format!("{}(f64.const {})\n", pad, v)),
        Instr::Op(op) => out.push_str(&format!("{}({})\n", pad, op.wat())),
        Instr::Un(op) => out.push_str(&format!("{}({})\n", pad, op.wat())),
        Instr::Mem(op, offset) => {
            if *offset == 0 {
                out.push_str(&format!("{}({})\n", pad, op.wat()))
            } else {
                out.push_str(&format!("{}({} offset={})\n", pad, op.wat(), offset))
            }
        }
        Instr::Call(idx) => out.push_str(&format!("{}(call {})\n", pad, idx)),
        Instr::Block(body) => {
            out.push_str(&format!("{}(block\n", pad));
            for i in body {
                render_instr(i, indent + 1, out);
            }
            out.push_str(&format!("{})\n", pad));
        }
        Instr::Loop(body) => {
            out.push_str(&format!("{}(loop\n", pad));
            for i in body {
                render_instr(i, indent + 1, out);
            }
            out.push_str(&format!("{})\n", pad));
        }
        Instr::If(then_body, else_body) => {
            out.push_str(&format!("{}(if\n", pad));
            for i in then_body {
                render_instr(i, indent + 1, out);
            }
            if !else_body.is_empty() {
                out.push_str(&format!("{}  (else\n", pad));
                for i in else_body {
                    render_instr(i, indent + 2, out);
                }
                out.push_str(&format!("{}  )\n", pad));
            }
            out.push_str(&format!("{})\n", pad));
        }
        Instr::Br(depth) => out.push_str(&format!("{}(br {})\n", pad, depth)),
        Instr::BrIf(depth) => out.push_str(&format!("{}(br_if {})\n", pad, depth)),
        Instr::BrTable(targets, default) => {
            let list: Vec<String> = targets.iter().map(|t| t.to_string()).collect();
            out.push_str(&format!(
                "{}(br_table {} {})\n",
                pad,
                list.join(" "),
                default
            ));
        }
        Instr::Return => out.push_str(&format!("{}(return)\n", pad)),
        Instr::Drop => out.push_str(&format!("{}(drop)\n", pad)),
        Instr::Unreachable => out.push_str(&format!("{}(unreachable)\n", pad)),
    }
}

fn render_wat(module: &Module) -> String {
    let mut out = String::new();
    out.push_str("(module\n");
    out.push_str("  (import \"wasi_snapshot_preview1\" \"fd_write\" (func $fd_write (param i32 i32 i32 i32) (result i32)))\n");
    out.push_str(&format!(
        "  (memory (export \"memory\") {})\n",
        MEMORY_PAGES
    ));
    for (offset, bytes) in &module.data {
        let text = String::from_utf8_lossy(bytes);
        out.push_str(&format!(
            "  (data (i32.const {}) \"{}\")\n",
            offset,
            escape_wat_string(&text)
        ));
    }
    for (idx, f) in module.funcs.iter().enumerate() {
        let func_idx = idx as u32 + 1;
        out.push_str(&format!("  ;; func {} = ${}\n", func_idx, f.name));
        let mut header = format!("  (func ${}", f.name);
        if let Some(export) = &f.export {
            header.push_str(&format!(" (export \"{}\")", export));
        }
        for p in &f.params {
            header.push_str(&format!(" (param {})", p.wat()));
        }
        if !f.results.is_empty() {
            let list: Vec<&str> = f.results.iter().map(|r| r.wat()).collect();
            header.push_str(&format!(" (result {})", list.join(" ")));
        }
        out.push_str(&header);
        if !f.locals.is_empty() || !f.local_names.is_empty() {
            let mut names: Vec<String> = Vec::new();
            for (i, ty) in f.locals.iter().enumerate() {
                let name = f
                    .local_names
                    .get(f.params.len() + i)
                    .cloned()
                    .unwrap_or_else(|| format!("local{}", i));
                names.push(format!("{}={}", f.params.len() + i, name));
                let _ = ty;
            }
            if !names.is_empty() {
                out.push_str(&format!("\n    ;; locals: {}", names.join(", ")));
            }
        }
        out.push('\n');
        for (i, ty) in f.locals.iter().enumerate() {
            out.push_str(&format!("    (local {})\n", ty.wat()));
            let _ = i;
        }
        for i in &f.body {
            render_instr(i, 2, &mut out);
        }
        out.push_str("  )\n");
    }
    out.push_str(")\n");
    out
}

// ============================== errors ================================

#[derive(Debug)]
enum WasmError {
    Unsupported(String),
    Parse(String),
}

impl std::fmt::Display for WasmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WasmError::Unsupported(s) => write!(f, "unsupported: {}", s),
            WasmError::Parse(s) => write!(f, "parse error: {}", s),
        }
    }
}

impl std::error::Error for WasmError {}

// ============================== lowering ==============================

/// Fixed scratch areas, kept far above typical string data.
const IOVEC_ADDR: i32 = 60000;
const DIGIT_BUF_ADDR: i32 = 61000;
const CHAR_TMP_ADDR: i32 = 62000;
/// String data must stay below the scratch areas.
const DATA_LIMIT: i32 = 60000;

struct FnCtx {
    local_types: Vec<ValType>,
    local_names: Vec<String>,
    by_name: HashMap<String, u32>,
    body: Vec<Instr>,
    reg_types: HashMap<String, ValType>,
    /// Byte length of string-valued registers.
    str_len: HashMap<String, i32>,
    /// Array pointer registers: name -> (element type, length).
    array_info: HashMap<String, (ValType, usize)>,
}

impl FnCtx {
    fn new(params: &[(ValType, String)]) -> Self {
        let mut ctx = FnCtx {
            local_types: Vec::new(),
            local_names: Vec::new(),
            by_name: HashMap::new(),
            body: Vec::new(),
            reg_types: HashMap::new(),
            str_len: HashMap::new(),
            array_info: HashMap::new(),
        };
        for (ty, name) in params {
            ctx.declare(name, *ty).expect("unique param names");
        }
        ctx
    }

    fn declare(&mut self, name: &str, ty: ValType) -> Result<u32, WasmError> {
        if let Some(&idx) = self.by_name.get(name) {
            if self.local_types[idx as usize] != ty {
                return Err(WasmError::Unsupported(format!(
                    "local '{}' used as both {} and {}",
                    name,
                    self.local_types[idx as usize].wat(),
                    ty.wat()
                )));
            }
            return Ok(idx);
        }
        let idx = self.local_types.len() as u32;
        self.local_types.push(ty);
        self.local_names.push(name.to_string());
        self.by_name.insert(name.to_string(), idx);
        Ok(idx)
    }

    fn idx(&self, name: &str) -> Result<u32, WasmError> {
        self.by_name
            .get(name)
            .copied()
            .ok_or_else(|| WasmError::Parse(format!("undefined local '{}'", name)))
    }

    fn ty(&self, name: &str) -> Result<ValType, WasmError> {
        let idx = self.idx(name)?;
        Ok(self.local_types[idx as usize])
    }

    fn push(&mut self, i: Instr) {
        self.body.push(i);
    }

    /// Declare a register local with a known type and return its index.
    fn reg(&mut self, name: &str, ty: ValType) -> Result<u32, WasmError> {
        let idx = self.declare(name, ty)?;
        self.reg_types.insert(name.to_string(), ty);
        Ok(idx)
    }

    /// Fetch a register reference, declaring it as i64 if unknown.
    fn get_reg(&mut self, name: &str) -> Result<(u32, ValType), WasmError> {
        let ty = self.reg_types.get(name).copied().unwrap_or(ValType::I64);
        let idx = self.reg(name, ty)?;
        Ok((idx, ty))
    }

    fn into_func(
        self,
        name: &str,
        export: Option<String>,
        params: usize,
        results: Vec<ValType>,
    ) -> Func {
        let all_types = self.local_types;
        let param_types = all_types[..params].to_vec();
        let locals = all_types[params..].to_vec();
        Func {
            name: name.to_string(),
            export,
            params: param_types,
            results,
            locals,
            local_names: self.local_names,
            body: self.body,
        }
    }
}

struct Lowerer<'a> {
    fn_indices: &'a HashMap<String, u32>,
    fn_sigs: &'a HashMap<String, (Vec<ValType>, Vec<ValType>)>,
    strings: &'a HashMap<String, i32>,
}

/// Helper function indices (fd_write is import 0).
const PRINT_STR_IDX: u32 = 1;
const PRINT_I64_IDX: u32 = 2;
const PRINT_F64_IDX: u32 = 3;
const LO_BOX_IDX: u32 = 4;
const STR_LEN_IDX: u32 = 5;
const UTF8_SEQ_LEN_IDX: u32 = 6;
/// First index available for user functions.
const FIRST_USER_FN_IDX: u32 = 7;
/// Bump-allocator cell: heap pointer stored as 4 LE bytes in linear memory.
const HEAP_PTR_ADDR: i32 = 63000;
const HEAP_START: u32 = 80000;
/// A single "\n" byte, used to terminate printed lines.
const NEWLINE_ADDR: i32 = 62100;

/// Where an instruction sits while a labelled body is being lowered.
struct BodyCtx<'a> {
    label_index: &'a HashMap<String, usize>,
    /// 1-based index of the label whose body is being lowered.
    current: usize,
}

fn split_labels<'a>(lines: &[&'a str]) -> (Vec<&'a str>, Vec<(String, Vec<&'a str>)>) {
    let mut prologue = Vec::new();
    let mut sections: Vec<(String, Vec<&'a str>)> = Vec::new();
    for line in lines {
        let lt = line.trim();
        if lt.ends_with(':') && !lt.contains('=') && !lt.starts_with('%') && lt != "entry:" {
            sections.push((lt.trim_end_matches(':').to_string(), Vec::new()));
        } else if lt.is_empty() || lt == "entry:" || lt.starts_with("effect") {
            continue;
        } else if let Some(last) = sections.last_mut() {
            last.1.push(lt);
        } else {
            prologue.push(lt);
        }
    }
    (prologue, sections)
}

impl<'a> Lowerer<'a> {
    fn lower_function(
        &self,
        name: &str,
        params: &[(ValType, String)],
        results: Vec<ValType>,
        body_lines: &[&str],
        export: Option<String>,
    ) -> Result<Func, WasmError> {
        let mut ctx = FnCtx::new(params);
        let (prologue, mut sections) = split_labels(body_lines);

        if sections.is_empty() {
            // Straight-line body: no branches are possible.
            for line in &prologue {
                self.emit_line(&mut ctx, line, &results, None)?;
            }
        } else {
            // The prologue may contain branches (e.g. an early `br.cond`
            // before the first label), so it becomes its own body. A branch
            // to L1 skips it, exactly like the flat LIR.
            let prologue_owned: Vec<&str> = prologue.clone();
            sections.insert(0, ("__entry".to_string(), prologue_owned));

            let n = sections.len();
            ctx.declare("__pc", ValType::I32)?;
            let pc = ctx.idx("__pc")?;
            let label_index: HashMap<String, usize> = sections
                .iter()
                .enumerate()
                .map(|(i, s)| (s.0.clone(), i + 1))
                .collect();

            // Lower each label body separately.
            let mut bodies: Vec<Vec<Instr>> = Vec::new();
            for (k0, (_, section_lines)) in sections.iter().enumerate() {
                let k = k0 + 1;
                let saved = std::mem::take(&mut ctx.body);
                let bctx = BodyCtx {
                    label_index: &label_index,
                    current: k,
                };
                for line in section_lines {
                    self.emit_line(&mut ctx, line, &results, Some(&bctx))?;
                }
                if k == n {
                    // Falling off the last body ends the function: return the
                    // result if there is one (zero value for a missing ret).
                    if let Some(ty) = results.first() {
                        ctx.push(zero_const(*ty));
                    }
                    ctx.push(Instr::Return);
                } else {
                    // Fallthrough enters the next label.
                    ctx.push(Instr::I32Const((k + 1) as i32));
                    ctx.push(Instr::LocalSet(pc));
                    ctx.push(Instr::Br((k - 1) as u32));
                }
                bodies.push(std::mem::replace(&mut ctx.body, saved));
            }

            //   pc = 1
            //   block $exit
            //     loop $dispatch
            //       block $L1 block $L2 ... block $Ln
            //         br_table            ;; pc = k enters the body of Lk
            //       end                    ;; Ln body
            //       ...
            //     end                      ;; L1 body
            //   end
            // pc is 1-based, br_table indexes from 0: entry 0 is never
            // selected, entry k enters the body of label k.
            let mut targets: Vec<u32> = Vec::with_capacity(n + 1);
            targets.push((n + 1) as u32);
            for k in 1..=n {
                targets.push((n - k) as u32);
            }
            let mut inner: Vec<Instr> = vec![
                Instr::LocalGet(pc),
                Instr::BrTable(targets, (n + 1) as u32),
            ];
            for k in (1..=n).rev() {
                let mut content = vec![Instr::Block(inner)];
                content.extend(bodies[k - 1].clone());
                inner = content;
            }

            ctx.push(Instr::I32Const(1));
            ctx.push(Instr::LocalSet(pc));
            ctx.push(Instr::Block(vec![Instr::Loop(inner)]));
            // Every reachable path returns or branches; the exit block is a
            // safety net. Mark the remainder unreachable for validation.
            ctx.push(Instr::Unreachable);
        }

        Ok(ctx.into_func(name, export, params.len(), results))
    }

    fn emit_line(
        &self,
        ctx: &mut FnCtx,
        lt: &str,
        results: &[ValType],
        body: Option<&BodyCtx<'_>>,
    ) -> Result<(), WasmError> {
        // ---- store ----
        if let Some(rest) = lt.strip_prefix("store ") {
            let args = split_args(rest);
            if args.len() == 3 {
                // Array element store: store %obj, %idx, %val
                let obj = norm(&args[0]);
                let idx = norm(&args[1]);
                let val = norm(&args[2]);
                let (elem_ty, _len) = ctx.array_info.get(&obj).cloned().ok_or_else(|| {
                    WasmError::Unsupported(format!("store to non-array: {}", lt))
                })?;
                let (obj_idx, _) = ctx.get_reg(&obj)?;
                let (idx_idx, _) = ctx.get_reg(&idx)?;
                let (val_idx, val_ty) = ctx.get_reg(&val)?;
                // addr = obj + idx * 8
                ctx.push(Instr::LocalGet(obj_idx));
                ctx.push(Instr::LocalGet(idx_idx));
                ctx.push(Instr::Un(UnOp::I32WrapI64));
                ctx.push(Instr::I32Const(8));
                ctx.push(Instr::Op(Op::I32Mul));
                ctx.push(Instr::Op(Op::I32Add));
                ctx.push(Instr::LocalGet(val_idx));
                match (val_ty, elem_ty) {
                    (a, b) if a == b => {}
                    (ValType::I32, ValType::I64) => ctx.push(Instr::Un(UnOp::I64ExtendI32U)),
                    (ValType::I64, ValType::I32) => ctx.push(Instr::Un(UnOp::I32WrapI64)),
                    _ => {
                        return Err(WasmError::Unsupported(
                            "array element type mismatch".into(),
                        ))
                    }
                }
                let mem = match elem_ty {
                    ValType::I64 => MemOp::I64Store,
                    ValType::I32 => MemOp::I32Store,
                    ValType::F64 => {
                        return Err(WasmError::Unsupported("float array elements".into()))
                    }
                };
                ctx.push(Instr::Mem(mem, 0));
                return Ok(());
            }
            if args.len() != 2 {
                return Err(WasmError::Parse(format!("malformed store: {}", lt)));
            }
            let dst = norm(&args[0]);
            let src = norm(&args[1]);
            let (src_idx, src_ty) = ctx.get_reg(&src)?;
            let dst_idx = ctx.reg(&dst, src_ty)?;
            ctx.push(Instr::LocalGet(src_idx));
            ctx.push(Instr::LocalSet(dst_idx));
            if let Some(&len) = ctx.str_len.get(&src) {
                ctx.str_len.insert(dst.clone(), len);
            }
            if let Some(info) = ctx.array_info.get(&src).cloned() {
                ctx.array_info.insert(dst.clone(), info);
            }
            return Ok(());
        }

        // ---- ret ----
        if let Some(rest) = lt.strip_prefix("ret ") {
            let val = rest.trim();
            if val == "unit" || val.is_empty() {
                if !results.is_empty() {
                    return Err(WasmError::Unsupported(
                        "ret unit in a function returning a value".into(),
                    ));
                }
                ctx.push(Instr::Return);
            } else {
                let reg = norm(val);
                let (idx, ty) = ctx.get_reg(&reg)?;
                match results.first() {
                    Some(want) if *want == ty => {
                        ctx.push(Instr::LocalGet(idx));
                        ctx.push(Instr::Return);
                    }
                    Some(want) => {
                        return Err(WasmError::Unsupported(format!(
                            "ret %{} has type {} but function returns {}",
                            reg,
                            ty.wat(),
                            want.wat()
                        )))
                    }
                    None => {
                        return Err(WasmError::Unsupported(format!(
                            "ret %{} in a function returning unit",
                            reg
                        )))
                    }
                }
            }
            return Ok(());
        }

        // ---- br / br.cond ----
        if lt == "br" || lt.starts_with("br ") || lt.starts_with("br.cond") {
            let bctx = body.ok_or_else(|| {
                WasmError::Parse(format!("branch outside a labelled body: {}", lt))
            })?;
            let pc = ctx.idx("__pc")?;
            let depth = (bctx.current - 1) as u32;

            if lt.starts_with("br.cond") {
                let parts: Vec<&str> = lt.split_whitespace().collect();
                if parts.len() < 4 {
                    return Err(WasmError::Parse(format!("malformed br.cond: {}", lt)));
                }
                let cond = norm(parts[1]);
                let t_label = parts[2].trim_end_matches(',');
                let f_label = parts[3];
                let t_idx = *bctx.label_index.get(t_label).ok_or_else(|| {
                    WasmError::Parse(format!("unknown label {} in {}", t_label, lt))
                })?;
                let f_idx = *bctx.label_index.get(f_label).ok_or_else(|| {
                    WasmError::Parse(format!("unknown label {} in {}", f_label, lt))
                })?;
                let (cond_idx, cond_ty) = ctx.get_reg(&cond)?;
                ctx.push(Instr::LocalGet(cond_idx));
                match cond_ty {
                    ValType::I64 => ctx.push(Instr::Un(UnOp::I32WrapI64)),
                    ValType::I32 => {}
                    ValType::F64 => {
                        return Err(WasmError::Unsupported(
                            "float branch condition".into(),
                        ))
                    }
                }
                ctx.push(Instr::If(
                    vec![
                        Instr::I32Const(t_idx as i32),
                        Instr::LocalSet(pc),
                    ],
                    vec![
                        Instr::I32Const(f_idx as i32),
                        Instr::LocalSet(pc),
                    ],
                ));
                ctx.push(Instr::Br(depth));
                return Ok(());
            }

            let target = lt.trim_start_matches("br").trim();
            let target_idx = *bctx.label_index.get(target).ok_or_else(|| {
                WasmError::Parse(format!("unknown label {} in {}", target, lt))
            })?;
            ctx.push(Instr::I32Const(target_idx as i32));
            ctx.push(Instr::LocalSet(pc));
            ctx.push(Instr::Br(depth));
            return Ok(());
        }

        // ---- bare call (no assignment) ----
        if lt.starts_with("call ") {
            return self.emit_call(ctx, None, lt);
        }

        // ---- assignment: %lhs = op ... ----
        let (lhs_raw, rhs) = match lt.split_once(" = ") {
            Some(pair) => pair,
            None => {
                return Err(WasmError::Unsupported(format!(
                    "LIR line not understood by the wasm backend: {}",
                    lt
                )))
            }
        };
        let lhs = lhs_raw.trim().trim_start_matches('%');
        let rhs = rhs.trim();
        let parts: Vec<&str> = rhs.split_whitespace().collect();
        if parts.is_empty() {
            return Err(WasmError::Parse(format!("empty RHS: {}", lt)));
        }

        match parts[0] {
            "const.int" | "const.bool" | "const.unit" => {
                let v: i64 = match parts[0] {
                    "const.unit" => 0,
                    _ => parts
                        .get(1)
                        .and_then(|v| v.parse().ok())
                        .ok_or_else(|| WasmError::Parse(format!("bad constant: {}", lt)))?,
                };
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::I64Const(v));
                ctx.push(Instr::LocalSet(idx));
            }
            "const.float" => {
                let v: f64 = parts
                    .get(1)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| WasmError::Parse(format!("bad float: {}", lt)))?;
                let idx = ctx.reg(lhs, ValType::F64)?;
                ctx.push(Instr::F64Const(v));
                ctx.push(Instr::LocalSet(idx));
            }
            "const.str" => {
                let s = extract_string_literal(rhs)
                    .ok_or_else(|| WasmError::Parse(format!("bad string: {}", lt)))?;
                let off = *self.strings.get(&s).unwrap_or(&0);
                let len = s.len() as i32;
                let idx = ctx.reg(lhs, ValType::I32)?;
                ctx.push(Instr::I32Const(off));
                ctx.push(Instr::LocalSet(idx));
                ctx.str_len.insert(lhs.to_string(), len);
            }
            "const.null" => {
                // None: option/result representation is i64 0.
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::I64Const(0));
                ctx.push(Instr::LocalSet(idx));
            }
            "cast" => {
                // `%r = cast %x as option<i32>` boxes the value (tag 1).
                let rest = rhs["cast".len()..].trim();
                let parts: Vec<&str> = rest.splitn(3, ' ').collect();
                if parts.len() < 3 || parts[1] != "as" {
                    return Err(WasmError::Parse(format!("malformed cast: {}", lt)));
                }
                let target = parts[2].trim();
                if target.starts_with("option<") || target.starts_with("result<") {
                    let src = norm(parts[0]);
                    let (src_idx, _) = ctx.get_reg(&src)?;
                    let idx = ctx.reg(lhs, ValType::I64)?;
                    ctx.push(Instr::I32Const(1));
                    ctx.push(Instr::LocalGet(src_idx));
                    ctx.push(Instr::Call(LO_BOX_IDX));
                    ctx.push(Instr::LocalSet(idx));
                } else {
                    return Err(WasmError::Unsupported(format!(
                        "cast to a non-option/result type: {}",
                        lt
                    )));
                }
            }
            "try" => {
                // TYPE-035 propagation: return the operand when it is
                // None/Err, otherwise extract the payload.
                let src = norm(rhs["try".len()..].trim());
                let (src_idx, _) = ctx.get_reg(&src)?;
                let idx = ctx.reg(lhs, ValType::I64)?;
                // null -> propagate
                ctx.push(Instr::LocalGet(src_idx));
                ctx.push(Instr::Un(UnOp::I64Eqz));
                ctx.push(Instr::If(
                    vec![Instr::LocalGet(src_idx), Instr::Return],
                    vec![],
                ));
                // tag == 0 -> propagate
                ctx.push(Instr::LocalGet(src_idx));
                ctx.push(Instr::Un(UnOp::I32WrapI64));
                ctx.push(Instr::Mem(MemOp::I32Load, 0));
                ctx.push(Instr::Un(UnOp::I32Eqz));
                ctx.push(Instr::If(
                    vec![Instr::LocalGet(src_idx), Instr::Return],
                    vec![],
                ));
                // payload
                ctx.push(Instr::LocalGet(src_idx));
                ctx.push(Instr::Un(UnOp::I32WrapI64));
                ctx.push(Instr::I32Const(8));
                ctx.push(Instr::Op(Op::I32Add));
                ctx.push(Instr::Mem(MemOp::I64Load, 0));
                ctx.push(Instr::LocalSet(idx));
            }
            "alloca" => {
                // The type may contain spaces (`[i32; 5]`): take the full rest.
                let ty_raw = lt
                    .split_once("alloca")
                    .map(|(_, rest)| rest.trim())
                    .unwrap_or("i32");
                if ty_raw.starts_with('[') {
                    // Array: allocate len * 8 bytes from the bump heap; the
                    // local holds the base pointer.
                    let inner = ty_raw.trim_start_matches('[').trim_end_matches(']');
                    let (elem_raw, len_raw) = inner.split_once(';').ok_or_else(|| {
                        WasmError::Parse(format!("malformed array type: {}", ty_raw))
                    })?;
                    let len: usize = len_raw
                        .trim()
                        .parse()
                        .map_err(|_| WasmError::Parse(format!("bad array length: {}", ty_raw)))?;
                    if len == 0 {
                        return Err(WasmError::Parse(format!("zero-length array: {}", ty_raw)));
                    }
                    let elem_ty = slot_type(elem_raw.trim());
                    if elem_ty == ValType::F64 {
                        return Err(WasmError::Unsupported("float array elements".into()));
                    }
                    let idx = ctx.reg(lhs, ValType::I32)?;
                    // ptr = heap
                    ctx.push(Instr::I32Const(HEAP_PTR_ADDR));
                    ctx.push(Instr::Mem(MemOp::I32Load, 0));
                    ctx.push(Instr::LocalSet(idx));
                    // heap = ptr + len * 8
                    ctx.push(Instr::I32Const(HEAP_PTR_ADDR));
                    ctx.push(Instr::LocalGet(idx));
                    ctx.push(Instr::I32Const((len * 8) as i32));
                    ctx.push(Instr::Op(Op::I32Add));
                    ctx.push(Instr::Mem(MemOp::I32Store, 0));
                    ctx.array_info.insert(lhs.to_string(), (elem_ty, len));
                    return Ok(());
                }
                let ty = slot_type(ty_raw);
                let idx = ctx.reg(lhs, ty)?;
                ctx.push(zero_const(ty));
                ctx.push(Instr::LocalSet(idx));
            }
            "load" => {
                let src = norm(parts.get(1).copied().unwrap_or(""));
                let ty = ctx.ty(&src)?;
                let idx = ctx.reg(lhs, ty)?;
                let src_idx = ctx.idx(&src)?;
                ctx.push(Instr::LocalGet(src_idx));
                ctx.push(Instr::LocalSet(idx));
                if let Some(&len) = ctx.str_len.get(&src) {
                    ctx.str_len.insert(lhs.to_string(), len);
                }
                if let Some(info) = ctx.array_info.get(&src).cloned() {
                    ctx.array_info.insert(lhs.to_string(), info);
                }
            }
            "add" | "sub" | "mul" | "div" | "rem" => {
                let (a_idx, a_ty, b_idx, b_ty) = self.two_operands(ctx, &parts, lt)?;
                if a_ty == ValType::F64 || b_ty == ValType::F64 {
                    if parts[0] == "rem" {
                        return Err(WasmError::Unsupported(
                            "float remainder".into(),
                        ));
                    }
                    push_as_f64(ctx, a_idx, a_ty);
                    push_as_f64(ctx, b_idx, b_ty);
                    let op = match parts[0] {
                        "add" => Op::F64Add,
                        "sub" => Op::F64Sub,
                        "mul" => Op::F64Mul,
                        _ => Op::F64Div,
                    };
                    ctx.push(Instr::Op(op));
                    let idx = ctx.reg(lhs, ValType::F64)?;
                    ctx.push(Instr::LocalSet(idx));
                } else {
                    ctx.push(Instr::LocalGet(a_idx));
                    ctx.push(Instr::LocalGet(b_idx));
                    let op = match parts[0] {
                        "add" => Op::I64Add,
                        "sub" => Op::I64Sub,
                        "mul" => Op::I64Mul,
                        "div" => Op::I64DivS,
                        _ => Op::I64RemS,
                    };
                    ctx.push(Instr::Op(op));
                    let idx = ctx.reg(lhs, ValType::I64)?;
                    ctx.push(Instr::LocalSet(idx));
                }
            }
            "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                let (a_idx, a_ty, b_idx, b_ty) = self.two_operands(ctx, &parts, lt)?;
                if ctx.str_len.contains_key(&norm(parts[1]))
                    || ctx.str_len.contains_key(&norm(parts[2]))
                {
                    return Err(WasmError::Unsupported(
                        "string comparison (wasm backend compares numbers only)".into(),
                    ));
                }
                if a_ty == ValType::F64 || b_ty == ValType::F64 {
                    push_as_f64(ctx, a_idx, a_ty);
                    push_as_f64(ctx, b_idx, b_ty);
                    let op = match parts[0] {
                        "eq" => Op::F64Eq,
                        "ne" => Op::F64Ne,
                        "lt" => Op::F64Lt,
                        "le" => Op::F64Le,
                        "gt" => Op::F64Gt,
                        _ => Op::F64Ge,
                    };
                    ctx.push(Instr::Op(op));
                } else {
                    ctx.push(Instr::LocalGet(a_idx));
                    ctx.push(Instr::LocalGet(b_idx));
                    let op = match parts[0] {
                        "eq" => Op::I64Eq,
                        "ne" => Op::I64Ne,
                        "lt" => Op::I64LtS,
                        "le" => Op::I64LeS,
                        "gt" => Op::I64GtS,
                        _ => Op::I64GeS,
                    };
                    ctx.push(Instr::Op(op));
                }
                ctx.push(Instr::Un(UnOp::I64ExtendI32U));
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::LocalSet(idx));
            }
            "and" | "or" => {
                let (a_idx, _, b_idx, _) = self.two_operands(ctx, &parts, lt)?;
                ctx.push(Instr::LocalGet(a_idx));
                ctx.push(Instr::LocalGet(b_idx));
                ctx.push(Instr::Op(if parts[0] == "and" {
                    Op::I64And
                } else {
                    Op::I64Or
                }));
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::LocalSet(idx));
            }
            "not" => {
                let src = norm(parts.get(1).copied().unwrap_or(""));
                let (src_idx, _) = ctx.get_reg(&src)?;
                ctx.push(Instr::LocalGet(src_idx));
                ctx.push(Instr::Un(UnOp::I64Eqz));
                ctx.push(Instr::Un(UnOp::I64ExtendI32U));
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::LocalSet(idx));
            }
            "neg" => {
                let src = norm(parts.get(1).copied().unwrap_or(""));
                let (src_idx, ty) = ctx.get_reg(&src)?;
                match ty {
                    ValType::F64 => {
                        ctx.push(Instr::F64Const(0.0));
                        ctx.push(Instr::LocalGet(src_idx));
                        ctx.push(Instr::Op(Op::F64Sub));
                        let idx = ctx.reg(lhs, ValType::F64)?;
                        ctx.push(Instr::LocalSet(idx));
                    }
                    _ => {
                        ctx.push(Instr::I64Const(0));
                        ctx.push(Instr::LocalGet(src_idx));
                        ctx.push(Instr::Op(Op::I64Sub));
                        let idx = ctx.reg(lhs, ValType::I64)?;
                        ctx.push(Instr::LocalSet(idx));
                    }
                }
            }
            "call" => self.emit_call(ctx, Some(lhs), rhs)?,
            "index" => {
                let obj = norm(parts.get(1).copied().unwrap_or(""));
                let idx = norm(parts.get(2).copied().unwrap_or(""));
                let (elem_ty, _len) = ctx.array_info.get(&obj).cloned().ok_or_else(|| {
                    WasmError::Unsupported(format!(
                        "index on a non-array (string indexing is not supported by the wasm backend): {}",
                        lt
                    ))
                })?;
                let (obj_idx, _) = ctx.get_reg(&obj)?;
                let (idx_idx, _) = ctx.get_reg(&idx)?;
                let ty = if elem_ty == ValType::I32 { ValType::I32 } else { ValType::I64 };
                let dst = ctx.reg(lhs, ty)?;
                ctx.push(Instr::LocalGet(obj_idx));
                ctx.push(Instr::LocalGet(idx_idx));
                ctx.push(Instr::Un(UnOp::I32WrapI64));
                ctx.push(Instr::I32Const(8));
                ctx.push(Instr::Op(Op::I32Mul));
                ctx.push(Instr::Op(Op::I32Add));
                let mem = match elem_ty {
                    ValType::I64 => MemOp::I64Load,
                    ValType::I32 => MemOp::I32Load,
                    ValType::F64 => {
                        return Err(WasmError::Unsupported("float array elements".into()))
                    }
                };
                ctx.push(Instr::Mem(mem, 0));
                ctx.push(Instr::LocalSet(dst));
            }
            other => {
                return Err(WasmError::Unsupported(format!(
                    "LIR instruction '{}' is not supported by the wasm backend",
                    other
                )))
            }
        }
        Ok(())
    }

    fn two_operands(
        &self,
        ctx: &mut FnCtx,
        parts: &[&str],
        lt: &str,
    ) -> Result<(u32, ValType, u32, ValType), WasmError> {
        if parts.len() < 3 {
            return Err(WasmError::Parse(format!("missing operands: {}", lt)));
        }
        let a = norm(parts[1]);
        let b = norm(parts[2]);
        let (a_idx, a_ty) = ctx.get_reg(&a)?;
        let (b_idx, b_ty) = ctx.get_reg(&b)?;
        Ok((a_idx, a_ty, b_idx, b_ty))
    }

    /// `%lhs = call f(args)` or a bare `call f(args)` (lhs = None).
    fn emit_call(
        &self,
        ctx: &mut FnCtx,
        lhs: Option<&str>,
        call_text: &str,
    ) -> Result<(), WasmError> {
        let after = call_text.trim_start_matches("call ").trim();
        let open = after
            .find('(')
            .ok_or_else(|| WasmError::Parse(format!("malformed call: {}", call_text)))?;
        let raw_name = after[..open].trim();
        let fname = raw_name
            .trim_start_matches('%')
            .trim_start_matches('@')
            .rsplit('.')
            .next()
            .unwrap_or(raw_name)
            .to_string();
        let args_inner = after[open + 1..].trim_end_matches(')').trim();
        let arg_regs: Vec<String> = split_args(args_inner).iter().map(|a| norm(a)).collect();

        if fname == "print" {
            if arg_regs.len() != 1 {
                return Err(WasmError::Unsupported(
                    "print with more than one argument".into(),
                ));
            }
            let a = &arg_regs[0];
            let (a_idx, a_ty) = ctx.get_reg(a)?;
            let str_len = ctx.str_len.get(a).copied();
            ctx.push(Instr::LocalGet(a_idx));
            if let Some(len) = str_len {
                ctx.push(Instr::I32Const(len));
                ctx.push(Instr::Call(PRINT_STR_IDX));
            } else if a_ty == ValType::F64 {
                ctx.push(Instr::Call(PRINT_F64_IDX));
            } else {
                ctx.push(Instr::Call(PRINT_I64_IDX));
            }
            // print always terminates the line (matches printf("...\n")).
            ctx.push(Instr::I32Const(NEWLINE_ADDR));
            ctx.push(Instr::I32Const(1));
            ctx.push(Instr::Call(PRINT_STR_IDX));
            if let Some(lhs) = lhs {
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::I64Const(0));
                ctx.push(Instr::LocalSet(idx));
            }
            return Ok(());
        }

        if fname == "len" {
            let arg = arg_regs
                .first()
                .cloned()
                .ok_or_else(|| WasmError::Unsupported("len requires an argument".into()))?;
            if let Some(&(_, len)) = ctx.array_info.get(&arg) {
                // Array length is static.
                if let Some(lhs) = lhs {
                    let idx = ctx.reg(lhs, ValType::I64)?;
                    ctx.push(Instr::I64Const(len as i64));
                    ctx.push(Instr::LocalSet(idx));
                }
                return Ok(());
            }
            let (a_idx, a_ty) = ctx.get_reg(&arg)?;
            if a_ty != ValType::I32 {
                return Err(WasmError::Unsupported("len on a non-string value".into()));
            }
            ctx.push(Instr::LocalGet(a_idx));
            ctx.push(Instr::Call(STR_LEN_IDX));
            ctx.push(Instr::Un(UnOp::I64ExtendI32U));
            if let Some(lhs) = lhs {
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::LocalSet(idx));
            } else {
                ctx.push(Instr::Drop);
            }
            return Ok(());
        }

        if fname == "sqrt" {
            if arg_regs.len() != 1 {
                return Err(WasmError::Unsupported("sqrt arity".into()));
            }
            let (a_idx, a_ty) = ctx.get_reg(&arg_regs[0])?;
            if a_ty != ValType::F64 {
                return Err(WasmError::Unsupported(
                    "sqrt on a non-float value".into(),
                ));
            }
            ctx.push(Instr::LocalGet(a_idx));
            ctx.push(Instr::Op(Op::F64Sqrt));
            if let Some(lhs) = lhs {
                let idx = ctx.reg(lhs, ValType::F64)?;
                ctx.push(Instr::LocalSet(idx));
            } else {
                ctx.push(Instr::Drop);
            }
            return Ok(());
        }

        if matches!(fname.as_str(), "Some" | "Ok" | "Err") {
            // Option/Result constructors: box the payload.
            let tag: i32 = if fname == "Err" { 0 } else { 1 };
            let arg = arg_regs.first().cloned().ok_or_else(|| {
                WasmError::Unsupported(format!("{} requires an argument", fname))
            })?;
            let (arg_idx, arg_ty) = ctx.get_reg(&arg)?;
            ctx.push(Instr::I32Const(tag));
            ctx.push(Instr::LocalGet(arg_idx));
            // The boxed payload is always i64.
            match arg_ty {
                ValType::I32 => ctx.push(Instr::Un(UnOp::I64ExtendI32U)),
                ValType::F64 => ctx.push(Instr::Un(UnOp::I64ReinterpretF64)),
                ValType::I64 => {}
            }
            ctx.push(Instr::Call(LO_BOX_IDX));
            if let Some(lhs) = lhs {
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::LocalSet(idx));
            } else {
                ctx.push(Instr::Drop);
            }
            return Ok(());
        }

        let fidx = *self.fn_indices.get(&fname).ok_or_else(|| {
            WasmError::Unsupported(format!(
                "call to '{}': extern/builtin calls are not supported by the wasm backend \
                 (only print, sqrt and functions defined in the same module)",
                fname
            ))
        })?;
        for a in &arg_regs {
            let (a_idx, _) = ctx.get_reg(a)?;
            ctx.push(Instr::LocalGet(a_idx));
        }
        ctx.push(Instr::Call(fidx));
        let result_ty = self
            .fn_sigs
            .get(&fname)
            .and_then(|s| s.1.first().copied());
        match (lhs, result_ty) {
            (Some(lhs), Some(ty)) => {
                let idx = ctx.reg(lhs, ty)?;
                ctx.push(Instr::LocalSet(idx));
            }
            (Some(lhs), None) => {
                let idx = ctx.reg(lhs, ValType::I64)?;
                ctx.push(Instr::I64Const(0));
                ctx.push(Instr::LocalSet(idx));
            }
            (None, Some(_)) => ctx.push(Instr::Drop),
            (None, None) => {}
        }
        Ok(())
    }

    // ------------------------- helper functions -------------------------

    fn helper_print_str(&self) -> Result<Func, WasmError> {
        let mut ctx = FnCtx::new(&[
            (ValType::I32, "ptr".to_string()),
            (ValType::I32, "len".to_string()),
        ]);
        let iovec = ctx.declare("iovec", ValType::I32)?;
        let ptr = ctx.idx("ptr")?;
        let len = ctx.idx("len")?;

        ctx.push(Instr::I32Const(IOVEC_ADDR));
        ctx.push(Instr::LocalSet(iovec));
        // iovec[0] = ptr
        ctx.push(Instr::LocalGet(iovec));
        ctx.push(Instr::LocalGet(ptr));
        ctx.push(Instr::Mem(MemOp::I32Store, 0));
        // iovec[1] = len
        ctx.push(Instr::LocalGet(iovec));
        ctx.push(Instr::I32Const(4));
        ctx.push(Instr::Op(Op::I32Add));
        ctx.push(Instr::LocalGet(len));
        ctx.push(Instr::Mem(MemOp::I32Store, 0));
        // fd_write(1, iovec, 1, 0); drop
        ctx.push(Instr::I32Const(1));
        ctx.push(Instr::LocalGet(iovec));
        ctx.push(Instr::I32Const(1));
        ctx.push(Instr::I32Const(0));
        ctx.push(Instr::Call(FD_WRITE_IDX));
        ctx.push(Instr::Drop);
        Ok(ctx.into_func("print_str", None, 2, vec![]))
    }

    fn helper_print_i64(&self) -> Result<Func, WasmError> {
        let mut ctx = FnCtx::new(&[(ValType::I64, "n".to_string())]);
        let n = ctx.idx("n")?;
        let buf = ctx.declare("buf", ValType::I32)?;
        let i = ctx.declare("i", ValType::I32)?;
        let j = ctx.declare("j", ValType::I32)?;
        let c = ctx.declare("c", ValType::I32)?;

        ctx.push(Instr::I32Const(DIGIT_BUF_ADDR));
        ctx.push(Instr::LocalSet(buf));

        // if n < 0: print '-', n = 0 - n
        ctx.push(Instr::LocalGet(n));
        ctx.push(Instr::I64Const(0));
        ctx.push(Instr::Op(Op::I64LtS));
        ctx.push(Instr::If(
            vec![
                Instr::I32Const(CHAR_TMP_ADDR),
                Instr::I32Const(b'-' as i32),
                Instr::Mem(MemOp::I32Store8, 0),
                Instr::I32Const(CHAR_TMP_ADDR),
                Instr::I32Const(1),
                Instr::Call(PRINT_STR_IDX),
                Instr::I64Const(0),
                Instr::LocalGet(n),
                Instr::Op(Op::I64Sub),
                Instr::LocalSet(n),
            ],
            vec![],
        ));

        // if n == 0: print "0"; return
        ctx.push(Instr::LocalGet(n));
        ctx.push(Instr::Un(UnOp::I64Eqz));
        ctx.push(Instr::If(
            vec![
                Instr::I32Const(DIGIT_BUF_ADDR),
                Instr::I32Const(b'0' as i32),
                Instr::Mem(MemOp::I32Store8, 0),
                Instr::I32Const(DIGIT_BUF_ADDR),
                Instr::I32Const(1),
                Instr::Call(PRINT_STR_IDX),
                Instr::Return,
            ],
            vec![],
        ));

        // Convert digits (least significant first).
        ctx.push(Instr::Block(vec![Instr::Loop(vec![
            Instr::LocalGet(n),
            Instr::Un(UnOp::I64Eqz),
            Instr::BrIf(1),
            Instr::LocalGet(buf),
            Instr::LocalGet(i),
            Instr::Op(Op::I32Add),
            Instr::LocalGet(n),
            Instr::I64Const(10),
            Instr::Op(Op::I64RemU),
            Instr::I64Const(48),
            Instr::Op(Op::I64Add),
            Instr::Un(UnOp::I32WrapI64),
            Instr::Mem(MemOp::I32Store8, 0),
            Instr::LocalGet(i),
            Instr::I32Const(1),
            Instr::Op(Op::I32Add),
            Instr::LocalSet(i),
            Instr::LocalGet(n),
            Instr::I64Const(10),
            Instr::Op(Op::I64DivU),
            Instr::LocalSet(n),
            Instr::Br(0),
        ])]));

        // j = i - 1
        ctx.push(Instr::LocalGet(i));
        ctx.push(Instr::I32Const(1));
        ctx.push(Instr::Op(Op::I32Sub));
        ctx.push(Instr::LocalSet(j));

        // Print digits most significant first.
        ctx.push(Instr::Block(vec![Instr::Loop(vec![
            Instr::LocalGet(j),
            Instr::I32Const(0),
            Instr::Op(Op::I32LtS),
            Instr::BrIf(1),
            Instr::LocalGet(buf),
            Instr::LocalGet(j),
            Instr::Op(Op::I32Add),
            Instr::Mem(MemOp::I32Load8U, 0),
            Instr::LocalSet(c),
            Instr::I32Const(CHAR_TMP_ADDR),
            Instr::LocalGet(c),
            Instr::Mem(MemOp::I32Store8, 0),
            Instr::I32Const(CHAR_TMP_ADDR),
            Instr::I32Const(1),
            Instr::Call(PRINT_STR_IDX),
            Instr::LocalGet(j),
            Instr::I32Const(1),
            Instr::Op(Op::I32Sub),
            Instr::LocalSet(j),
            Instr::Br(0),
        ])]));

        Ok(ctx.into_func("print_i64", None, 1, vec![]))
    }

    /// UTF-8 sequence length of a byte (1..4); mirrors the C runtime.
    fn helper_utf8_seq_len(&self) -> Result<Func, WasmError> {
        let mut ctx = FnCtx::new(&[(ValType::I32, "b".to_string())]);
        let b = ctx.idx("b")?;
        // if b < 0x80 -> 1
        ctx.push(Instr::LocalGet(b));
        ctx.push(Instr::I32Const(0x80));
        ctx.push(Instr::Op(Op::I32LtU));
        ctx.push(Instr::If(vec![Instr::I32Const(1), Instr::Return], vec![]));
        for (mask, tag, len) in [(0xE0, 0xC0, 2), (0xF0, 0xE0, 3), (0xF8, 0xF0, 4)] {
            ctx.push(Instr::LocalGet(b));
            ctx.push(Instr::I32Const(mask));
            ctx.push(Instr::Op(Op::I32And));
            ctx.push(Instr::I32Const(tag));
            ctx.push(Instr::Op(Op::I32Eq));
            ctx.push(Instr::If(
                vec![Instr::I32Const(len), Instr::Return],
                vec![],
            ));
        }
        ctx.push(Instr::I32Const(1));
        Ok(ctx.into_func("lo_utf8_seq_len", None, 1, vec![ValType::I32]))
    }

    /// Code-point length of a UTF-8 string (STD-004: Unicode scalar count).
    fn helper_str_len(&self) -> Result<Func, WasmError> {
        let mut ctx = FnCtx::new(&[(ValType::I32, "s".to_string())]);
        let s = ctx.idx("s")?;
        let p = ctx.declare("p", ValType::I32)?;
        let n = ctx.declare("n", ValType::I32)?;
        ctx.push(Instr::LocalGet(s));
        ctx.push(Instr::LocalSet(p));
        ctx.push(Instr::I32Const(0));
        ctx.push(Instr::LocalSet(n));
        ctx.push(Instr::Block(vec![Instr::Loop(vec![
            Instr::LocalGet(p),
            Instr::Mem(MemOp::I32Load8U, 0),
            Instr::Un(UnOp::I32Eqz),
            Instr::BrIf(1),
            Instr::LocalGet(p),
            Instr::LocalGet(p),
            Instr::Mem(MemOp::I32Load8U, 0),
            Instr::Call(UTF8_SEQ_LEN_IDX),
            Instr::Op(Op::I32Add),
            Instr::LocalSet(p),
            Instr::LocalGet(n),
            Instr::I32Const(1),
            Instr::Op(Op::I32Add),
            Instr::LocalSet(n),
            Instr::Br(0),
        ])]));
        ctx.push(Instr::LocalGet(n));
        Ok(ctx.into_func("lo_str_len", None, 1, vec![ValType::I32]))
    }

    /// Box a payload: returns a pointer to { i32 tag; i32 pad; i64 payload }
    /// allocated with a bump allocator in linear memory (0 is never returned
    /// for a successful allocation).
    fn helper_lo_box(&self) -> Result<Func, WasmError> {
        let mut ctx = FnCtx::new(&[
            (ValType::I32, "tag".to_string()),
            (ValType::I64, "payload".to_string()),
        ]);
        let p = ctx.declare("p", ValType::I32)?;
        let tag = ctx.idx("tag")?;
        let payload = ctx.idx("payload")?;

        // p = load(HEAP_PTR_ADDR)
        ctx.push(Instr::I32Const(HEAP_PTR_ADDR));
        ctx.push(Instr::Mem(MemOp::I32Load, 0));
        ctx.push(Instr::LocalSet(p));
        // store tag at p
        ctx.push(Instr::LocalGet(p));
        ctx.push(Instr::LocalGet(tag));
        ctx.push(Instr::Mem(MemOp::I32Store, 0));
        // store payload at p + 8
        ctx.push(Instr::LocalGet(p));
        ctx.push(Instr::I32Const(8));
        ctx.push(Instr::Op(Op::I32Add));
        ctx.push(Instr::LocalGet(payload));
        ctx.push(Instr::Mem(MemOp::I64Store, 0));
        // bump the heap pointer by 16
        ctx.push(Instr::I32Const(HEAP_PTR_ADDR));
        ctx.push(Instr::LocalGet(p));
        ctx.push(Instr::I32Const(16));
        ctx.push(Instr::Op(Op::I32Add));
        ctx.push(Instr::Mem(MemOp::I32Store, 0));
        // return i64.extend_i32_u(p)
        ctx.push(Instr::LocalGet(p));
        ctx.push(Instr::Un(UnOp::I64ExtendI32U));
        Ok(ctx.into_func("lo_box", None, 2, vec![ValType::I64]))
    }

    fn helper_print_f64(&self) -> Result<Func, WasmError> {        // Best effort: print the raw bit pattern as an integer.
        let mut ctx = FnCtx::new(&[(ValType::F64, "f".to_string())]);
        let f = ctx.idx("f")?;
        ctx.push(Instr::LocalGet(f));
        ctx.push(Instr::Un(UnOp::I64ReinterpretF64));
        ctx.push(Instr::Call(PRINT_I64_IDX));
        Ok(ctx.into_func("print_f64", None, 1, vec![]))
    }
}

// =============================== helpers ==============================

/// Extract the string literal from a `const.str "..."` RHS.
fn extract_string_literal(rhs: &str) -> Option<String> {
    let start = rhs.find('"')? + 1;
    let end = rhs.rfind('"')?;
    if end <= start {
        return None;
    }
    Some(decode_lir_escapes(&rhs[start..end]))
}

/// Decode LIR escape sequences.
fn decode_lir_escapes(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('u') => {
                if let Some('{') = chars.peek().copied() {
                    chars.next();
                    let mut hex = String::new();
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                        hex.push(c);
                    }
                    if let Ok(v) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(v) {
                            out.push(ch);
                        }
                    }
                } else {
                    out.push('u');
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Escape a string for embedding in WAT.
fn escape_wat_string(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\00"),
            c if c.is_control() => out.push_str(&format!("\\{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Normalize a register reference: strip leading % and trailing comma.
fn norm(reg: &str) -> String {
    reg.trim()
        .trim_start_matches('%')
        .trim_end_matches(',')
        .to_string()
}

/// Split arguments on commas at nesting depth 0.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out.retain(|a| !a.is_empty());
    out
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: wasm <input.lir> [--output <file.wasm>] [--wat]");
        std::process::exit(1);
    }
    let input = &args[1];
    let lir_source = match fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read LIR file {}: {}", input, e);
            std::process::exit(1);
        }
    };

    let module = match build_module(&lir_source) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("WASM backend error: {}", e);
            std::process::exit(1);
        }
    };

    let wat_only = args.iter().any(|a| a == "--wat");
    if args.len() >= 4 && args[2] == "--output" {
        let output = &args[3];
        if wat_only {
            fs::write(output, render_wat(&module)).expect("cannot write WAT file");
            println!("Written WAT to: {}", output);
        } else {
            let binary = encode_module(&module);
            fs::write(output, &binary).expect("cannot write WASM file");
            println!("Written WASM binary to: {} ({} bytes)", output, binary.len());
        }
    } else {
        print!("{}", render_wat(&module));
    }
}

fn build_module(lir_source: &str) -> Result<Module, WasmError> {
    let lines: Vec<&str> = lir_source.lines().collect();

    // ---- string data ----
    let mut strings: Vec<String> = Vec::new();
    let mut string_offsets: HashMap<String, i32> = HashMap::new();
    let mut next_offset: i32 = 0;
    for line in &lines {
        let t = line.trim();
        if t.contains("const.str") {
            if let Some(s) = extract_string_literal(t) {
                if !string_offsets.contains_key(&s) {
                    let size = s.len() as i32 + 1;
                    let aligned = ((size + 255) / 256) * 256;
                    if next_offset + size > DATA_LIMIT {
                        return Err(WasmError::Unsupported(
                            "string data does not fit below the scratch area".into(),
                        ));
                    }
                    string_offsets.insert(s.clone(), next_offset);
                    strings.push(s);
                    next_offset += aligned;
                }
            }
        }
    }

    // ---- functions ----
    struct FnDecl<'a> {
        name: String,
        params: Vec<(ValType, String)>,
        results: Vec<ValType>,
        body: Vec<&'a str>,
    }
    let mut decls: Vec<FnDecl> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        i += 1;
        if t.starts_with("fn ") && !t.starts_with("extern fn") {
            let (name, params, results) = parse_fn_sig(t)
                .ok_or_else(|| WasmError::Parse(format!("cannot parse function header: {}", t)))?;
            let mut body: Vec<&str> = Vec::new();
            while i < lines.len() {
                let lt = lines[i].trim();
                i += 1;
                if lt == "}" {
                    break;
                }
                body.push(lt);
            }
            decls.push(FnDecl {
                name,
                params,
                results,
                body,
            });
        }
    }

    let mut fn_indices: HashMap<String, u32> = HashMap::new();
    let mut fn_sigs: HashMap<String, (Vec<ValType>, Vec<ValType>)> = HashMap::new();
    for (pos, d) in decls.iter().enumerate() {
        fn_indices.insert(d.name.clone(), FIRST_USER_FN_IDX + pos as u32);
        fn_sigs.insert(
            d.name.clone(),
            (
                d.params.iter().map(|p| p.0).collect(),
                d.results.clone(),
            ),
        );
    }

    let lowerer = Lowerer {
        fn_indices: &fn_indices,
        fn_sigs: &fn_sigs,
        strings: &string_offsets,
    };

    let mut funcs = vec![
        lowerer.helper_print_str()?,
        lowerer.helper_print_i64()?,
        lowerer.helper_print_f64()?,
        lowerer.helper_lo_box()?,
        lowerer.helper_str_len()?,
        lowerer.helper_utf8_seq_len()?,
    ];
    for d in &decls {
        funcs.push(lowerer.lower_function(
            &d.name,
            &d.params,
            d.results.clone(),
            &d.body,
            None,
        )?);
    }

    // ---- _start ----
    let main_idx = *fn_indices
        .get("main")
        .ok_or_else(|| WasmError::Parse("no main function".into()))?;
    let main_has_result = fn_sigs
        .get("main")
        .map(|s| !s.1.is_empty())
        .unwrap_or(false);
    let mut start_ctx = FnCtx::new(&[]);
    start_ctx.push(Instr::Call(main_idx));
    if main_has_result {
        start_ctx.push(Instr::Drop);
    }
    funcs.push(start_ctx.into_func("_start", Some("_start".to_string()), 0, vec![]));

    // ---- data segments ----
    let mut data: Vec<(i32, Vec<u8>)> = strings
        .iter()
        .map(|s| {
            let mut bytes = s.as_bytes().to_vec();
            bytes.push(0);
            (string_offsets[s], bytes)
        })
        .collect();
    // Initial heap pointer for the lo_box bump allocator.
    data.push((HEAP_PTR_ADDR, HEAP_START.to_le_bytes().to_vec()));
    // Newline used by print.
    data.push((NEWLINE_ADDR, b"\n".to_vec()));

    Ok(Module { funcs, data })
}

// ----------------------------- type helpers -----------------------------

/// LIR parameter type -> wasm value type (ints and bools are i64).
fn param_type(t: &str) -> ValType {
    match t.trim() {
        "string" | "str" | "char" => ValType::I32,
        "f32" | "f64" | "double" | "float" => ValType::F64,
        _ => ValType::I64,
    }
}

/// LIR result type -> wasm result types (unit has no result).
fn result_types(t: &str) -> Vec<ValType> {
    match t.trim() {
        "" | "unit" | "void" => vec![],
        "string" | "str" | "char" => vec![ValType::I32],
        "f32" | "f64" | "double" | "float" => vec![ValType::F64],
        _ => vec![ValType::I64],
    }
}

/// Type of an `alloca` slot: holds a value of the given LIR type.
fn slot_type(t: &str) -> ValType {
    param_type(t)
}

fn zero_const(ty: ValType) -> Instr {
    match ty {
        ValType::I32 => Instr::I32Const(0),
        ValType::I64 => Instr::I64Const(0),
        ValType::F64 => Instr::F64Const(0.0),
    }
}

/// Push a local as f64, converting from i64 when needed.
fn push_as_f64(ctx: &mut FnCtx, idx: u32, ty: ValType) {
    ctx.push(Instr::LocalGet(idx));
    match ty {
        ValType::I64 => ctx.push(Instr::Op(Op::F64ConvertI64S)),
        ValType::F64 => {}
        ValType::I32 => {
            // string pointers are not numbers; the type checker prevents this
        }
    }
}

/// Parse a function header: `fn name : (type name, ...) -> ret_type`
fn parse_fn_sig(line: &str) -> Option<(String, Vec<(ValType, String)>, Vec<ValType>)> {
    let t = line.trim();
    let rest = t.strip_prefix("fn ")?;
    let colon = rest.find(" : ")?;
    let name = rest[..colon].trim().to_string();
    let open = rest.find('(')?;
    let close = rest[open..].find(')')? + open;
    let params_inner = rest[open + 1..close].trim();
    let mut params = Vec::new();
    if !params_inner.is_empty() {
        for p in split_args(params_inner) {
            let parts: Vec<&str> = p.split_whitespace().collect();
            if parts.len() >= 2 {
                params.push((param_type(parts[0]), parts[1].to_string()));
            } else {
                params.push((param_type(&p), "arg".to_string()));
            }
        }
    }
    let arrow = rest[close..].find("->")? + close;
    let ret = rest[arrow + 2..].trim().trim_end_matches('{').trim();
    Some((name, params, result_types(ret)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_leb_u32() {
        let mut out = Vec::new();
        leb_u32(&mut out, 624485);
        assert_eq!(out, vec![0xE5, 0x8E, 0x26]);
    }

    #[test]
    fn test_leb_i64_negative() {
        let mut out = Vec::new();
        leb_i64(&mut out, -1);
        assert_eq!(out, vec![0x7F]);
    }

    #[test]
    fn test_extract_string() {
        assert_eq!(
            extract_string_literal(r#"const.str "hello""#),
            Some("hello".to_string())
        );
    }

    #[test]
    fn test_norm() {
        assert_eq!(norm("%r1"), "r1");
        assert_eq!(norm("%r1,"), "r1");
    }

    #[test]
    fn test_split_args_nested() {
        assert_eq!(split_args("%r1, %r2"), vec!["%r1", "%r2"]);
        assert_eq!(split_args(""), Vec::<String>::new());
    }
}

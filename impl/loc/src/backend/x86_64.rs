//! Native x86_64 backend for Lingua Omnibus.
//!
//! Generates x86_64 assembly directly from LIR (no C intermediate), using
//! Intel syntax and the platform's native calling convention:
//! - Windows x64: rcx, rdx, r8, r9 (32-byte shadow space reserved)
//! - System V: rdi, rsi, rdx, rcx
//!
//! Scope: scalar integers, floats, booleans, chars, strings, functions,
//! recursion, loops and branches. Arrays, closures with escaping state and
//! quantum effects are rejected with an explicit error instead of producing
//! silently wrong code.

use crate::backend::{Backend, BackendError};
use crate::backend::temp::TempDir;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::process::Command;

pub struct X86_64Backend {
    target_arch: String,
}

/// Fixed frame size. Covers up to 240 stack slots and keeps the frame under
/// one 4 KiB page so Windows stack probing is not required. Recursion simply
/// uses one frame per activation.
const FRAME_SIZE: i32 = 2048;
/// Space reserved at the bottom of the frame for the Windows x64 shadow area.
const SHADOW_RESERVE: i32 = 64;

#[cfg(target_os = "windows")]
const ARG_REGS: [&str; 4] = ["rcx", "rdx", "r8", "r9"];
#[cfg(not(target_os = "windows"))]
const ARG_REGS: [&str; 4] = ["rdi", "rsi", "rdx", "rcx"];

#[derive(Clone, Debug, PartialEq)]
enum XTy {
    Int,
    Bool,
    Float,
    Str,
    Char,
    Byte,
    Unit,
    Ptr,
    /// GC-managed pointer stored in an i64 slot (boxed option/result, env).
    Box,
    Unknown,
}

impl XTy {
    fn from_lir(raw: &str) -> XTy {
        let t = raw.trim();
        if t.starts_with("fn(") {
            // Function values are one machine word; treat them as scalars so
            // an alloca gives a normal slot instead of an aggregate.
            return XTy::Int;
        }
        if t.starts_with('[') {
            return XTy::Ptr;
        }
        if t.starts_with('&') {
            return XTy::Ptr;
        }
        match t {
            "i8" | "i16" | "i32" | "i64" | "i128" | "int8" | "int16" | "int32"
            | "int64" | "int128" | "u8" | "u16" | "u32" | "u64" | "u128" => XTy::Int,
            "f32" | "f64" | "double" => XTy::Float,
            "bool" => XTy::Bool,
            "string" | "str" => XTy::Str,
            "char" => XTy::Char,
            "byte" => XTy::Byte,
            "unit" | "void" => XTy::Unit,
            t if t.starts_with("option<") || t.starts_with("result<") => XTy::Box,
            _ => XTy::Unknown,
        }
    }

    fn is_float(&self) -> bool {
        matches!(self, XTy::Float)
    }

    fn is_void(&self) -> bool {
        matches!(self, XTy::Unit)
    }
}

#[derive(Clone, Debug)]
struct FnSig {
    params: Vec<(XTy, String)>,
    ret: XTy,
}

struct GenInfo {
    sigs: HashMap<String, FnSig>,
    defined: HashSet<String>,
}

#[derive(Clone)]
struct ArrayInfo {
    base_slot: i32,
    elem_ty: XTy,
    len: usize,
}

struct FnState {
    asm_name: String,
    ret_ty: XTy,
    slots: HashMap<String, i32>,
    alloca_ty: HashMap<String, XTy>,
    reg_ty: HashMap<String, XTy>,
    array_info: HashMap<String, ArrayInfo>,
    next_slot: i32,
    /// Counter for unique labels created by the `try` lowering.
    try_counter: i32,
    /// Counter for unique labels created by indirect-call dispatch.
    call_counter: i32,
    /// Counter for environment descriptor labels.
    env_counter: i32,
}

impl FnState {
    fn new(asm_name: &str, sig: &FnSig) -> Self {
        FnState {
            asm_name: asm_name.to_string(),
            ret_ty: sig.ret.clone(),
            slots: HashMap::new(),
            alloca_ty: HashMap::new(),
            reg_ty: HashMap::new(),
            array_info: HashMap::new(),
            next_slot: -8,
            try_counter: 0,
            call_counter: 0,
            env_counter: 0,
        }
    }

    fn alloc_slot(&mut self, reg: &str) -> Result<i32, BackendError> {
        let reg = norm(reg);
        if let Some(&slot) = self.slots.get(&reg) {
            return Ok(slot);
        }
        let slot = self.next_slot;
        if slot < -(FRAME_SIZE - SHADOW_RESERVE) {
            return Err(BackendError::UnsupportedInstruction(format!(
                "x86_64 backend: stack frame exhausted while allocating %{}",
                reg
            )));
        }
        self.next_slot -= 8;
        self.slots.insert(reg, slot);
        Ok(slot)
    }

    fn slot(&self, reg: &str) -> Result<i32, BackendError> {
        let reg = norm(reg);
        self.slots.get(&reg).copied().ok_or_else(|| {
            BackendError::UnsupportedInstruction(format!(
                "x86_64 backend: undefined register %{}",
                reg
            ))
        })
    }

    fn value_ty(&self, reg: &str) -> XTy {
        let reg = norm(reg);
        self.reg_ty
            .get(&reg)
            .cloned()
            .or_else(|| self.alloca_ty.get(&reg).cloned())
            .unwrap_or(XTy::Unknown)
    }
}

impl X86_64Backend {
    pub fn new() -> Self {
        Self {
            target_arch: "x86_64".to_string(),
        }
    }

    fn sanitize(&self, name: &str) -> String {
        name.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect()
    }

    fn label(&self, asm_name: &str, raw: &str) -> String {
        format!("{}__{}", asm_name, self.sanitize(raw.trim()))
    }

    /// Emit x86_64 assembly from LIR text.
    fn emit_asm(&self, lir_source: &str) -> Result<String, BackendError> {
        let mut info = GenInfo {
            sigs: HashMap::new(),
            defined: HashSet::new(),
        };
        for line in lir_source.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("extern fn ") {
                if let Some((name, sig)) = parse_fn_header(rest, false) {
                    info.sigs.insert(name, sig);
                }
            } else if t.starts_with("fn ") {
                if let Some((name, sig)) = parse_fn_header(t, true) {
                    info.defined.insert(name.clone());
                    info.sigs.insert(name, sig);
                }
            }
        }

        let mut asm = String::new();
        asm.push_str("# Generated by loc 0.1.0 - x86_64 native backend\n");
        asm.push_str(".intel_syntax noprefix\n");
        asm.push_str(".section .text\n");
        if info.defined.contains("main") {
            asm.push_str(".globl main\n");
        }

        let lines: Vec<&str> = lir_source.lines().collect();
        let mut strings: Vec<Vec<u8>> = Vec::new();
        let mut env_maps: Vec<String> = Vec::new();
        let mut i = 0;

        while i < lines.len() {
            let t = lines[i].trim();
            i += 1;
            if !t.starts_with("fn ") {
                continue;
            }
            let Some((name, sig)) = parse_fn_header(t, true) else {
                continue;
            };
            if sig.params.len() > ARG_REGS.len() {
                return Err(BackendError::UnsupportedInstruction(format!(
                    "x86_64 backend: function {} has {} parameters (max {})",
                    name,
                    sig.params.len(),
                    ARG_REGS.len()
                )));
            }

            let asm_name = if name == "main" {
                "main".to_string()
            } else {
                format!("lo_{}", self.sanitize(&name))
            };
            let mut st = FnState::new(&asm_name, &sig);

            asm.push_str(&format!("\n{}:\n", asm_name));
            asm.push_str("    push rbp\n");
            asm.push_str("    mov rbp, rsp\n");
            asm.push_str(&format!("    sub rsp, {}\n", FRAME_SIZE));

            // Parameters arrive in ABI registers; copy them into stack slots
            // so calls and recursion never depend on volatile registers.
            for (idx, (ty, pname)) in sig.params.iter().enumerate() {
                let slot = st.alloc_slot(pname)?;
                asm.push_str(&format!(
                    "    mov qword ptr {}, {}\n",
                    mem(slot),
                    ARG_REGS[idx]
                ));
                st.reg_ty.insert(norm(pname), ty.clone());
            }

            // Register roots per slot once the body has been lowered (see
            // frame_root_registrations); the insertion point is right here.
            asm.push_str("    call lo_gc_root_begin\n");
            let root_insert_at = asm.len();

            while i < lines.len() {
                let instr = lines[i].trim();
                i += 1;
                if instr == "}" {
                    break;
                }
                if instr.is_empty() || instr == "entry:" {
                    continue;
                }
                if instr.ends_with(':') && !instr.contains('=') && !instr.starts_with('%') {
                    let label = self.label(&asm_name, instr.trim_end_matches(':'));
                    asm.push_str(&format!("{}:\n", label));
                    continue;
                }
                self.emit_instr(&mut asm, &mut st, instr, &mut strings, &mut env_maps, &info)?;
            }

            // Typed root registration for every pointer-bearing slot (the
            // prologue was already emitted, so splice it in after the begin).
            let roots = frame_root_registrations(&st);
            asm.insert_str(root_insert_at, &roots);

            // Fallback terminator for blocks that fall through.
            asm.push_str("    call lo_gc_root_end\n");
            asm.push_str("    xor eax, eax\n");
            asm.push_str("    mov rsp, rbp\n");
            asm.push_str("    pop rbp\n");
            asm.push_str("    ret\n");
        }

        asm.push_str("\n.section .rodata\n");
        asm.push_str(".Lfmt_int:\n    .asciz \"%lld\\n\"\n");
        asm.push_str(".Lfmt_str:\n    .asciz \"%s\\n\"\n");
        asm.push_str(".Lfmt_f64:\n    .asciz \"%g\\n\"\n");
        asm.push_str(".Lfmt_char:\n    .asciz \"%c\\n\"\n");
        for (idx, bytes) in strings.iter().enumerate() {
            asm.push_str(&format!(".Lstr_{}:\n", idx));
            if bytes.is_empty() {
                asm.push_str("    .byte 0\n");
            } else {
                let values: Vec<String> = bytes
                    .iter()
                    .map(|b| b.to_string())
                    .chain(std::iter::once("0".to_string()))
                    .collect();
                asm.push_str(&format!("    .byte {}\n", values.join(", ")));
            }
        }
        for map in &env_maps {
            asm.push_str(map);
        }

        Ok(asm)
    }

    fn emit_instr(
        &self,
        asm: &mut String,
        st: &mut FnState,
        instr: &str,
        strings: &mut Vec<Vec<u8>>,
        env_maps: &mut Vec<String>,
        info: &GenInfo,
    ) -> Result<(), BackendError> {
        if let Some((lhs_raw, rhs)) = instr.split_once(" = ") {
            let lhs = norm(lhs_raw);
            if !lhs_raw.trim_start().starts_with('%') {
                return Err(BackendError::UnsupportedInstruction(instr.to_string()));
            }
            let op = rhs.split_whitespace().next().unwrap_or("");
            let rest = rhs[op.len()..].trim();

            match op {
                "alloca" => {
                    let ty_raw = rest.trim();
                    if ty_raw.starts_with('[') {
                        // Array allocation: [elem_type; len]
                        let inner = ty_raw.trim_start_matches('[').trim_end_matches(']');
                        let parts: Vec<&str> = inner.splitn(2, ';').collect();
                        if parts.len() != 2 {
                            return Err(BackendError::ParseError(format!(
                                "malformed array alloca: {}",
                                instr
                            )));
                        }
                        let elem_ty = XTy::from_lir(parts[0]);
                        let len: usize = parts[1].trim().parse().map_err(|_| {
                            BackendError::ParseError(format!("invalid array length: {}", instr))
                        })?;
                        if len == 0 {
                            return Err(BackendError::ParseError(format!(
                                "zero-length array: {}", instr
                            )));
                        }
                        let bytes = len * 8;
                        st.next_slot -= bytes as i32;
                        let base_slot = st.next_slot;
                        st.array_info.insert(lhs.clone(), ArrayInfo {
                            base_slot,
                            elem_ty,
                            len,
                        });
                        st.alloca_ty.insert(lhs.clone(), XTy::Ptr);
                        st.reg_ty.insert(lhs.clone(), XTy::Ptr);
                        for i in 0..len {
                            let slot = base_slot + (i as i32 * 8);
                            asm.push_str(&format!(
                                "    mov qword ptr {}, 0\n",
                                mem(slot)
                            ));
                        }
                    } else {
                        let ty = XTy::from_lir(ty_raw);
                        if ty == XTy::Ptr {
                            return Err(BackendError::UnsupportedInstruction(format!(
                                "x86_64 backend: aggregate allocation not supported: {}",
                                instr
                            )));
                        }
                        let slot = st.alloc_slot(&lhs)?;
                        st.alloca_ty.insert(lhs.clone(), ty.clone());
                        st.reg_ty.insert(lhs, ty);
                        asm.push_str(&format!("    mov qword ptr {}, 0\n", mem(slot)));
                    }
                }
                "const.int" => {
                    let value: i32 = rest.parse().unwrap_or(0);
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!(
                        "    mov qword ptr {}, {}\n",
                        mem(slot),
                        value as i64
                    ));
                    st.reg_ty.insert(lhs, XTy::Int);
                }
                "alloc.env" => {
                    // Environment record: n words; word 0 is the code pointer
                    // and the mask marks capture words that may hold pointers.
                    let rest = rest.trim();
                    let mut parts = rest.split_whitespace();
                    let n: i32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    let mask: u64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    st.env_counter += 1;
                    let label = format!(".Lenv_map_{}_{}", st.asm_name, st.env_counter);
                    let bits_label = format!("{}_bits", label);
                    let words = n.max(0) as usize;
                    let mut bytes = vec![0u8; ((words + 7) / 8).max(1)];
                    for word in 0..words.min(64) {
                        if mask & (1u64 << word) != 0 {
                            bytes[word / 8] |= 1 << (word % 8);
                        }
                    }
                    let byte_list = bytes
                        .iter()
                        .map(|byte| byte.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    env_maps.push(format!(
                        ".align 8\n{label}:\n    .quad {words}\n    .quad {bits_label}\n{bits_label}:\n    .byte {byte_list}\n"
                    ));
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov {}, {}\n", ARG_REGS[0], n as i64 * 8));
                    asm.push_str(&format!("    mov {}, 8\n", ARG_REGS[1]));
                    asm.push_str(&format!("    lea {}, [rip + {}]\n", ARG_REGS[2], label));
                    asm.push_str("    call lo_alloc_map\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Box);
                }
                "untag.env" => {
                    let src = norm(rest.trim());
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str("    and rax, -2\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Box);
                }
                "const.fn" => {
                    // TYPE-017: address of a named function.
                    let fname = rest.trim();
                    let callee = if fname == "main" {
                        "main".to_string()
                    } else if info.defined.contains(fname) {
                        format!("lo_{}", self.sanitize(fname))
                    } else {
                        self.sanitize(fname)
                    };
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    lea rax, [rip + {}]\n", callee));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(slot)));
                    st.reg_ty.insert(lhs, XTy::Int);
                }
                "const.bool" => {
                    let value: i32 = rest.parse().unwrap_or(0);
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!(
                        "    mov qword ptr {}, {}\n",
                        mem(slot),
                        value as i64
                    ));
                    st.reg_ty.insert(lhs, XTy::Bool);
                }
                "const.float" => {
                    let value: f64 = rest.parse().unwrap_or(0.0);
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!(
                        "    mov rax, 0x{:016X}\n",
                        value.to_bits()
                    ));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(slot)));
                    st.reg_ty.insert(lhs, XTy::Float);
                }
                "const.str" => {
                    let bytes = extract_string_bytes(rest);
                    let idx = strings.len();
                    strings.push(bytes);
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    lea rax, [rip + .Lstr_{}]\n", idx));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(slot)));
                    st.reg_ty.insert(lhs, XTy::Str);
                }
                "const.char" => {
                    let code = parse_char_literal(rest);
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov qword ptr {}, {}\n", mem(slot), code));
                    st.reg_ty.insert(lhs, XTy::Char);
                }
                "const.byte" => {
                    let value: i64 = rest.parse().unwrap_or(0);
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov qword ptr {}, {}\n", mem(slot), value));
                    st.reg_ty.insert(lhs, XTy::Byte);
                }
                "const.unit" => {
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov qword ptr {}, 0\n", mem(slot)));
                    st.reg_ty.insert(lhs, XTy::Unit);
                }
                "const.null" => {
                    let slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov qword ptr {}, 0\n", mem(slot)));
                    st.reg_ty.insert(lhs, XTy::Ptr);
                }
                "load" => {
                    let src = norm(rest);
                    let src_ty = st.value_ty(&src);
                    if src_ty == XTy::Ptr {
                        // Array load: return base address of the array
                        if let Some(info) = st.array_info.get(&src) {
                            let base_slot = info.base_slot;
                            let elem_ty = info.elem_ty.clone();
                            let len = info.len;
                            let dst_slot = st.alloc_slot(&lhs)?;
                            asm.push_str(&format!(
                                "    lea rax, [rbp - {}]\n",
                                -base_slot
                            ));
                            asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst_slot)));
                            st.reg_ty.insert(lhs.clone(), XTy::Ptr);
                            st.array_info.insert(lhs, ArrayInfo {
                                base_slot,
                                elem_ty,
                                len,
                            });
                            return Ok(());
                        }
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "x86_64 backend: aggregate load not supported: {}",
                            instr
                        )));
                    }
                    let src_slot = st.slot(&src)?;
                    let dst_slot = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst_slot)));
                    st.reg_ty.insert(lhs, src_ty);
                }
                "index" => {
                    // index %arr, idx → load arr[idx]
                    let args = split_args(rest);
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed index: {}",
                            instr
                        )));
                    }
                    let obj = norm(&args[0]);
                    let idx = norm(&args[1]);
                    let info = st.array_info.get(&obj).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "x86_64 backend: index on non-array: {}",
                            instr
                        ))
                    })?;
                    let idx_slot = st.slot(&idx)?;
                    let elem_size = 8i32;
                    let dst_slot = st.alloc_slot(&lhs)?;
                    // Compute address: rbp + base_slot + idx * 8
                    // base_slot is negative (stack offset), so this is
                    // rbp + base_slot + idx * 8 = correct address
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(idx_slot)));
                    asm.push_str(&format!("    imul rax, {}\n", elem_size));
                    asm.push_str(&format!("    add rax, {}\n", info.base_slot));
                    asm.push_str(&format!("    add rax, rbp\n"));
                    asm.push_str(&format!("    mov rax, qword ptr [rax]\n"));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst_slot)));
                    st.reg_ty.insert(lhs, info.elem_ty);
                }
                "add" | "sub" | "mul" | "div" | "rem" | "bitand" | "bitor" | "bitxor"
                | "shl" | "shr" | "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                    self.emit_binary(asm, st, &lhs, op, rest)?;
                }
                "and" | "or" => {
                    let (a, b) = two_args(rest);
                    let a_slot = st.slot(&a)?;
                    let b_slot = st.slot(&b)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(a_slot)));
                    asm.push_str("    test rax, rax\n    setne al\n    movzx eax, al\n");
                    asm.push_str(&format!("    mov rcx, qword ptr {}\n", mem(b_slot)));
                    asm.push_str("    test rcx, rcx\n    setne cl\n    movzx ecx, cl\n");
                    if op == "and" {
                        asm.push_str("    and eax, ecx\n");
                    } else {
                        asm.push_str("    or eax, ecx\n");
                    }
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Bool);
                }
                "neg" => {
                    let src = norm(rest);
                    let ty = st.value_ty(&src);
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    if ty.is_float() {
                        asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                        asm.push_str("    mov rcx, 0x8000000000000000\n");
                        asm.push_str("    xor rax, rcx\n");
                    } else {
                        asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                        asm.push_str("    neg rax\n");
                    }
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, ty);
                }
                "not" => {
                    let src = norm(rest);
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str("    test rax, rax\n    sete al\n    movzx eax, al\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Bool);
                }
                "bitnot" => {
                    let src = norm(rest);
                    let ty = st.value_ty(&src);
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str("    not rax\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, ty);
                }
                "move" | "copy" => {
                    let src = norm(rest);
                    let ty = st.value_ty(&src);
                    if ty == XTy::Ptr {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "x86_64 backend: aggregate copy not supported: {}",
                            instr
                        )));
                    }
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, ty);
                }
                "spawn_thread" => {
                    // spawn_thread(func, arg) -> thread handle (int64)
                    let args = split_args(rest);
                    if args.len() != 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed spawn_thread: {}",
                            instr
                        )));
                    }
                    let func_name = norm(&args[0]);
                    let arg_reg = norm(&args[1]);
                    let arg_slot = st.slot(&arg_reg)?;
                    let dst = st.alloc_slot(&lhs)?;
                    // Resolve the closure function name (lo_ prefix for local functions)
                    let callee = if info.defined.contains(&func_name) {
                        format!("lo_{}", self.sanitize(&func_name))
                    } else {
                        self.sanitize(&func_name)
                    };
                    // Put function pointer in first arg register
                    asm.push_str(&format!("    lea rax, [rip + {}]\n", callee));
                    asm.push_str(&format!("    mov {}, rax\n", ARG_REGS[0]));
                    // Put argument in second arg register
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(arg_slot)));
                    asm.push_str(&format!("    mov {}, rax\n", ARG_REGS[1]));
                    asm.push_str("    call spawn_thread\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Int);
                }
                "join_thread" => {
                    // join_thread(handle) -> result (int32)
                    let args = split_args(rest);
                    if args.len() != 1 {
                        return Err(BackendError::ParseError(format!(
                            "malformed join_thread: {}",
                            instr
                        )));
                    }
                    let handle = norm(&args[0]);
                    let handle_slot = st.slot(&handle)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(handle_slot)));
                    asm.push_str(&format!("    mov {}, rax\n", ARG_REGS[0]));
                    asm.push_str("    call join_thread\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Box);
                }
                "const.null" => {
                    // None: option/result representation is 0.
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str("    xor eax, eax\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Int);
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
                    let target = parts[2].trim();
                    if !(target.starts_with("option<") || target.starts_with("result<")) {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "x86_64 backend: cast to a non-option/result type: {}",
                            instr
                        )));
                    }
                    let src = norm(parts[0]);
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    asm.push_str(&format!("    mov {}, 1\n", ARG_REGS[0]));
                    asm.push_str(&format!(
                        "    mov {}, qword ptr {}\n",
                        ARG_REGS[1], mem(src_slot)
                    ));
                    asm.push_str("    call lo_box\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs, XTy::Box);
                }
                "try" => {
                    // TYPE-035 propagation: return the operand when it is
                    // None/Err, otherwise extract the payload.
                    let src = norm(rhs["try".len()..].trim());
                    let src_slot = st.slot(&src)?;
                    let dst = st.alloc_slot(&lhs)?;
                    st.try_counter += 1;
                    let n = st.try_counter;
                    let prop = format!(".Ltry_prop_{}_{}", st.asm_name, n);
                    let cont = format!(".Ltry_cont_{}_{}", st.asm_name, n);
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str("    test rax, rax\n");
                    asm.push_str(&format!("    je {}\n", prop));
                    asm.push_str("    mov ecx, dword ptr [rax]\n");
                    asm.push_str("    test ecx, ecx\n");
                    asm.push_str(&format!("    je {}\n", prop));
                    asm.push_str("    mov rax, qword ptr [rax + 8]\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    asm.push_str(&format!("    jmp {}\n", cont));
                    asm.push_str(&format!("{}:\n", prop));
                    asm.push_str("    call lo_gc_root_end\n");
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str("    mov rsp, rbp\n    pop rbp\n    ret\n");
                    asm.push_str(&format!("{}:\n", cont));
                    st.reg_ty.insert(lhs, XTy::Box);
                }
                "call" => {
                    self.emit_call(asm, st, Some(&lhs), instr, info)?;
                }
                "call.indirect" => {
                    self.emit_call(asm, st, Some(&lhs), instr, info)?;
                }
                _ => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "x86_64 backend does not support `{}`",
                        instr
                    )));
                }
            }
            return Ok(());
        }

        let op = instr.split_whitespace().next().unwrap_or("");
        match op {
            "call" | "call.indirect" => {
                self.emit_call(asm, st, None, instr, info)?;
            }
            "load.env" => {
                // load.env %env, <i>, %slot
                let args = split_args(&instr["load.env".len()..]);
                if args.len() != 3 {
                    return Err(BackendError::ParseError(format!(
                        "malformed load.env: {}",
                        instr
                    )));
                }
                let env_slot = st.slot(&norm(&args[0]))?;
                let index: i32 = args[1].parse().unwrap_or(0);
                let dst = st.slot(&norm(&args[2]))?;
                asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(env_slot)));
                asm.push_str(&format!(
                    "    mov rcx, qword ptr [rax + {}]\n",
                    index * 8
                ));
                asm.push_str(&format!("    mov qword ptr {}, rcx\n", mem(dst)));
            }
            "store.env" => {
                // store.env %env, <i>, %value
                let args = split_args(&instr["store.env".len()..]);
                if args.len() != 3 {
                    return Err(BackendError::ParseError(format!(
                        "malformed store.env: {}",
                        instr
                    )));
                }
                let env_slot = st.slot(&norm(&args[0]))?;
                let index: i32 = args[1].parse().unwrap_or(0);
                let value_slot = st.slot(&norm(&args[2]))?;
                asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(env_slot)));
                asm.push_str(&format!("    mov rcx, qword ptr {}\n", mem(value_slot)));
                asm.push_str(&format!(
                    "    mov qword ptr [rax + {}], rcx\n",
                    index * 8
                ));
            }
            "store" => {
                let args = split_args(&instr["store".len()..]);
                if args.len() == 3 {
                    // Array store: store %obj, %idx, %val
                    let obj = norm(&args[0]);
                    let idx = norm(&args[1]);
                    let val = norm(&args[2]);
                    let info = st.array_info.get(&obj).ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "x86_64 backend: store to non-array: {}",
                            instr
                        ))
                    })?;
                    let val_slot = st.slot(&val)?;
                    let idx_slot = st.slot(&idx)?;
                    // Compute address: rbp + base_slot + idx * 8
                    // base_slot is negative stack offset
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(idx_slot)));
                    asm.push_str(&format!("    imul rax, {}\n", 8i32));
                    asm.push_str(&format!("    add rax, {}\n", info.base_slot));
                    asm.push_str(&format!("    add rax, rbp\n"));
                    asm.push_str(&format!("    mov rcx, qword ptr {}\n", mem(val_slot)));
                    asm.push_str(&format!("    mov qword ptr [rax], rcx\n"));
                } else if args.len() == 2 {
                    let dst_reg = norm(&args[0]);
                    let src_reg = norm(&args[1]);
                    let dst_ty = st
                        .alloca_ty
                        .get(&dst_reg)
                        .cloned()
                        .ok_or_else(|| {
                            BackendError::UnsupportedInstruction(format!(
                                "x86_64 backend: store target %{} is not an allocation",
                                dst_reg
                            ))
                        })?;
                    if dst_ty == XTy::Ptr {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "x86_64 backend: aggregate stores not supported: {}",
                            instr
                        )));
                    }
                    let dst_slot = st.slot(&dst_reg)?;
                    let src_slot = st.slot(&src_reg)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(src_slot)));
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst_slot)));
                } else {
                    return Err(BackendError::ParseError(format!(
                        "malformed store: {}",
                        instr
                    )));
                }
            }
            "ret" => {
                // Pop the root frame before clobbering rax/xmm0 with the
                // return value (the call is not value-preserving).
                asm.push_str("    call lo_gc_root_end\n");
                let value = instr["ret".len()..].trim();
                if value.is_empty() || value == "unit" {
                    asm.push_str("    xor eax, eax\n");
                } else {
                    let reg = norm(value);
                    let slot = st.slot(&reg)?;
                    if st.ret_ty.is_float() {
                        asm.push_str(&format!(
                            "    movsd xmm0, qword ptr {}\n",
                            mem(slot)
                        ));
                    } else {
                        asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(slot)));
                    }
                }
                asm.push_str("    mov rsp, rbp\n    pop rbp\n    ret\n");
            }
            "br" => {
                let parts: Vec<&str> = instr.split_whitespace().collect();
                if let Some(label) = parts.get(1) {
                    asm.push_str(&format!(
                        "    jmp {}\n",
                        self.label(&st.asm_name, label)
                    ));
                }
            }
            "br.cond" => {
                let parts: Vec<&str> = instr.split_whitespace().collect();
                if parts.len() >= 4 {
                    let cond = parts[1].trim_end_matches(',');
                    let t_label = parts[2].trim_end_matches(',');
                    let f_label = parts[3];
                    let cond_slot = st.slot(cond)?;
                    asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(cond_slot)));
                    asm.push_str("    test rax, rax\n");
                    asm.push_str(&format!(
                        "    je {}\n",
                        self.label(&st.asm_name, f_label)
                    ));
                    asm.push_str(&format!(
                        "    jmp {}\n",
                        self.label(&st.asm_name, t_label)
                    ));
                }
            }
            "asm" => {
                let code = instr["asm".len()..].trim().trim_matches('"');
                asm.push_str(&format!("    {}\n", code));
            }
            "effect.enter" | "effect.exit" => {
                asm.push_str(&format!("    # {} (native backend ignores)\n", instr));
            }
            _ => {
                return Err(BackendError::UnsupportedInstruction(format!(
                    "x86_64 backend does not support `{}`",
                    instr
                )));
            }
        }
        Ok(())
    }

    fn emit_binary(
        &self,
        asm: &mut String,
        st: &mut FnState,
        lhs: &str,
        op: &str,
        rest: &str,
    ) -> Result<(), BackendError> {
        let (a, b) = two_args(rest);
        let a_ty = st.value_ty(&a);
        let b_ty = st.value_ty(&b);
        let is_float = a_ty.is_float() || b_ty.is_float();
        let a_slot = st.slot(&a)?;
        let b_slot = st.slot(&b)?;
        let dst = st.alloc_slot(lhs)?;

        if is_float {
            asm.push_str(&format!("    movsd xmm0, qword ptr {}\n", mem(a_slot)));
            asm.push_str(&format!("    movsd xmm1, qword ptr {}\n", mem(b_slot)));
            match op {
                "add" => asm.push_str("    addsd xmm0, xmm1\n"),
                "sub" => asm.push_str("    subsd xmm0, xmm1\n"),
                "mul" => asm.push_str("    mulsd xmm0, xmm1\n"),
                "div" => asm.push_str("    divsd xmm0, xmm1\n"),
                "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                    asm.push_str("    ucomisd xmm0, xmm1\n");
                    let set = match op {
                        "eq" => "sete",
                        "ne" => "setne",
                        "lt" => "setb",
                        "le" => "setbe",
                        "gt" => "seta",
                        "ge" => "setae",
                        _ => unreachable!(),
                    };
                    asm.push_str(&format!("    {} al\n", set));
                    asm.push_str("    movzx eax, al\n");
                    asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                    st.reg_ty.insert(lhs.to_string(), XTy::Bool);
                    return Ok(());
                }
                _ => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "x86_64 backend: float operator {} not supported",
                        op
                    )));
                }
            }
            asm.push_str(&format!("    movsd qword ptr {}, xmm0\n", mem(dst)));
            st.reg_ty.insert(lhs.to_string(), XTy::Float);
            return Ok(());
        }

        asm.push_str(&format!("    mov rax, qword ptr {}\n", mem(a_slot)));
        match op {
            "add" => asm.push_str(&format!("    add rax, qword ptr {}\n", mem(b_slot))),
            "sub" => asm.push_str(&format!("    sub rax, qword ptr {}\n", mem(b_slot))),
            "mul" => asm.push_str(&format!("    imul rax, qword ptr {}\n", mem(b_slot))),
            "div" | "rem" => {
                asm.push_str(&format!("    mov rcx, qword ptr {}\n", mem(b_slot)));
                asm.push_str("    cqo\n    idiv rcx\n");
                if op == "rem" {
                    asm.push_str("    mov rax, rdx\n");
                }
            }
            "bitand" => asm.push_str(&format!("    and rax, qword ptr {}\n", mem(b_slot))),
            "bitor" => asm.push_str(&format!("    or rax, qword ptr {}\n", mem(b_slot))),
            "bitxor" => asm.push_str(&format!("    xor rax, qword ptr {}\n", mem(b_slot))),
            "shl" | "shr" => {
                asm.push_str(&format!("    mov rcx, qword ptr {}\n", mem(b_slot)));
                if op == "shl" {
                    asm.push_str("    shl rax, cl\n");
                } else {
                    asm.push_str("    sar rax, cl\n");
                }
            }
            "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                asm.push_str(&format!("    cmp rax, qword ptr {}\n", mem(b_slot)));
                let set = match op {
                    "eq" => "sete",
                    "ne" => "setne",
                    "lt" => "setl",
                    "le" => "setle",
                    "gt" => "setg",
                    "ge" => "setge",
                    _ => unreachable!(),
                };
                asm.push_str(&format!("    {} al\n", set));
                asm.push_str("    movzx eax, al\n");
                asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                st.reg_ty.insert(lhs.to_string(), XTy::Bool);
                return Ok(());
            }
            _ => {
                return Err(BackendError::UnsupportedInstruction(format!(
                    "x86_64 backend: operator {} not supported",
                    op
                )));
            }
        }
        asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
        st.reg_ty.insert(lhs.to_string(), XTy::Int);
        Ok(())
    }

    fn emit_indirect_call(
        &self,
        asm: &mut String,
        st: &mut FnState,
        lhs: Option<&str>,
        rest: &str,
        _info: &GenInfo,
    ) -> Result<(), BackendError> {
        let paren = rest.find('(').ok_or_else(|| {
            BackendError::ParseError(format!("malformed indirect call: {}", rest))
        })?;
        let callee = norm(rest[..paren].trim());
        let callee_slot = st.slot(&callee)?;
        let args_inner = rest[paren + 1..]
            .trim_end()
            .trim_end_matches(')')
            .trim();
        let args = split_args(args_inner);
        if args.len() > ARG_REGS.len() {
            return Err(BackendError::UnsupportedInstruction(format!(
                "x86_64 backend: indirect call has {} arguments (max {})",
                args.len(),
                ARG_REGS.len()
            )));
        }
        if args.len() + 1 > ARG_REGS.len() {
            return Err(BackendError::UnsupportedInstruction(format!(
                "x86_64 backend: closure call with {} arguments needs an environment register (max {})",
                args.len(),
                ARG_REGS.len() - 1
            )));
        }
        st.call_counter += 1;
        let n = st.call_counter;
        let plain = format!(".Lcall_plain_{}_{}", st.asm_name, n);
        let done = format!(".Lcall_done_{}_{}", st.asm_name, n);

        asm.push_str(&format!(
            "    mov rax, qword ptr {}\n",
            mem(callee_slot)
        ));
        asm.push_str("    test rax, 1\n");
        asm.push_str(&format!("    jz {}\n", plain));
        // Tagged: rax is an environment pointer; word 0 is the code pointer
        // and the environment is the hidden first argument.
        asm.push_str("    and rax, -2\n");
        asm.push_str("    mov r11, rax\n");
        asm.push_str("    mov r10, qword ptr [rax]\n");
        asm.push_str(&format!("    mov {}, r11\n", ARG_REGS[0]));
        for (idx, arg) in args.iter().enumerate() {
            let reg = norm(arg);
            let slot = st.slot(&reg)?;
            let ty = st.value_ty(&reg);
            if ty.is_float() {
                asm.push_str(&format!(
                    "    movsd xmm{}, qword ptr {}\n",
                    idx + 1,
                    mem(slot)
                ));
            } else {
                asm.push_str(&format!(
                    "    mov {}, qword ptr {}\n",
                    ARG_REGS[idx + 1],
                    mem(slot)
                ));
            }
        }
        asm.push_str("    call r10\n");
        asm.push_str(&format!("    jmp {}\n", done));
        asm.push_str(&format!("{}:\n", plain));
        asm.push_str("    mov r10, rax\n");
        for (idx, arg) in args.iter().enumerate() {
            let reg = norm(arg);
            let slot = st.slot(&reg)?;
            let ty = st.value_ty(&reg);
            if ty.is_float() {
                asm.push_str(&format!(
                    "    movsd xmm{}, qword ptr {}\n",
                    idx,
                    mem(slot)
                ));
            } else {
                asm.push_str(&format!(
                    "    mov {}, qword ptr {}\n",
                    ARG_REGS[idx],
                    mem(slot)
                ));
            }
        }
        asm.push_str("    call r10\n");
        asm.push_str(&format!("{}:\n", done));
        if let Some(lhs) = lhs {
            let dst = st.alloc_slot(lhs)?;
            asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
            st.reg_ty.insert(lhs.to_string(), XTy::Int);
        }
        Ok(())
    }

    fn emit_call(
        &self,
        asm: &mut String,
        st: &mut FnState,
        lhs: Option<&str>,
        instr: &str,
        info: &GenInfo,
    ) -> Result<(), BackendError> {
        if let Some(pos) = instr.find("call.indirect") {
            return self.emit_indirect_call(
                asm,
                st,
                lhs,
                instr[pos + "call.indirect".len()..].trim(),
                info,
            );
        }
        let call_start = instr.find("call").ok_or_else(|| {
            BackendError::ParseError(format!("malformed call: {}", instr))
        })?;
        let call_text = instr[call_start + "call".len()..].trim();
        let paren = call_text.find('(').ok_or_else(|| {
            BackendError::ParseError(format!("malformed call: {}", instr))
        })?;
        let raw_name = call_text[..paren].trim().trim_start_matches('%');
        let args_inner = call_text[paren + 1..]
            .trim_end()
            .trim_end_matches(')')
            .trim();

        if raw_name == "print" {
            let arg = split_args(args_inner)
                .first()
                .map(|s| norm(s))
                .unwrap_or_else(|| "0".to_string());
            let slot = st.slot(&arg)?;
            let ty = st.value_ty(&arg);
            match ty {
                XTy::Str => {
                    asm.push_str("    lea rcx, [rip + .Lfmt_str]\n");
                    asm.push_str(&format!("    mov rdx, qword ptr {}\n", mem(slot)));
                    asm.push_str("    xor eax, eax\n");
                }
                XTy::Float => {
                    asm.push_str("    lea rcx, [rip + .Lfmt_f64]\n");
                    asm.push_str(&format!("    movsd xmm1, qword ptr {}\n", mem(slot)));
                    // Windows varargs require the value in both the XMM and
                    // the corresponding general-purpose register.
                    asm.push_str(&format!("    mov rdx, qword ptr {}\n", mem(slot)));
                    asm.push_str("    mov eax, 1\n");
                }
                XTy::Char => {
                    asm.push_str("    lea rcx, [rip + .Lfmt_char]\n");
                    asm.push_str(&format!("    mov rdx, qword ptr {}\n", mem(slot)));
                    asm.push_str("    xor eax, eax\n");
                }
                _ => {
                    asm.push_str("    lea rcx, [rip + .Lfmt_int]\n");
                    asm.push_str(&format!("    mov edx, dword ptr {}\n", mem(slot)));
                    asm.push_str("    xor eax, eax\n");
                }
            }
            asm.push_str("    call printf\n");
            if let Some(lhs) = lhs {
                let dst = st.alloc_slot(lhs)?;
                asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                st.reg_ty.insert(lhs.to_string(), XTy::Int);
            }
            return Ok(());
        }

        if matches!(raw_name, "Some" | "Ok" | "Err") {
            // Option/Result constructors: box the payload.
            let tag = if raw_name == "Err" { 0 } else { 1 };
            let arg = split_args(args_inner)
                .first()
                .map(|s| norm(s))
                .unwrap_or_else(|| "0".to_string());
            let arg_slot = st.slot(&arg)?;
            asm.push_str(&format!("    mov {}, {}\n", ARG_REGS[0], tag));
            asm.push_str(&format!(
                "    mov {}, qword ptr {}\n",
                ARG_REGS[1], mem(arg_slot)
            ));
            asm.push_str("    call lo_box\n");
            if let Some(lhs) = lhs {
                let dst = st.alloc_slot(lhs)?;
                asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
                st.reg_ty.insert(lhs.to_string(), XTy::Box);
            }
            return Ok(());
        }

        if matches!(
            raw_name,
            "alloc_qubit" | "H" | "CNOT" | "KW_MEASURE" | "measure"
        ) {
            return Err(BackendError::UnsupportedInstruction(format!(
                "x86_64 backend: quantum intrinsic {} is not implemented; use --backend c or --backend llvm",
                raw_name
            )));
        }

        let sig = info.sigs.get(raw_name).cloned();
        let callee = if raw_name == "main" {
            "main".to_string()
        } else if info.defined.contains(raw_name) {
            format!("lo_{}", self.sanitize(raw_name))
        } else {
            self.sanitize(raw_name)
        };

        let args = split_args(args_inner);
        if args.len() > ARG_REGS.len() {
            return Err(BackendError::UnsupportedInstruction(format!(
                "x86_64 backend: call to {} has {} arguments (max {})",
                raw_name,
                args.len(),
                ARG_REGS.len()
            )));
        }
        for (idx, arg) in args.iter().enumerate() {
            let reg = norm(arg);
            let slot = st.slot(&reg)?;
            let ty = sig
                .as_ref()
                .and_then(|s| s.params.get(idx).map(|(ty, _)| ty.clone()))
                .unwrap_or_else(|| st.value_ty(&reg));
            if ty.is_float() {
                asm.push_str(&format!(
                    "    movsd xmm{}, qword ptr {}\n",
                    idx,
                    mem(slot)
                ));
            } else {
                asm.push_str(&format!(
                    "    mov {}, qword ptr {}\n",
                    ARG_REGS[idx],
                    mem(slot)
                ));
            }
        }

        asm.push_str(&format!("    call {}\n", callee));

        if let Some(lhs) = lhs {
            let ret_ty = sig
                .as_ref()
                .map(|s| s.ret.clone())
                .unwrap_or(XTy::Int);
            let dst = st.alloc_slot(lhs)?;
            if ret_ty.is_float() {
                asm.push_str(&format!("    movsd qword ptr {}, xmm0\n", mem(dst)));
            } else if ret_ty.is_void() {
                asm.push_str(&format!("    mov qword ptr {}, 0\n", mem(dst)));
            } else {
                asm.push_str(&format!("    mov qword ptr {}, rax\n", mem(dst)));
            }
            st.reg_ty.insert(lhs.to_string(), ret_ty);
        }
        Ok(())
    }
}

fn mem(slot: i32) -> String {
    if slot < 0 {
        format!("[rbp - {}]", -slot)
    } else {
        format!("[rbp + {}]", slot)
    }
}

fn norm(reg: &str) -> String {
    reg.trim()
        .trim_start_matches('%')
        .trim_end_matches(',')
        .to_string()
}

fn split_args(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|a| a.trim().to_string())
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

fn two_args(rest: &str) -> (String, String) {
    let args = split_args(rest);
    (
        args.first().map(|s| norm(s)).unwrap_or_default(),
        args.get(1).map(|s| norm(s)).unwrap_or_default(),
    )
}

fn parse_fn_header(line: &str, include_prefix: bool) -> Option<(String, FnSig)> {
    let rest = if include_prefix {
        line.trim().strip_prefix("fn ")?
    } else {
        line.trim()
    };
    let (name, after) = rest.split_once(" : ")?;
    let open = after.find('(')?;
    let mut depth = 0i32;
    let mut close = None;
    for (offset, ch) in after[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let params_inner = after[open + 1..close].trim();
    let mut params = Vec::new();
    if !params_inner.is_empty() {
        for (idx, p) in split_top_level(params_inner).into_iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            let (ty, pname) = match p.rsplit_once(' ') {
                Some((ty, pname)) => (XTy::from_lir(ty), pname.trim().to_string()),
                None => (XTy::from_lir(p), format!("arg{}", idx)),
            };
            params.push((ty, pname));
        }
    }
    let arrow = after[close..].find("->")? + close;
    let ret_raw = after[arrow + 2..].trim().trim_end_matches('{').trim();
    Some((
        name.trim().to_string(),
        FnSig {
            params,
            ret: XTy::from_lir(ret_raw),
        },
    ))
}

fn parse_char_literal(raw: &str) -> i64 {
    let raw = raw.trim().trim_matches('\'');
    let mut chars = raw.chars();
    let Some(c) = chars.next() else {
        return 0;
    };
    if c == '\\' {
        match chars.next() {
            Some('n') => 10,
            Some('t') => 9,
            Some('r') => 13,
            Some('0') => 0,
            Some('\\') => 92,
            Some('\'') => 39,
            Some(other) => other as i64,
            None => 0,
        }
    } else {
        c as i64
    }
}

fn extract_string_bytes(rhs: &str) -> Vec<u8> {
    let start = match rhs.find('"') {
        Some(pos) => pos + 1,
        None => return Vec::new(),
    };
    let end = rhs.rfind('"').unwrap_or(rhs.len());
    if end <= start {
        return Vec::new();
    }
    decode_lir_escapes(&rhs[start..end])
}

fn decode_lir_escapes(raw: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        let Some(esc) = chars.next() else {
            out.push(b'\\');
            break;
        };
        match esc {
            'n' => out.push(b'\n'),
            't' => out.push(b'\t'),
            'r' => out.push(b'\r'),
            '0' => out.push(0),
            '\\' => out.push(b'\\'),
            '"' => out.push(b'"'),
            '\'' => out.push(b'\''),
            'u' => {
                if let Some('{') = chars.peek().copied() {
                    chars.next();
                    let mut hex = String::new();
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                        hex.push(c);
                    }
                    if let Ok(value) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(value) {
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                    }
                } else {
                    out.push(b'u');
                }
            }
            other => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out
}

/// Root registrations for one function frame. Pointer slots use the one-word
/// pointer map; integer/unknown slots stay conservative; scalar slots are not
/// registered. Array regions are registered conservatively when their element
/// type may hold pointers.
fn frame_root_registrations(st: &FnState) -> String {
    let mut out = String::new();
    let mut slots: Vec<(i32, &String)> = st.slots.iter().map(|(reg, &slot)| (slot, reg)).collect();
    slots.sort_by_key(|(slot, _)| *slot);
    for (slot, reg) in slots {
        match st.value_ty(reg) {
            XTy::Str | XTy::Ptr | XTy::Box => {
                out.push_str(&format!("    lea {}, {}\n", ARG_REGS[0], mem(slot)));
                out.push_str(&format!("    mov {}, 1\n", ARG_REGS[1]));
                out.push_str("    call lo_gc_root_add_typed\n");
            }
            XTy::Unknown => {
                out.push_str(&format!("    lea {}, {}\n", ARG_REGS[0], mem(slot)));
                out.push_str(&format!("    mov {}, 8\n", ARG_REGS[1]));
                out.push_str("    call lo_gc_root_add\n");
            }
            _ => {}
        }
    }
    let mut arrays: Vec<&ArrayInfo> = st.array_info.values().collect();
    arrays.sort_by_key(|info| info.base_slot);
    for info in arrays {
        for index in 0..info.len {
            let slot = info.base_slot + index as i32 * 8;
            match info.elem_ty {
                XTy::Str | XTy::Ptr | XTy::Box => {
                    out.push_str(&format!("    lea {}, {}\n", ARG_REGS[0], mem(slot)));
                    out.push_str(&format!("    mov {}, 1\n", ARG_REGS[1]));
                    out.push_str("    call lo_gc_root_add_typed\n");
                }
                XTy::Unknown => {
                    out.push_str(&format!("    lea {}, {}\n", ARG_REGS[0], mem(slot)));
                    out.push_str(&format!("    mov {}, 8\n", ARG_REGS[1]));
                    out.push_str("    call lo_gc_root_add\n");
                }
                _ => {}
            }
        }
    }
    out
}

impl Backend for X86_64Backend {
    fn name(&self) -> &'static str {
        "x86_64"
    }

    fn set_target_arch(&mut self, arch: &str) {
        self.target_arch = arch.to_string();
    }

    fn emit(
        &self,
        lir_source: &str,
        extra_objects: &[std::path::PathBuf],
    ) -> Result<Vec<u8>, BackendError> {
        let asm_source = self.emit_asm(lir_source)?;

        let td = TempDir::new("loc-x86_64")?;
        let temp_asm = td.path().join("loc-gen.s");
        let temp_bin = td.path().join("loc-gen-x86_64");

        fs::write(&temp_asm, &asm_source).map_err(BackendError::IoError)?;

        // Resolve clang: prefer PATH, fall back to common install locations
        // (absolute paths are only offered when they exist on this machine).
        let clang_candidates = crate::backend::compiler_candidates();
        let mut clang_path = None;
        for c in &clang_candidates {
            if Command::new(c).arg("--version").output().is_ok() {
                clang_path = Some(c.clone());
                break;
            }
        }
        let clang_path = clang_path.unwrap_or_else(|| "clang".to_string());
        let mut args = Vec::new();
        #[cfg(target_os = "windows")]
        args.push("-Wl,/SUBSYSTEM:CONSOLE");
        #[cfg(not(target_os = "windows"))]
        args.push("-pthread");
        args.push("-O3");
        args.push(crate::backend::target_march(&self.target_arch));
        args.push("-o");
        args.push(temp_bin.to_str().unwrap());
        args.push(temp_asm.to_str().unwrap());
        // Append extra object files (e.g. from lo-bin-addon) for linking.
        for obj in extra_objects {
            args.push(obj.to_str().unwrap_or(""));
        }
        // Link thread kernels (spawn_thread, join_thread, mutexes, etc.)
        let kernels_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../stdlib/thread/thread_kernels.c");
        if kernels_path.exists() {
            args.push(kernels_path.to_str().unwrap());
        }
        // Link the GC runtime and option/result kernels together, routing
        // lo_box allocations through lo_alloc (the frame is registered as roots).
        let combined_kernels = td.path().join("gc_option_kernels.c");
        fs::write(
            &combined_kernels,
            format!(
                "#ifndef _WIN32\n#ifndef _POSIX_C_SOURCE\n#define _POSIX_C_SOURCE 200809L\n#endif\n#endif\n\
                 #include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}\n\
                 #define malloc(size) lo_alloc((size), 8)\n{}\n#undef malloc\n",
                crate::backend::c::GC_RUNTIME_C,
                crate::backend::c::OPTION_RUNTIME_C
            ),
        )
        .map_err(BackendError::IoError)?;
        args.push(combined_kernels.to_str().unwrap());
        // Link profile kernels (monotonic clock for std.profile).
        let profile_kernels_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../stdlib/profile/profile_kernels.c");
        if profile_kernels_path.exists() {
            args.push(profile_kernels_path.to_str().unwrap());
        }
        let status = Command::new(clang_path)
            .args(&args)
            .status()
            .map_err(BackendError::IoError)?;

        if !status.success() {
            return Err(BackendError::LinkerError(format!(
                "clang failed; ASM source at {}",
                temp_asm.display()
            )));
        }

        fs::read(&temp_bin).map_err(BackendError::IoError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize() {
        let backend = X86_64Backend::new();
        assert_eq!(backend.sanitize("hello"), "hello");
        assert_eq!(backend.sanitize("foo_bar"), "foo_bar");
    }

    #[test]
    fn test_emit_asm_header() {
        let backend = X86_64Backend::new();
        let asm = backend
            .emit_asm("lir 1.2.0\nmodule main {\n}\n")
            .expect("empty module");
        assert!(asm.contains("Generated by loc"));
        assert!(asm.contains(".intel_syntax noprefix"));
    }

    #[test]
    fn test_alloc_store_load_roundtrip() {
        let backend = X86_64Backend::new();
        let lir = "lir 1.2.0\nmodule main {\n  fn main : () -> unit\n  entry:\n    %r1 = alloca i32\n    %r2 = const.int 42\n    store %r1, %r2\n    %r3 = load %r1\n    ret unit\n  }\n}\n";
        let asm = backend.emit_asm(lir).expect("assembly");
        assert!(asm.contains("mov qword ptr [rbp - 16], 42"));
        assert!(asm.contains("mov rax, qword ptr [rbp - 8]"));
    }

    #[test]
    fn test_frame_root_registrations() {
        let sig = FnSig {
            params: vec![],
            ret: XTy::Unit,
        };
        let mut st = FnState::new("f", &sig);
        st.slots.insert("r1".into(), -8);
        st.reg_ty.insert("r1".into(), XTy::Str);
        st.slots.insert("r2".into(), -16);
        st.reg_ty.insert("r2".into(), XTy::Box);
        st.slots.insert("r3".into(), -24);
        st.reg_ty.insert("r3".into(), XTy::Bool);
        st.slots.insert("r4".into(), -32);
        st.reg_ty.insert("r4".into(), XTy::Int);
        let out = frame_root_registrations(&st);
        assert!(out.contains("lo_gc_root_add_typed"));
        assert!(!out.contains("lo_gc_root_add\n"));
        assert!(!out.contains("[rbp - 24]"));
        assert!(!out.contains("[rbp - 32]"));
        assert_eq!(out.matches("call lo_gc_root_add_typed").count(), 2);
    }
}

//! LLVM IR backend for Lingua Omnibus.
//!
//! The backend deliberately mirrors the C backend's type choices so that
//! both emit the same observable behavior for the supported LIR subset.

use crate::backend::{Backend, BackendError};
use crate::backend::temp::TempDir;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::process::Command;

/// Embedded string kernels for `std.string` (mirrors `STRING_RUNTIME_C`).
/// Extended std.string kernels (stdlib/string/string_kernels.c) are compiled
/// and linked next to the IR; these are their declarations.
const STRING_KERNELS_DECL_LLVM: &str = r#"
declare i8* @lo_str_trim(i8*)
declare i32 @lo_str_index_of(i8*, i8*)
declare i8* @lo_str_substring(i8*, i32, i32)
declare i8* @lo_str_repeat(i8*, i32)
declare i32 @lo_str_char_at(i8*, i32)
declare i8* @lo_i64_to_str(i64)
declare i32 @lo_str_parse_int(i8*)
"#;

/// `lo_str_contains` returns i1 for LLVM (`bool` in LIR); C uses int.
const STRING_RUNTIME_LLVM: &str = r#"
declare i64 @strlen(i8*)
declare i8* @malloc(i64)
declare i8* @lo_alloc(i64, i64)
declare i8* @lo_alloc_typed(i64, i64, i32)
declare i8* @strstr(i8*, i8*)

define i32 @lo_str_len(i8* %s) {
entry:
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %inext, %body ]
  %n = phi i32 [ 0, %entry ], [ %nnext, %body ]
  %p = getelementptr inbounds i8, i8* %s, i64 %i
  %c = load i8, i8* %p
  %c32 = zext i8 %c to i32
  %done = icmp eq i32 %c32, 0
  br i1 %done, label %exit, label %body
body:
  %top5 = lshr i32 %c32, 5
  %is1 = icmp eq i32 %top5, 6
  %top4 = lshr i32 %c32, 4
  %is2 = icmp eq i32 %top4, 14
  %top3 = lshr i32 %c32, 3
  %is3 = icmp eq i32 %top3, 30
  %len4 = select i1 %is3, i32 4, i32 1
  %len3 = select i1 %is2, i32 3, i32 %len4
  %len2 = select i1 %is1, i32 2, i32 %len3
  %ascii = icmp slt i32 %c32, 128
  %adv = select i1 %ascii, i32 1, i32 %len2
  %adv64 = zext i32 %adv to i64
  %inext = add i64 %i, %adv64
  %nnext = add i32 %n, 1
  br label %loop
exit:
  ret i32 %n
}

define i8* @lo_str_concat(i8* %a, i8* %b) {
entry:
  %la = call i64 @strlen(i8* %a)
  %lb = call i64 @strlen(i8* %b)
  %total = add i64 %la, %lb
  %total1 = add i64 %total, 1
  %mem = call i8* @lo_alloc_typed(i64 %total1, i64 8, i32 2)
  call void @llvm.memcpy.p0i8.p0i8.i64(i8* %mem, i8* %a, i64 %la, i1 false)
  %dst1 = getelementptr inbounds i8, i8* %mem, i64 %la
  call void @llvm.memcpy.p0i8.p0i8.i64(i8* %dst1, i8* %b, i64 %lb, i1 false)
  %nul = getelementptr inbounds i8, i8* %mem, i64 %total
  store i8 0, i8* %nul
  ret i8* %mem
}

define i1 @lo_str_contains(i8* %s, i8* %sub) {
entry:
  %found = call i8* @strstr(i8* %s, i8* %sub)
  %nonnull = icmp ne i8* %found, null
  ret i1 %nonnull
}

define i8* @lo_str_to_upper(i8* %s) {
entry:
  %n = call i64 @strlen(i8* %s)
  %n1 = add i64 %n, 1
  %mem = call i8* @lo_alloc_typed(i64 %n1, i64 8, i32 2)
  call void @llvm.memcpy.p0i8.p0i8.i64(i8* %mem, i8* %s, i64 %n1, i1 false)
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %inext, %body ]
  %done = icmp sge i64 %i, %n
  br i1 %done, label %exit, label %body
body:
  %srcp = getelementptr inbounds i8, i8* %mem, i64 %i
  %c = load i8, i8* %srcp
  %c32 = zext i8 %c to i32
  %islo = icmp sge i32 %c32, 97
  %islo2 = icmp sle i32 %c32, 122
  %lower = and i1 %islo, %islo2
  %upperc = sub i32 %c32, 32
  %sel = select i1 %lower, i32 %upperc, i32 %c32
  %trunc = trunc i32 %sel to i8
  store i8 %trunc, i8* %srcp
  %inext = add i64 %i, 1
  br label %loop
exit:
  ret i8* %mem
}

define i8* @lo_str_to_lower(i8* %s) {
entry:
  %n = call i64 @strlen(i8* %s)
  %n1 = add i64 %n, 1
  %mem = call i8* @lo_alloc_typed(i64 %n1, i64 8, i32 2)
  call void @llvm.memcpy.p0i8.p0i8.i64(i8* %mem, i8* %s, i64 %n1, i1 false)
  br label %loop
loop:
  %i = phi i64 [ 0, %entry ], [ %inext, %body ]
  %done = icmp sge i64 %i, %n
  br i1 %done, label %exit, label %body
body:
  %srcp = getelementptr inbounds i8, i8* %mem, i64 %i
  %c = load i8, i8* %srcp
  %c32 = zext i8 %c to i32
  %isup = icmp sge i32 %c32, 65
  %isup2 = icmp sle i32 %c32, 90
  %upper = and i1 %isup, %isup2
  %lowerc = add i32 %c32, 32
  %sel = select i1 %upper, i32 %lowerc, i32 %c32
  %trunc = trunc i32 %sel to i8
  store i8 %trunc, i8* %srcp
  %inext = add i64 %i, 1
  br label %loop
exit:
  ret i8* %mem
}
"#;

/// Embedded in-memory keyed-table database for `std.db`. Spec-0.1 subset:
/// string values keyed by (table, key); no schema, WHERE, persistence, or
/// full ACID. Allocations returned/owned are process-lifetime (not freed).
const DB_RUNTIME_LLVM: &str = r#"
@lo_db_tables = internal global [128 x i8*] zeroinitializer
@lo_db_tbl = internal global [1024 x i8*] zeroinitializer
@lo_db_key = internal global [1024 x i8*] zeroinitializer
@lo_db_val = internal global [1024 x i8*] zeroinitializer
@lo_db_table_len = internal global i32 0
@lo_db_row_len = internal global i32 0
@lo_db_empty = internal constant [1 x i8] [i8 0]

define i8* @lo_db_dup(i8* %s) {
entry:
  %n = call i64 @strlen(i8* %s)
  %n1 = add i64 %n, 1
  %mem = call i8* @lo_alloc_typed(i64 %n1, i64 8, i32 2)
  call void @llvm.memcpy.p0i8.p0i8.i64(i8* %mem, i8* %s, i64 %n1, i1 false)
  ret i8* %mem
}

define i32 @lo_db_table_exists(i8* %name) {
entry:
  %n = load i32, i32* @lo_db_table_len
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %inext, %nope ]
  %done = icmp sge i32 %i, %n
  br i1 %done, label %no, label %check
check:
  %ip = sext i32 %i to i64
  %p = getelementptr inbounds [128 x i8*], [128 x i8*]* @lo_db_tables, i64 0, i64 %ip
  %t = load i8*, i8** %p
  %cmp = call i32 @strcmp(i8* %t, i8* %name)
  %match = icmp eq i32 %cmp, 0
  br i1 %match, label %yes, label %nope
nope:
  %inext = add i32 %i, 1
  br label %loop
yes:
  ret i32 1
no:
  ret i32 0
}

define i32 @lo_db_find(i8* %table, i8* %key) {
entry:
  %n = load i32, i32* @lo_db_row_len
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %inext, %nope ]
  %done = icmp sge i32 %i, %n
  br i1 %done, label %notfound, label %check
check:
  %ip = sext i32 %i to i64
  %tptr = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_tbl, i64 0, i64 %ip
  %t = load i8*, i8** %tptr
  %kptr = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_key, i64 0, i64 %ip
  %k = load i8*, i8** %kptr
  %tcmp = call i32 @strcmp(i8* %t, i8* %table)
  %kcmp = call i32 @strcmp(i8* %k, i8* %key)
  %tmatch = icmp eq i32 %tcmp, 0
  %kmatch = icmp eq i32 %kcmp, 0
  %both = and i1 %tmatch, %kmatch
  br i1 %both, label %found, label %nope
nope:
  %inext = add i32 %i, 1
  br label %loop
found:
  ret i32 %i
notfound:
  ret i32 -1
}

define i1 @lo_db_create_table(i8* %name) {
entry:
  %ex = call i32 @lo_db_table_exists(i8* %name)
  %ex_b = icmp ne i32 %ex, 0
  br i1 %ex_b, label %no, label %check_cap
check_cap:
  %n = load i32, i32* @lo_db_table_len
  %cap_ok = icmp slt i32 %n, 128
  br i1 %cap_ok, label %append, label %no
append:
  %np = sext i32 %n to i64
  %dup = call i8* @lo_db_dup(i8* %name)
  %p = getelementptr inbounds [128 x i8*], [128 x i8*]* @lo_db_tables, i64 0, i64 %np
  store i8* %dup, i8** %p
  %n1 = add i32 %n, 1
  store i32 %n1, i32* @lo_db_table_len
  ret i1 true
no:
  ret i1 false
}

define i1 @lo_db_insert(i8* %table, i8* %key, i8* %value) {
entry:
  %te = call i32 @lo_db_table_exists(i8* %table)
  %te_b = icmp ne i32 %te, 0
  br i1 %te_b, label %check_dup, label %no
check_dup:
  %existing = call i32 @lo_db_find(i8* %table, i8* %key)
  %dup = icmp sge i32 %existing, 0
  br i1 %dup, label %no, label %check_cap
check_cap:
  %n = load i32, i32* @lo_db_row_len
  %cap_ok = icmp slt i32 %n, 1024
  br i1 %cap_ok, label %append, label %no
append:
  %np = sext i32 %n to i64
  %dup_table = call i8* @lo_db_dup(i8* %table)
  %dup_key = call i8* @lo_db_dup(i8* %key)
  %dup_val = call i8* @lo_db_dup(i8* %value)
  %p1 = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_tbl, i64 0, i64 %np
  store i8* %dup_table, i8** %p1
  %p2 = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_key, i64 0, i64 %np
  store i8* %dup_key, i8** %p2
  %p3 = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_val, i64 0, i64 %np
  store i8* %dup_val, i8** %p3
  %n1 = add i32 %n, 1
  store i32 %n1, i32* @lo_db_row_len
  ret i1 true
no:
  ret i1 false
}

define i8* @lo_db_select(i8* %table, i8* %key) {
entry:
  %idx = call i32 @lo_db_find(i8* %table, i8* %key)
  %isfound = icmp sge i32 %idx, 0
  br i1 %isfound, label %found, label %notfound
found:
  %ip = sext i32 %idx to i64
  %p = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_val, i64 0, i64 %ip
  %v = load i8*, i8** %p
  ret i8* %v
notfound:
  %e = getelementptr inbounds [1 x i8], [1 x i8]* @lo_db_empty, i64 0, i64 0
  ret i8* %e
}

define i1 @lo_db_update(i8* %table, i8* %key, i8* %value) {
entry:
  %idx = call i32 @lo_db_find(i8* %table, i8* %key)
  %isfound = icmp sge i32 %idx, 0
  br i1 %isfound, label %apply, label %no
apply:
  %ip = sext i32 %idx to i64
  %dupv = call i8* @lo_db_dup(i8* %value)
  %p = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_val, i64 0, i64 %ip
  store i8* %dupv, i8** %p
  ret i1 true
no:
  ret i1 false
}

define i1 @lo_db_delete(i8* %table, i8* %key) {
entry:
  %idx = call i32 @lo_db_find(i8* %table, i8* %key)
  %isfound = icmp sge i32 %idx, 0
  br i1 %isfound, label %remove, label %no
remove:
  %n = load i32, i32* @lo_db_row_len
  %last = sub i32 %n, 1
  %lastp = sext i32 %last to i64
  %ip = sext i32 %idx to i64
  %notlast = icmp ne i32 %idx, %last
  br i1 %notlast, label %swap, label %shrink
swap:
  ; move last row into idx
  %src_t = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_tbl, i64 0, i64 %lastp
  %src_k = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_key, i64 0, i64 %lastp
  %src_v = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_val, i64 0, i64 %lastp
  %dst_t = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_tbl, i64 0, i64 %ip
  %dst_k = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_key, i64 0, i64 %ip
  %dst_v = getelementptr inbounds [1024 x i8*], [1024 x i8*]* @lo_db_val, i64 0, i64 %ip
  %vt = load i8*, i8** %src_t
  %vk = load i8*, i8** %src_k
  %vv = load i8*, i8** %src_v
  store i8* %vt, i8** %dst_t
  store i8* %vk, i8** %dst_k
  store i8* %vv, i8** %dst_v
  br label %shrink
shrink:
  store i32 %last, i32* @lo_db_row_len
  ret i1 true
no:
  ret i1 false
}
"#;

pub struct LlvmBackend {
    target_arch: String,
}

/// Deterministic state-vector simulator emitted as LLVM IR.
///
/// Mirrors the C runtime: up to 20 qubits, measurement picks the most
/// probable outcome (ties resolve to 0) and collapses the state so output
/// is reproducible across runs and backends.
const QUANTUM_RUNTIME_LLVM: &str = r#"
declare double @sqrt(double)

@lo_q_re = internal global [1048576 x double] zeroinitializer
@lo_q_im = internal global [1048576 x double] zeroinitializer
@lo_q_count = internal global i32 0

define i32 @lo_q_alloc() {
entry:
  %n = load i32, i32* @lo_q_count
  %ok = icmp slt i32 %n, 20
  br i1 %ok, label %alloc, label %fail
alloc:
  %next = add i32 %n, 1
  store i32 %next, i32* @lo_q_count
  %first = icmp eq i32 %n, 0
  br i1 %first, label %init, label %done
init:
  %initp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 0
  store double 1.0, double* %initp
  br label %done
done:
  ret i32 %n
fail:
  ret i32 -1
}

define i32 @lo_q_h(i32 %q) {
entry:
  %n = load i32, i32* @lo_q_count
  %size = shl i32 1, %n
  %mask = shl i32 1, %q
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %inext, %cont ]
  %done = icmp sge i32 %i, %size
  br i1 %done, label %exit, label %body
body:
  %and = and i32 %i, %mask
  %iszero = icmp eq i32 %and, 0
  br i1 %iszero, label %apply, label %cont
apply:
  %j = or i32 %i, %mask
  %ip = sext i32 %i to i64
  %jp = sext i32 %j to i64
  %arep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %ip
  %aimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %ip
  %brep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %jp
  %bimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %jp
  %are = load double, double* %arep
  %aim = load double, double* %aimp
  %bre = load double, double* %brep
  %bim = load double, double* %bimp
  %sumre = fadd double %are, %bre
  %sumim = fadd double %aim, %bim
  %difre = fsub double %are, %bre
  %difim = fsub double %aim, %bim
  %neware = fmul double %sumre, 0.7071067811865476
  %newaim = fmul double %sumim, 0.7071067811865476
  %newbre = fmul double %difre, 0.7071067811865476
  %newbim = fmul double %difim, 0.7071067811865476
  store double %neware, double* %arep
  store double %newaim, double* %aimp
  store double %newbre, double* %brep
  store double %newbim, double* %bimp
  br label %cont
cont:
  %inext = add i32 %i, 1
  br label %loop
exit:
  ret i32 %q
}

define i32 @lo_q_cnot(i32 %c, i32 %t) {
entry:
  %n = load i32, i32* @lo_q_count
  %size = shl i32 1, %n
  %cmask = shl i32 1, %c
  %tmask = shl i32 1, %t
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %inext, %cont ]
  %done = icmp sge i32 %i, %size
  br i1 %done, label %exit, label %body
body:
  %cbits = and i32 %i, %cmask
  %cset = icmp ne i32 %cbits, 0
  %tbits = and i32 %i, %tmask
  %tclear = icmp eq i32 %tbits, 0
  %swap = and i1 %cset, %tclear
  br i1 %swap, label %do_swap, label %cont
do_swap:
  %j = xor i32 %i, %tmask
  %ip = sext i32 %i to i64
  %jp = sext i32 %j to i64
  %arep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %ip
  %aimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %ip
  %brep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %jp
  %bimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %jp
  %are = load double, double* %arep
  %aim = load double, double* %aimp
  %bre = load double, double* %brep
  %bim = load double, double* %bimp
  store double %bre, double* %arep
  store double %bim, double* %aimp
  store double %are, double* %brep
  store double %aim, double* %bimp
  br label %cont
cont:
  %inext = add i32 %i, 1
  br label %loop
exit:
  ret i32 %c
}

define i32 @lo_q_measure(i32 %q) {
entry:
  %n = load i32, i32* @lo_q_count
  %size = shl i32 1, %n
  %mask = shl i32 1, %q
  br label %sum_loop
sum_loop:
  %i = phi i32 [ 0, %entry ], [ %inext, %sum_cont ]
  %p = phi double [ 0.0, %entry ], [ %pnext, %sum_cont ]
  %sumdone = icmp sge i32 %i, %size
  br i1 %sumdone, label %sum_done, label %sum_body
sum_body:
  %and = and i32 %i, %mask
  %iszero = icmp eq i32 %and, 0
  br i1 %iszero, label %accum, label %sum_cont
accum:
  %ip = sext i32 %i to i64
  %arep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %ip
  %aimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %ip
  %are = load double, double* %arep
  %aim = load double, double* %aimp
  %re2 = fmul double %are, %are
  %im2 = fmul double %aim, %aim
  %pnew = fadd double %re2, %im2
  %pacc = fadd double %p, %pnew
  br label %sum_cont
sum_cont:
  %pnext = phi double [ %p, %sum_body ], [ %pacc, %accum ]
  %inext = add i32 %i, 1
  br label %sum_loop
sum_done:
  %pick0 = fcmp oge double %p, 0.5
  %result = select i1 %pick0, i32 0, i32 1
  %oneminus = fsub double 1.0, %p
  %pr = select i1 %pick0, double %p, double %oneminus
  %root = call double @sqrt(double %pr)
  %scale = fdiv double 1.0, %root
  %rmask = shl i32 %result, %q
  br label %col_loop
col_loop:
  %ci = phi i32 [ 0, %sum_done ], [ %cinext, %col_cont ]
  %coldone = icmp sge i32 %ci, %size
  br i1 %coldone, label %col_exit, label %col_body
col_body:
  %cbits = and i32 %ci, %mask
  %matches = icmp eq i32 %cbits, %rmask
  br i1 %matches, label %col_scale, label %col_zero
col_scale:
  %cip = sext i32 %ci to i64
  %crep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %cip
  %cimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %cip
  %cre = load double, double* %crep
  %cim = load double, double* %cimp
  %sre = fmul double %cre, %scale
  %sim = fmul double %cim, %scale
  store double %sre, double* %crep
  store double %sim, double* %cimp
  br label %col_cont
col_zero:
  %zip = sext i32 %ci to i64
  %zrep = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_re, i64 0, i64 %zip
  %zimp = getelementptr inbounds [1048576 x double], [1048576 x double]* @lo_q_im, i64 0, i64 %zip
  store double 0.0, double* %zrep
  store double 0.0, double* %zimp
  br label %col_cont
col_cont:
  %cinext = add i32 %ci, 1
  br label %col_loop
col_exit:
  ret i32 %result
}
"#;

#[derive(Clone, Debug, PartialEq)]
enum LlTy {
    Void,
    I1,
    I8,
    I16,
    I32,
    I64,
    /// A GC-managed pointer stored in an i64 word (boxed option/result,
    /// closure environment). Distinct from a plain `I64` integer.
    Box,
    F32,
    F64,
    Str,
    Ptr(Box<LlTy>),
    /// First-class function value (TYPE-017): stored as `i8*`, with the
    /// signature kept for indirect calls.
    Fn(Vec<LlTy>, Box<LlTy>),
    Array(Box<LlTy>, usize),
    Vec(usize, Box<LlTy>),
    Opaque,
}

impl LlTy {
    fn ir(&self) -> String {
        match self {
            LlTy::Void => "void".into(),
            LlTy::I1 => "i1".into(),
            LlTy::I8 => "i8".into(),
            LlTy::I16 => "i16".into(),
            LlTy::I32 => "i32".into(),
            LlTy::I64 => "i64".into(),
            LlTy::Box => "i64".into(),
            LlTy::F32 => "float".into(),
            LlTy::F64 => "double".into(),
            LlTy::Str => "i8*".into(),
            LlTy::Ptr(inner) => format!("{}*", inner.ir()),
            LlTy::Fn(_, _) => "i8*".into(),
            LlTy::Array(elem, len) => format!("[{} x {}]", (*len).max(1), elem.ir()),
            LlTy::Vec(len, elem) => format!("<{} x {}>", (*len).max(1), elem.ir()),
            LlTy::Opaque => "i32".into(),
        }
    }

    fn is_int(&self) -> bool {
        matches!(
            self,
            LlTy::I1 | LlTy::I8 | LlTy::I16 | LlTy::I32 | LlTy::I64 | LlTy::Box | LlTy::Opaque
        )
    }

    fn is_float(&self) -> bool {
        matches!(self, LlTy::F32 | LlTy::F64)
    }

    fn bit_width(&self) -> u32 {
        match self {
            LlTy::I1 => 1,
            LlTy::I8 => 8,
            LlTy::I16 => 16,
            LlTy::I32 | LlTy::Opaque => 32,
            LlTy::I64 => 64,
            LlTy::Box => 64,
            _ => 0,
        }
    }

    fn zero(&self) -> String {
        match self {
            LlTy::Void => String::new(),
            LlTy::I1 => "false".into(),
            LlTy::I8 | LlTy::I16 | LlTy::I32 | LlTy::I64 | LlTy::Box | LlTy::Opaque => "0".into(),
            LlTy::F32 | LlTy::F64 => "0.0".into(),
            LlTy::Str | LlTy::Ptr(_) | LlTy::Fn(_, _) => "null".into(),
            LlTy::Array(_, _) | LlTy::Vec(_, _) => "zeroinitializer".into(),
        }
    }

    /// Size in bytes (used to register alloca regions as GC roots).
    fn byte_size(&self) -> usize {
        match self {
            LlTy::Void => 0,
            LlTy::I1 | LlTy::I8 => 1,
            LlTy::I16 => 2,
            LlTy::I32 | LlTy::F32 | LlTy::Opaque => 4,
            LlTy::I64 | LlTy::Box | LlTy::F64 | LlTy::Str | LlTy::Ptr(_) | LlTy::Fn(_, _) => 8,
            LlTy::Array(elem, len) => elem.byte_size() * (*len).max(1),
            LlTy::Vec(len, elem) => elem.byte_size() * (*len).max(1),
        }
    }
}

#[derive(Clone, Debug)]
struct LlFnSig {
    params: Vec<(LlTy, String)>,
    ret: LlTy,
}

struct FnGen<'a> {
    sigs: &'a HashMap<String, LlFnSig>,
    externs: &'a HashSet<String>,
    strings_by_line: &'a HashMap<usize, usize>,
    strings: &'a [Vec<u8>],
    env_maps: Vec<String>,
    env_index: usize,
    values: HashMap<String, LlTy>,
    slots: HashMap<String, LlTy>,
    ret: LlTy,
    tmp: usize,
}

impl<'a> FnGen<'a> {
    fn new(
        sig: &LlFnSig,
        sigs: &'a HashMap<String, LlFnSig>,
        externs: &'a HashSet<String>,
        strings_by_line: &'a HashMap<usize, usize>,
        strings: &'a [Vec<u8>],
        env_maps: Vec<String>,
    ) -> Self {
        let mut values = HashMap::new();
        for (ty, name) in &sig.params {
            values.insert(sanitize_ident(name), ty.clone());
        }
        FnGen {
            sigs,
            externs,
            strings_by_line,
            strings,
            env_maps,
            env_index: 0,
            values,
            slots: HashMap::new(),
            ret: sig.ret.clone(),
            tmp: 0,
        }
    }

    fn fresh(&mut self) -> String {
        self.tmp += 1;
        format!("t{}", self.tmp)
    }

    fn value_type(&self, reg: &str) -> Result<LlTy, BackendError> {
        self.values.get(reg).cloned().ok_or_else(|| {
            BackendError::UnsupportedInstruction(format!(
                "unknown type for register `%{}`",
                reg
            ))
        })
    }

    fn convert(
        &mut self,
        out: &mut String,
        val: &str,
        from: &LlTy,
        to: &LlTy,
    ) -> Result<String, BackendError> {
        if from == to {
            return Ok(format!("%{}", val));
        }
        let tmp = self.fresh();
        match (from, to) {
            // Same 64-bit storage; only the GC classification differs.
            (LlTy::Box, LlTy::I64) | (LlTy::I64, LlTy::Box) => {
                return Ok(format!("%{}", val));
            }
            (LlTy::I1, to) if to.is_int() => {
                out.push_str(&format!(
                    "  %{} = zext i1 %{} to {}\n",
                    tmp,
                    val,
                    to.ir()
                ));
            }
            (from, LlTy::I1) if from.is_int() => {
                out.push_str(&format!(
                    "  %{} = icmp ne {} %{}, 0\n",
                    tmp,
                    from.ir(),
                    val
                ));
            }
            (from, to) if from.is_int() && to.is_int() => {
                if from.bit_width() < to.bit_width() {
                    out.push_str(&format!(
                        "  %{} = sext {} %{} to {}\n",
                        tmp,
                        from.ir(),
                        val,
                        to.ir()
                    ));
                } else {
                    out.push_str(&format!(
                        "  %{} = trunc {} %{} to {}\n",
                        tmp,
                        from.ir(),
                        val,
                        to.ir()
                    ));
                }
            }
            (from, LlTy::F64) if from.is_int() => {
                out.push_str(&format!(
                    "  %{} = sitofp {} %{} to double\n",
                    tmp,
                    from.ir(),
                    val
                ));
            }
            (from, LlTy::F32) if from.is_int() => {
                out.push_str(&format!(
                    "  %{} = sitofp {} %{} to float\n",
                    tmp,
                    from.ir(),
                    val
                ));
            }
            (LlTy::F32, LlTy::F64) => {
                out.push_str(&format!("  %{} = fpext float %{} to double\n", tmp, val));
            }
            (LlTy::F64, LlTy::F32) => {
                out.push_str(&format!("  %{} = fptrunc double %{} to float\n", tmp, val));
            }
            (from, to) if from.is_float() && to.is_int() => {
                out.push_str(&format!(
                    "  %{} = fptosi {} %{} to {}\n",
                    tmp,
                    from.ir(),
                    val,
                    to.ir()
                ));
            }
            (LlTy::Str, LlTy::Ptr(_)) | (LlTy::Ptr(_), LlTy::Str) => {
                out.push_str(&format!(
                    "  %{} = bitcast {} %{} to {}\n",
                    tmp,
                    from.ir(),
                    val,
                    to.ir()
                ));
            }
            (LlTy::Str, to) if to.is_int() => {
                out.push_str(&format!(
                    "  %{} = ptrtoint i8* %{} to {}\n",
                    tmp,
                    val,
                    to.ir()
                ));
            }
            (LlTy::Ptr(from_inner), LlTy::Ptr(to_inner)) => {
                if **from_inner == **to_inner {
                    return Ok(format!("%{}", val));
                }
                out.push_str(&format!(
                    "  %{} = bitcast {} %{} to {}\n",
                    tmp,
                    from.ir(),
                    val,
                    to.ir()
                ));
            }
            (LlTy::Fn(_, _), LlTy::Str) | (LlTy::Str, LlTy::Fn(_, _)) => {
                // Both are i8* at the representation level.
                return Ok(format!("%{}", val));
            }
            (from, LlTy::Str) if from.is_int() => {
                out.push_str(&format!(
                    "  %{} = inttoptr {} %{} to i8*\n",
                    tmp,
                    from.ir(),
                    val
                ));
            }
            (LlTy::Fn(_, _), to) if to.is_int() => {
                out.push_str(&format!(
                    "  %{} = ptrtoint i8* %{} to {}\n",
                    tmp, val, to.ir()
                ));
            }
            (from, LlTy::Fn(_, _)) if from.is_int() => {
                out.push_str(&format!(
                    "  %{} = inttoptr {} %{} to i8*\n",
                    tmp,
                    from.ir(),
                    val
                ));
            }
            (LlTy::Ptr(_), to) if to.is_int() => {
                out.push_str(&format!(
                    "  %{} = ptrtoint {} %{} to {}\n",
                    tmp,
                    from.ir(),
                    val,
                    to.ir()
                ));
            }
            (from, LlTy::Ptr(_)) if from.is_int() => {
                out.push_str(&format!(
                    "  %{} = inttoptr {} %{} to {}\n",
                    tmp,
                    from.ir(),
                    val,
                    to.ir()
                ));
            }
            _ => {
                // No safe conversion exists: reject instead of silently
                // passing the wrongly-typed value through.
                return Err(BackendError::UnsupportedInstruction(format!(
                    "cannot convert {} to {}",
                    from.ir(),
                    to.ir()
                )));
            }
        }
        Ok(format!("%{}", tmp))
    }

    fn emit_instr(
        &mut self,
        line: &str,
        line_no: usize,
        out: &mut String,
    ) -> Result<(), BackendError> {
        if let Some((lhs_raw, rhs)) = split_assignment(line) {
            let lhs = sanitize_reg(lhs_raw);
            let op = rhs.split_whitespace().next().unwrap_or("");
            match op {
                "const.int" => {
                    let val = rhs["const.int".len()..].trim();
                    out.push_str(&format!("  %{} = add i32 0, {}\n", lhs, val));
                    self.values.insert(lhs, LlTy::I32);
                }
                "const.float" => {
                    let val = rhs["const.float".len()..].trim();
                    // Ensure the constant is a proper floating-point literal.
                    let val = if val.contains('.') {
                        val.to_string()
                    } else {
                        format!("{}.0", val)
                    };
                    out.push_str(&format!("  %{} = fadd double 0.0, {}\n", lhs, val));
                    self.values.insert(lhs, LlTy::F64);
                }
                "const.str" => {
                    if let Some(&idx) = self.strings_by_line.get(&line_no) {
                        let len = self
                            .strings
                            .get(idx)
                            .map(|bytes| bytes.len() + 1)
                            .unwrap_or(1);
                        out.push_str(&format!(
                            "  %{} = getelementptr inbounds [{} x i8], [{} x i8]* @.str{}, i64 0, i64 0\n",
                            lhs, len, len, idx
                        ));
                    } else {
                        out.push_str(&format!("  %{} = inttoptr i64 0 to i8*\n", lhs));
                    }
                    self.values.insert(lhs, LlTy::Str);
                }
                "const.bool" => {
                    let val = rhs["const.bool".len()..].trim();
                    out.push_str(&format!("  %{} = icmp ne i32 {}, 0\n", lhs, val));
                    self.values.insert(lhs, LlTy::I1);
                }
                "const.char" => {
                    let code = parse_char_literal(rhs["const.char".len()..].trim());
                    out.push_str(&format!("  %{} = add i8 0, {}\n", lhs, code));
                    self.values.insert(lhs, LlTy::I8);
                }
                "const.byte" => {
                    let val = rhs["const.byte".len()..].trim();
                    out.push_str(&format!("  %{} = add i8 0, {}\n", lhs, val));
                    self.values.insert(lhs, LlTy::I8);
                }
                "const.unit" => {
                    out.push_str(&format!("  %{} = add i32 0, 0\n", lhs));
                    self.values.insert(lhs, LlTy::I32);
                }
                "const.null" => {
                    // None: the option/result representation uses 0.
                    out.push_str(&format!("  %{} = add i64 0, 0\n", lhs));
                    self.values.insert(lhs, LlTy::Box);
                }
                "cast" => {
                    // `%r = cast %x as option<i32>` boxes the value (tag 1).
                    let rest = rhs["cast".len()..].trim();
                    let parts: Vec<&str> = rest.splitn(3, ' ').collect();
                    if parts.len() < 3 || parts[1] != "as" {
                        return Err(BackendError::ParseError(format!(
                            "malformed cast: {}",
                            line
                        )));
                    }
                    let src = sanitize_reg(parts[0]);
                    let target_raw = parts[2].trim();
                    if target_raw.starts_with("option<") || target_raw.starts_with("result<") {
                        let src_ty = self.value_type(&src)?;
                        let src_expr = self.convert(out, &src, &src_ty, &LlTy::I64)?;
                        out.push_str(&format!(
                            "  %{} = call i64 @lo_box(i32 1, i64 {})\n",
                            lhs, src_expr
                        ));
                        self.values.insert(lhs, LlTy::Box);
                    } else {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "cast to a non-option/result type: {}",
                            line
                        )));
                    }
                }
                "try" => {
                    // TYPE-035 propagation: return the operand when it is
                    // None/Err, otherwise extract the payload.
                    let src = sanitize_reg(rhs["try".len()..].trim());
                    let src_ty = self.value_type(&src)?;
                    let src_expr = self.convert(out, &src, &src_ty, &LlTy::I64)?;
                    let uniq = self.fresh();
                    let prop = format!("try_prop_{}", uniq);
                    let chk = format!("try_chk_{}", uniq);
                    let cont = format!("try_cont_{}", uniq);
                    let isnull = format!("try_isnull_{}", uniq);
                    let ptr = format!("try_ptr_{}", uniq);
                    let p32 = format!("try_p32_{}", uniq);
                    let tag = format!("try_tag_{}", uniq);
                    let iserr = format!("try_iserr_{}", uniq);
                    let payload = format!("try_payload_{}", uniq);
                    out.push_str(&format!(
                        "  %{isnull} = icmp eq i64 {src_expr}, 0\n \
                         br i1 %{isnull}, label %{prop}, label %{chk}\n\
                         {chk}:\n \
                         %{ptr} = inttoptr i64 {src_expr} to i64*\n \
                         %{p32} = bitcast i64* %{ptr} to i32*\n \
                         %{tag} = load i32, i32* %{p32}\n \
                         %{iserr} = icmp eq i32 %{tag}, 0\n \
                         br i1 %{iserr}, label %{prop}, label %{cont}\n\
                         {prop}:\n \
                         ret i64 {src_expr}\n\
                         {cont}:\n \
                         %{payload} = getelementptr i64, i64* %{ptr}, i64 1\n \
                         %{lhs} = load i64, i64* %{payload}\n"
                    ));
                    self.values.insert(lhs, LlTy::Box);
                }
                "const.fn" => {
                    // TYPE-017: a named function used as a value.
                    let fname = rhs["const.fn".len()..].trim();
                    let sig = self.sigs.get(fname).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(format!(
                            "unknown function `{}` in const.fn",
                            fname
                        ))
                    })?;
                    let closure_ty = LlTy::Fn(
                        sig.params.iter().map(|(ty, _)| ty.clone()).collect(),
                        Box::new(sig.ret.clone()),
                    );
                    let fn_ir = format!(
                        "{} ({})*",
                        sig.ret.ir(),
                        sig.params
                            .iter()
                            .map(|(ty, _)| ty.ir())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    let symbol = if self.externs.contains(fname) {
                        sanitize_ident(fname)
                    } else {
                        format!("lo_{}", sanitize_ident(fname))
                    };
                    out.push_str(&format!(
                        "  %{} = bitcast {} @{} to i8*\n",
                        lhs, fn_ir, symbol
                    ));
                    self.values.insert(lhs, closure_ty);
                }
                "alloc.env" => {
                    let n: usize = rhs["alloc.env".len()..]
                        .trim()
                        .split_whitespace()
                        .next()
                        .unwrap_or("0")
                        .parse()
                        .unwrap_or(0);
                    let map = self.env_maps.get(self.env_index).cloned().ok_or_else(|| {
                        BackendError::UnsupportedInstruction(
                            "missing environment descriptor".into(),
                        )
                    })?;
                    self.env_index += 1;
                    let tmp = self.fresh();
                    out.push_str(&format!(
                        "  %{} = call i8* @lo_alloc_map(i64 {}, i64 8, %lo_gc_map* @{})\n",
                        tmp,
                        n * 8,
                        map
                    ));
                    out.push_str(&format!("  %{} = ptrtoint i8* %{} to i64\n", lhs, tmp));
                    self.values.insert(lhs, LlTy::Box);
                }
                "untag.env" => {
                    let src = sanitize_reg(rhs["untag.env".len()..].trim());
                    let src_ty = self.value_type(&src)?;
                    let as_i64 = self.convert(out, &src, &src_ty, &LlTy::I64)?;
                    out.push_str(&format!("  %{} = and i64 {}, -2\n", lhs, as_i64));
                    self.values.insert(lhs, LlTy::Box);
                }
                "alloca" => {
                    let ty = parse_ll_type(rhs["alloca".len()..].trim());
                    out.push_str(&format!("  %{} = alloca {}\n", lhs, ty.ir()));
                    self.values
                        .insert(lhs.clone(), LlTy::Ptr(Box::new(ty.clone())));
                    self.slots.insert(lhs, ty);
                }
                "load" => {
                    let slot = sanitize_reg(rhs["load".len()..].trim());
                    if let Some(slot_ty) = self.slots.get(&slot).cloned() {
                        match slot_ty {
                            LlTy::Array(elem, len) => {
                                out.push_str(&format!(
                                    "  %{} = getelementptr inbounds [{} x {}], [{} x {}]* %{}, i64 0, i64 0\n",
                                    lhs,
                                    len.max(1),
                                    elem.ir(),
                                    len.max(1),
                                    elem.ir(),
                                    slot
                                ));
                                self.values.insert(lhs, LlTy::Ptr(elem));
                            }
                            other => {
                                out.push_str(&format!(
                                    "  %{} = load {}, {}* %{}\n",
                                    lhs,
                                    other.ir(),
                                    other.ir(),
                                    slot
                                ));
                                self.values.insert(lhs, other);
                            }
                        }
                    } else if let Some(value_ty) = self.values.get(&slot).cloned() {
                        if let LlTy::Ptr(inner) = value_ty {
                            out.push_str(&format!(
                                "  %{} = load {}, {}* %{}\n",
                                lhs,
                                inner.ir(),
                                inner.ir(),
                                slot
                            ));
                            self.values.insert(lhs, *inner);
                        } else {
                            out.push_str(&format!("  %{} = add i32 0, 0\n", lhs));
                            self.values.insert(lhs, LlTy::I32);
                        }
                    } else {
                        out.push_str(&format!("  %{} = add i32 0, 0\n", lhs));
                        self.values.insert(lhs, LlTy::I32);
                    }
                }
                "index" => {
                    let args = split_args(rhs["index".len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::ParseError(format!(
                            "malformed index: {}",
                            line
                        )));
                    }
                    let obj = sanitize_reg(args[0]);
                    let idx = sanitize_reg(args[1]);
                    let idx_ty = self.value_type(&idx)?;
                    let idx_expr = self.convert(out, &idx, &idx_ty, &LlTy::I64)?;
                    let obj_ty = self.value_type(&obj)?;
                    let elem_ty = match obj_ty {
                        LlTy::Ptr(inner) => match *inner {
                            LlTy::Array(ref elem, len) => {
                                let ptr = self.fresh();
                                out.push_str(&format!(
                                    "  %{} = getelementptr inbounds [{} x {}], [{} x {}]* %{}, i64 0, i64 {}\n",
                                    ptr,
                                    len.max(1),
                                    elem.ir(),
                                    len.max(1),
                                    elem.ir(),
                                    obj,
                                    idx_expr
                                ));
                                let loaded = self.fresh();
                                out.push_str(&format!(
                                    "  %{} = load {}, {}* %{}\n",
                                    loaded,
                                    elem.ir(),
                                    elem.ir(),
                                    ptr
                                ));
                                self.values.insert(lhs, (**elem).clone());
                                return Ok(());
                            }
                            other => other,
                        },
                        LlTy::Array(elem, len) => {
                            let ptr = self.fresh();
                            out.push_str(&format!(
                                "  %{} = getelementptr inbounds [{} x {}], [{} x {}]* %{}, i64 0, i64 {}\n",
                                ptr,
                                len.max(1),
                                elem.ir(),
                                len.max(1),
                                elem.ir(),
                                obj,
                                idx_expr
                            ));
                            let loaded = self.fresh();
                            out.push_str(&format!(
                                "  %{} = load {}, {}* %{}\n",
                                loaded,
                                elem.ir(),
                                elem.ir(),
                                ptr
                            ));
                            self.values.insert(lhs, *elem);
                            return Ok(());
                        }
                        LlTy::Str => LlTy::I8,
                        _ => LlTy::I32,
                    };
                    let ptr = self.fresh();
                    out.push_str(&format!(
                        "  %{} = getelementptr inbounds {}, {}* %{}, i64 {}\n",
                        ptr,
                        elem_ty.ir(),
                        elem_ty.ir(),
                        obj,
                        idx_expr
                    ));
                    out.push_str(&format!(
                        "  %{} = load {}, {}* %{}\n",
                        lhs,
                        elem_ty.ir(),
                        elem_ty.ir(),
                        ptr
                    ));
                    self.values.insert(lhs, elem_ty);
                }
                "add" | "sub" | "mul" | "div" | "rem" | "bitand" | "bitor"
                | "bitxor" | "shl" | "shr" => {
                    self.emit_binary(&lhs, op, rhs, out)?;
                }
                "and" | "or" => {
                    let args = split_args(rhs[op.len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "malformed boolean op (expected 2 args): {}",
                            line
                        )));
                    }
                    let a = sanitize_reg(args[0]);
                    let b = sanitize_reg(args[1]);
                    let a_ty = self.value_type(&a)?;
                    let b_ty = self.value_type(&b)?;
                    let a_expr = self.convert(out, &a, &a_ty, &LlTy::I1)?;
                    let b_expr = self.convert(out, &b, &b_ty, &LlTy::I1)?;
                    let llvm_op = if op == "and" { "and" } else { "or" };
                    out.push_str(&format!(
                        "  %{} = {} i1 {}, {}\n",
                        lhs, llvm_op, a_expr, b_expr
                    ));
                    self.values.insert(lhs, LlTy::I1);
                }
                "eq" | "ne" | "lt" | "le" | "gt" | "ge" => {
                    self.emit_comparison(&lhs, op, rhs, out)?;
                }
                "neg" => {
                    let a = sanitize_reg(rhs["neg".len()..].trim());
                    let ty = self.value_type(&a)?;
                    if ty.is_float() {
                        out.push_str(&format!(
                            "  %{} = fneg {} %{}\n",
                            lhs,
                            ty.ir(),
                            a
                        ));
                    } else {
                        out.push_str(&format!(
                            "  %{} = sub {} 0, %{}\n",
                            lhs,
                            ty.ir(),
                            a
                        ));
                    }
                    self.values.insert(lhs, ty);
                }
                "not" => {
                    let a = sanitize_reg(rhs["not".len()..].trim());
                    let ty = self.value_type(&a)?;
                    let expr = self.convert(out, &a, &ty, &LlTy::I1)?;
                    out.push_str(&format!("  %{} = xor i1 {}, true\n", lhs, expr));
                    self.values.insert(lhs, LlTy::I1);
                }
                "bitnot" => {
                    let a = sanitize_reg(rhs["bitnot".len()..].trim());
                    let ty = self.value_type(&a)?;
                    out.push_str(&format!(
                        "  %{} = xor {} %{}, -1\n",
                        lhs,
                        ty.ir(),
                        a
                    ));
                    self.values.insert(lhs, ty);
                }
                "move" | "copy" => {
                    let src = sanitize_reg(rhs[op.len()..].trim());
                    let ty = self.value_type(&src)?;
                    if let LlTy::Array(elem, len) = &ty {
                        let bytes = type_size_bytes(&LlTy::Array(elem.clone(), *len));
                        let ptr = self.fresh();
                        out.push_str(&format!(
                            "  %{} = alloca [{} x {}]\n",
                            ptr,
                            (*len).max(1),
                            elem.ir()
                        ));
                        out.push_str(&format!(
                            "  call void @llvm.memcpy.p0i8.p0i8.i64(i8* bitcast ([{} x {}]* %{} to i8*), i8* bitcast ({} %{} to i8*), i64 {}, i1 false)\n",
                            (*len).max(1),
                            elem.ir(),
                            ptr,
                            ty.ir(),
                            src,
                            bytes
                        ));
                        self.values
                            .insert(lhs.clone(), LlTy::Ptr(Box::new(ty.clone())));
                        self.slots.insert(lhs, ty);
                    } else {
                        let expr = self.convert(out, &src, &ty, &ty)?;
                        if matches!(ty, LlTy::Str | LlTy::Ptr(_)) {
                            out.push_str(&format!(
                                "  %{} = bitcast {} {} to {}\n",
                                lhs,
                                ty.ir(),
                                expr,
                                ty.ir()
                            ));
                        } else if ty.is_float() {
                            out.push_str(&format!(
                                "  %{} = fadd {} 0.0, {}\n",
                                lhs,
                                ty.ir(),
                                expr
                            ));
                        } else {
                            out.push_str(&format!(
                                "  %{} = add {} 0, {}\n",
                                lhs,
                                ty.ir(),
                                expr
                            ));
                        }
                        self.values.insert(lhs, ty);
                    }
                }
                "call" => {
                    self.emit_call(Some(&lhs), line, out)?;
                }
                "call.indirect" => {
                    self.emit_call(Some(&lhs), line, out)?;
                }
                "vconst" => {
                    let args = split_args(rhs[op.len()..].trim());
                    if args.is_empty() {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "vconst requires at least one element: {}",
                            line
                        )));
                    }
                    // Infer element type from the first argument.
                    let first = sanitize_reg(args[0]);
                    let first_ty = self.value_type(&first)?;
                    if !first_ty.is_int() && !first_ty.is_float() {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "vconst element `{}` is not a scalar: {}",
                            first, line
                        )));
                    }

                    // Match the type checker's VecLit inference:
                    //   2 x f64 → <2 x double> (v2f64)
                    //   4 x any  → <4 x float> (v4f32)
                    //   8 x any  → <8 x float> (v8f32)
                    let (vec_len, target_elem_ty) = match (first_ty.clone(), args.len()) {
                        (LlTy::F64, 2) => (2, LlTy::F64),
                        (_, 4) => (4, LlTy::F32),
                        (_, 8) => (8, LlTy::F32),
                        (ty, n) => {
                            return Err(BackendError::UnsupportedInstruction(format!(
                                "unsupported vector element count {} for type {:?} in vconst",
                                n, ty
                            )))
                        }
                    };
                    let vec_ty = LlTy::Vec(vec_len, Box::new(target_elem_ty.clone()));
                    let target_elem_ir = target_elem_ty.ir();

                    // Build vector element-by-element with insertelement,
                    // starting from `undef`. Convert each element to the target
                    // element type if needed.
                    let mut current: String = "undef".into();
                    for (i, arg) in args.iter().enumerate() {
                        let arg_reg = sanitize_reg(arg);
                        let arg_ty = self.value_type(&arg_reg)?;
                        let elem_expr = if arg_ty == target_elem_ty {
                            format!("%{}", arg_reg)
                        } else {
                            // Convert (e.g. double → float) before insertion.
                            let tmp = self.fresh();
                            out.push_str(&format!(
                                "  %{} = {} {} %{} to {}\n",
                                tmp,
                                if arg_ty.is_float() && target_elem_ty.is_float() {
                                    "fptrunc"
                                } else if arg_ty.is_int() && target_elem_ty.is_int() {
                                    if arg_ty.bit_width() > target_elem_ty.bit_width() {
                                        "trunc"
                                    } else {
                                        "sext"
                                    }
                                } else if arg_ty.is_float() && target_elem_ty.is_int() {
                                    "fptosi"
                                } else if arg_ty.is_int() && target_elem_ty.is_float() {
                                    "sitofp"
                                } else {
                                    return Err(BackendError::UnsupportedInstruction(format!(
                                        "cannot convert {:?} to {:?} in vconst",
                                        arg_ty, target_elem_ty
                                    )));
                                },
                                arg_ty.ir(),
                                arg_reg,
                                target_elem_ty.ir()
                            ));
                            format!("%{}", tmp)
                        };
                        let tmp = self.fresh();
                        out.push_str(&format!(
                            "  %{} = insertelement {} {}, {} {}, i32 {}\n",
                            tmp,
                            vec_ty.ir(),
                            current,
                            target_elem_ir,
                            elem_expr,
                            i
                        ));
                        current = format!("%{}", tmp);
                    }
                    // Materialize the final vector into `lhs` via bitcast.
                    out.push_str(&format!(
                        "  %{} = bitcast {} {} to {}\n",
                        lhs,
                        vec_ty.ir(),
                        current,
                        vec_ty.ir()
                    ));
                    self.values.insert(lhs, vec_ty);
                }
                "vadd" | "vsub" | "vmul" | "vdiv" => {
                    let args = split_args(rhs[op.len()..].trim());
                    if args.len() < 2 {
                        return Err(BackendError::UnsupportedInstruction(format!(
                            "malformed SIMD op (expected 2 args): {}",
                            line
                        )));
                    }
                    let a = sanitize_reg(args[0]);
                    let b = sanitize_reg(args[1]);
                    let a_ty = self.value_type(&a)?;
                    let b_ty = self.value_type(&b)?;

                    // Both operands must be vectors of the same type.
                    let vec_ty = match (&a_ty, &b_ty) {
                        (LlTy::Vec(len_a, elem_a), LlTy::Vec(len_b, elem_b))
                            if len_a == len_b && elem_a == elem_b =>
                        {
                            LlTy::Vec(*len_a, elem_a.clone())
                        }
                        _ => {
                            return Err(BackendError::UnsupportedInstruction(format!(
                                "type mismatch in SIMD op `{}`", line
                            )))
                        }
                    };

                    let elem_ty = match &vec_ty {
                        LlTy::Vec(_, elem) => elem.as_ref().clone(),
                        _ => {
                            return Err(BackendError::UnsupportedInstruction(format!(
                                "expected vector type for SIMD op `{}`", line
                            )))
                        }
                    };

                    let instr = match op {
                        "vadd" => {
                            if elem_ty.is_float() { "fadd" } else { "add" }
                        }
                        "vsub" => {
                            if elem_ty.is_float() { "fsub" } else { "sub" }
                        }
                        "vmul" => {
                            if elem_ty.is_float() { "fmul" } else { "mul" }
                        }
                        "vdiv" => {
                            if elem_ty.is_float() {
                                "fdiv"
                            } else {
                                "sdiv"
                            }
                        }
                        _ => unreachable!(),
                    };

                    out.push_str(&format!(
                        "  %{} = {} {} %{}, %{}\n",
                        lhs, instr, vec_ty.ir(), a, b
                    ));
                    self.values.insert(lhs, vec_ty);
                }
                other => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "{} (opcode {})",
                        line, other
                    )));
                }
            }
            return Ok(());
        }

        let op = line.split_whitespace().next().unwrap_or("");
        match op {
            "load.env" => self.emit_load_env(line, out)?,
            "store.env" => self.emit_store_env(line, out)?,
            "store" => self.emit_store(line, out)?,
            "ret" => self.emit_ret(line, out)?,
            "br" => {
                let label = line["br".len()..].trim();
                out.push_str(&format!("  br label %{}\n", sanitize_ident(label)));
            }
            "br.cond" => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 4 {
                    let cond = sanitize_reg(parts[1].trim_end_matches(','));
                    let t = sanitize_ident(parts[2].trim_end_matches(','));
                    let f = sanitize_ident(parts[3]);
                    let cond_ty = self.value_type(&cond)?;
                    let expr = self.convert(out, &cond, &cond_ty, &LlTy::I1)?;
                    out.push_str(&format!(
                        "  br i1 {}, label %{}, label %{}\n",
                        expr, t, f
                    ));
                }
            }
            "call" => self.emit_call(None, line, out)?,
            "call.indirect" => self.emit_call(None, line, out)?,
            "effect.enter" | "effect.exit" => {
                // Compile-time quantum scope marker; the simulator tracks
                // allocated qubits independently.
                out.push_str(&format!("  ; {}\n", line));
            }
            "asm" => {
                let code = line["asm".len()..].trim().trim_matches('"');
                out.push_str(&format!(
                    "  call void asm sideeffect \"{}\", \"\"()\n",
                    code
                ));
            }
            _ => {
                return Err(BackendError::UnsupportedInstruction(line.to_string()));
            }
        }
        Ok(())
    }

    fn emit_binary(
        &mut self,
        lhs: &str,
        op: &str,
        rhs: &str,
        out: &mut String,
    ) -> Result<(), BackendError> {
        let args = split_args(rhs[op.len()..].trim());
        if args.len() < 2 {
            return Err(BackendError::UnsupportedInstruction(format!(
                "malformed binary op (expected 2 args): {}",
                op
            )));
        }
        let a = sanitize_reg(args[0]);
        let b = sanitize_reg(args[1]);
        let a_ty = self.value_type(&a)?;
        let b_ty = self.value_type(&b)?;
        // String concatenation (mirrors the C backend).
        if op == "add" && (a_ty == LlTy::Str || b_ty == LlTy::Str) {
            let a_expr = self.convert(out, &a, &a_ty, &LlTy::Str)?;
            let b_expr = self.convert(out, &b, &b_ty, &LlTy::Str)?;
            out.push_str(&format!(
                "  %{} = call i8* @lo_str_concat(i8* {}, i8* {})\n",
                lhs, a_expr, b_expr
            ));
            self.values.insert(lhs.to_string(), LlTy::Str);
            return Ok(());
        }
        let common = common_type(&a_ty, &b_ty);
        let a_expr = self.convert(out, &a, &a_ty, &common)?;
        let b_expr = self.convert(out, &b, &b_ty, &common)?;
        let instr = if common.is_float() {
            match op {
                "add" => "fadd",
                "sub" => "fsub",
                "mul" => "fmul",
                "div" => "fdiv",
                "rem" => "frem",
                _ => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "{} on floats",
                        op
                    )))
                }
            }
        } else {
            match op {
                "add" => "add",
                "sub" => "sub",
                "mul" => "mul",
                "div" => "sdiv",
                "rem" => "srem",
                "bitand" => "and",
                "bitor" => "or",
                "bitxor" => "xor",
                "shl" => "shl",
                "shr" => "ashr",
                _ => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "{} on integers",
                        op
                    )))
                }
            }
        };
        out.push_str(&format!(
            "  %{} = {} {} {}, {}\n",
            lhs,
            instr,
            common.ir(),
            a_expr,
            b_expr
        ));
        self.values.insert(lhs.to_string(), common);
        Ok(())
    }

    fn emit_comparison(
        &mut self,
        lhs: &str,
        op: &str,
        rhs: &str,
        out: &mut String,
    ) -> Result<(), BackendError> {
        let args = split_args(rhs[op.len()..].trim());
        if args.len() < 2 {
            return Err(BackendError::UnsupportedInstruction(format!(
                "malformed comparison op (expected 2 args): {}",
                op
            )));
        }
        let a = sanitize_reg(args[0]);
        let b = sanitize_reg(args[1]);
        let a_ty = self.value_type(&a)?;
        let b_ty = self.value_type(&b)?;

        if matches!(a_ty, LlTy::Str) && matches!(b_ty, LlTy::Str) {
            let pred = match op {
                "eq" => "eq",
                "ne" => "ne",
                _ => {
                    return Err(BackendError::UnsupportedInstruction(format!(
                        "{} on strings",
                        op
                    )))
                }
            };
            let cmp = self.fresh();
            out.push_str(&format!(
                "  %{} = call i32 @strcmp(i8* %{}, i8* %{})\n",
                cmp, a, b
            ));
            let zero_check = if pred == "eq" { "eq" } else { "ne" };
            out.push_str(&format!(
                "  %{} = icmp {} i32 %{}, 0\n",
                lhs, zero_check, cmp
            ));
            self.values.insert(lhs.to_string(), LlTy::I1);
            return Ok(());
        }

        let common = common_type(&a_ty, &b_ty);
        let a_expr = self.convert(out, &a, &a_ty, &common)?;
        let b_expr = self.convert(out, &b, &b_ty, &common)?;
        let pred = if common.is_float() {
            match op {
                "eq" => "oeq",
                "ne" => "one",
                "lt" => "olt",
                "le" => "ole",
                "gt" => "ogt",
                "ge" => "oge",
                _ => "oeq",
            }
        } else {
            match op {
                "eq" => "eq",
                "ne" => "ne",
                "lt" => "slt",
                "le" => "sle",
                "gt" => "sgt",
                "ge" => "sge",
                _ => "eq",
            }
        };
        let instr = if common.is_float() { "fcmp" } else { "icmp" };
        out.push_str(&format!(
            "  %{} = {} {} {} {}, {}\n",
            lhs,
            instr,
            pred,
            common.ir(),
            a_expr,
            b_expr
        ));
        self.values.insert(lhs.to_string(), LlTy::I1);
        Ok(())
    }

    fn emit_store_env(&mut self, line: &str, out: &mut String) -> Result<(), BackendError> {
        let args = split_args(line["store.env".len()..].trim());
        if args.len() != 3 {
            return Err(BackendError::ParseError(format!(
                "malformed store.env: {}",
                line
            )));
        }
        let env = sanitize_reg(args[0]);
        let index: usize = args[1].trim().parse().unwrap_or(0);
        let value = sanitize_reg(args[2]);
        let env_ty = self.value_type(&env)?;
        let env_expr = self.convert(out, &env, &env_ty, &LlTy::I64)?;
        let env_name = env_expr.trim_start_matches('%').to_string();
        let value_ty = self.value_type(&value)?;
        let value_expr = self.convert(out, &value, &value_ty, &LlTy::I64)?;
        let ptr = self.fresh();
        out.push_str(&format!("  %{} = inttoptr i64 %{} to i64*\n", ptr, env_name));
        let slot = self.fresh();
        out.push_str(&format!(
            "  %{} = getelementptr i64, i64* %{}, i64 {}\n",
            slot, ptr, index
        ));
        out.push_str(&format!("  store i64 {}, i64* %{}\n", value_expr, slot));
        Ok(())
    }

    fn emit_load_env(&mut self, line: &str, out: &mut String) -> Result<(), BackendError> {
        let args = split_args(line["load.env".len()..].trim());
        if args.len() != 3 {
            return Err(BackendError::ParseError(format!(
                "malformed load.env: {}",
                line
            )));
        }
        let env = sanitize_reg(args[0]);
        let index: usize = args[1].trim().parse().unwrap_or(0);
        let slot = sanitize_reg(args[2]);
        let slot_ty = self.slots.get(&slot).cloned().ok_or_else(|| {
            BackendError::UnsupportedInstruction(format!(
                "load.env target `%{}` is not an alloca",
                slot
            ))
        })?;
        let env_ty = self.value_type(&env)?;
        let env_expr = self.convert(out, &env, &env_ty, &LlTy::I64)?;
        let env_name = env_expr.trim_start_matches('%').to_string();
        let ptr = self.fresh();
        out.push_str(&format!("  %{} = inttoptr i64 %{} to i64*\n", ptr, env_name));
        let addr = self.fresh();
        out.push_str(&format!(
            "  %{} = getelementptr i64, i64* %{}, i64 {}\n",
            addr, ptr, index
        ));
        let raw = self.fresh();
        out.push_str(&format!("  %{} = load i64, i64* %{}\n", raw, addr));
        let value = self.convert(out, &raw, &LlTy::I64, &slot_ty)?;
        out.push_str(&format!(
            "  store {} {}, {}* %{}\n",
            slot_ty.ir(),
            value,
            slot_ty.ir(),
            slot
        ));
        Ok(())
    }

    fn emit_store(&mut self, line: &str, out: &mut String) -> Result<(), BackendError> {
        let args = split_args(line["store".len()..].trim());
        if args.len() >= 3 {
            let obj = sanitize_reg(args[0]);
            let idx = sanitize_reg(args[1]);
            let val = sanitize_reg(args[2]);
            let idx_ty = self.value_type(&idx)?;
            let idx_expr = self.convert(out, &idx, &idx_ty, &LlTy::I64)?;
            let val_ty = self.value_type(&val)?;

            if let Some(LlTy::Array(elem, len)) = self.slots.get(&obj).cloned() {
                let ptr = self.fresh();
                out.push_str(&format!(
                    "  %{} = getelementptr inbounds [{} x {}], [{} x {}]* %{}, i64 0, i64 {}\n",
                    ptr,
                    len.max(1),
                    elem.ir(),
                    len.max(1),
                    elem.ir(),
                    obj,
                    idx_expr
                ));
                let val_expr = self.convert(out, &val, &val_ty, &elem)?;
                out.push_str(&format!(
                    "  store {} {}, {}* %{}\n",
                    elem.ir(),
                    val_expr,
                    elem.ir(),
                    ptr
                ));
                return Ok(());
            }

            if let LlTy::Ptr(elem) = self.value_type(&obj)? {
                let ptr = self.fresh();
                out.push_str(&format!(
                    "  %{} = getelementptr inbounds {}, {}* %{}, i64 {}\n",
                    ptr,
                    elem.ir(),
                    elem.ir(),
                    obj,
                    idx_expr
                ));
                let val_expr = self.convert(out, &val, &val_ty, &elem)?;
                out.push_str(&format!(
                    "  store {} {}, {}* %{}\n",
                    elem.ir(),
                    val_expr,
                    elem.ir(),
                    ptr
                ));
                return Ok(());
            }

            return Err(BackendError::UnsupportedInstruction(format!(
                "store through non-pointer value: {}",
                line
            )));
        }

        if args.len() == 2 {
            let slot = sanitize_reg(args[0]);
            let val = sanitize_reg(args[1]);
            let val_ty = self.value_type(&val)?;

            if let Some(LlTy::Array(elem, len)) = self.slots.get(&slot).cloned() {
                let bytes = type_size_bytes(&LlTy::Array(elem.clone(), len));
                let src_ty = self.value_type(&val)?;
                out.push_str(&format!(
                    "  call void @llvm.memcpy.p0i8.p0i8.i64(i8* bitcast ([{} x {}]* %{} to i8*), i8* bitcast ({} %{} to i8*), i64 {}, i1 false)\n",
                    len.max(1),
                    elem.ir(),
                    slot,
                    src_ty.ir(),
                    val,
                    bytes
                ));
                return Ok(());
            }

            if let Some(slot_ty) = self.slots.get(&slot).cloned() {
                let val_expr = self.convert(out, &val, &val_ty, &slot_ty)?;
                out.push_str(&format!(
                    "  store {} {}, {}* %{}\n",
                    slot_ty.ir(),
                    val_expr,
                    slot_ty.ir(),
                    slot
                ));
                return Ok(());
            }

            if let LlTy::Ptr(inner) = self.value_type(&slot)? {
                let val_expr = self.convert(out, &val, &val_ty, &inner)?;
                out.push_str(&format!(
                    "  store {} {}, {}* %{}\n",
                    inner.ir(),
                    val_expr,
                    inner.ir(),
                    slot
                ));
                return Ok(());
            }

            return Err(BackendError::UnsupportedInstruction(format!(
                "store into non-pointer value: {}",
                line
            )));
        }

        Err(BackendError::ParseError(format!(
            "malformed store: {}",
            line
        )))
    }

    fn emit_ret(&mut self, line: &str, out: &mut String) -> Result<(), BackendError> {
        let val = line["ret".len()..].trim();
        if val.is_empty() || val == "unit" {
            if self.ret == LlTy::Void {
                out.push_str("  ret void\n");
            } else {
                out.push_str(&format!("  ret {} {}\n", self.ret.ir(), self.ret.zero()));
            }
            return Ok(());
        }
        let v = sanitize_reg(val);
        if self.ret == LlTy::Void {
            out.push_str("  ret void\n");
            return Ok(());
        }
        let val_ty = self.value_type(&v)?;
        let ret_ty = self.ret.clone();
        let expr = self.convert(out, &v, &val_ty, &ret_ty)?;
        out.push_str(&format!("  ret {} {}\n", self.ret.ir(), expr));
        Ok(())
    }

    fn emit_indirect_call(
        &mut self,
        lhs: Option<&str>,
        rest: &str,
        out: &mut String,
    ) -> Result<(), BackendError> {
        let Some(paren) = rest.find('(') else {
            return Err(BackendError::ParseError(format!(
                "malformed indirect call: {}",
                rest
            )));
        };
        let callee = sanitize_reg(rest[..paren].trim());
        let args_inner = rest[paren + 1..]
            .trim_end()
            .trim_end_matches(')')
            .trim();
        let arg_names: Vec<String> = split_args(args_inner)
            .into_iter()
            .map(sanitize_reg)
            .collect();
        let callee_ty = self.value_type(&callee)?;
        let (params, ret) = match &callee_ty {
            LlTy::Fn(params, ret) => (params.clone(), (**ret).clone()),
            other => {
                return Err(BackendError::UnsupportedInstruction(format!(
                    "call.indirect on non-function value `%{}` ({})",
                    callee,
                    other.ir()
                )))
            }
        };
        let callee_i64 = self.convert(out, &callee, &callee_ty, &LlTy::I64)?;
        let callee_name = callee_i64.trim_start_matches('%').to_string();

        let mut plain_args = Vec::new();
        for (index, arg) in arg_names.iter().enumerate() {
            let actual = self.value_type(arg)?;
            let target = params.get(index).cloned().unwrap_or_else(|| actual.clone());
            let expr = self.convert(out, arg, &actual, &target)?;
            plain_args.push(format!("{} {}", target.ir(), expr));
        }

        // Dispatch on the low tag bit: set means a closure environment.
        let tag = self.fresh();
        out.push_str(&format!("  %{} = and i64 %{}, 1\n", tag, callee_name));
        let is_tagged = self.fresh();
        out.push_str(&format!("  %{} = icmp eq i64 %{}, 1\n", is_tagged, tag));
        let closure_label = self.fresh();
        let plain_label = self.fresh();
        let done_label = self.fresh();
        out.push_str(&format!(
            "  br i1 %{}, label %{}, label %{}\n",
            is_tagged, closure_label, plain_label
        ));

        out.push_str(&format!("{}:\n", closure_label));
        let env_i64 = self.fresh();
        out.push_str(&format!("  %{} = and i64 %{}, -2\n", env_i64, callee_name));
        let env_ptr = self.fresh();
        out.push_str(&format!("  %{} = inttoptr i64 %{} to i64*\n", env_ptr, env_i64));
        let code_i64 = self.fresh();
        out.push_str(&format!("  %{} = load i64, i64* %{}\n", code_i64, env_ptr));
        let closure_fn_ir = format!(
            "{} ({})*",
            ret.ir(),
            std::iter::once("i8*".to_string())
                .chain(params.iter().map(|param| param.ir()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let closure_fp = self.fresh();
        out.push_str(&format!(
            "  %{} = inttoptr i64 %{} to {}\n",
            closure_fp, code_i64, closure_fn_ir
        ));
        let env_i8 = self.fresh();
        out.push_str(&format!("  %{} = inttoptr i64 %{} to i8*\n", env_i8, env_i64));
        let mut closure_args = vec![format!("i8* %{}", env_i8)];
        closure_args.extend(plain_args.iter().cloned());
        let closure_call = format!(
            "call {} %{}({})",
            ret.ir(),
            closure_fp,
            closure_args.join(", ")
        );
        let closure_result = if ret == LlTy::Void {
            out.push_str(&format!("  {}\n", closure_call));
            None
        } else {
            let value = self.fresh();
            out.push_str(&format!("  %{} = {}\n", value, closure_call));
            Some(value)
        };
        out.push_str(&format!("  br label %{}\n", done_label));

        out.push_str(&format!("{}:\n", plain_label));
        let plain_fn_ir = format!(
            "{} ({})*",
            ret.ir(),
            params
                .iter()
                .map(|param| param.ir())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let plain_fp = self.fresh();
        out.push_str(&format!(
            "  %{} = inttoptr i64 %{} to {}\n",
            plain_fp, callee_name, plain_fn_ir
        ));
        let plain_call = format!(
            "call {} %{}({})",
            ret.ir(),
            plain_fp,
            plain_args.join(", ")
        );
        let plain_result = if ret == LlTy::Void {
            out.push_str(&format!("  {}\n", plain_call));
            None
        } else {
            let value = self.fresh();
            out.push_str(&format!("  %{} = {}\n", value, plain_call));
            Some(value)
        };
        out.push_str(&format!("  br label %{}\n", done_label));

        out.push_str(&format!("{}:\n", done_label));
        if let (Some(lhs), Some(closure_value), Some(plain_value)) =
            (lhs, closure_result, plain_result)
        {
            out.push_str(&format!(
                "  %{} = phi {} [ %{}, %{} ], [ %{}, %{} ]\n",
                lhs, ret.ir(), closure_value, closure_label, plain_value, plain_label
            ));
            self.values.insert(lhs.to_string(), ret);
        }
        Ok(())
    }

    fn emit_call(
        &mut self,
        lhs: Option<&str>,
        line: &str,
        out: &mut String,
    ) -> Result<(), BackendError> {
        if let Some(pos) = line.find("call.indirect") {
            return self.emit_indirect_call(
                lhs,
                line[pos + "call.indirect".len()..].trim(),
                out,
            );
        }
        let rest = if let Some(pos) = line.find("call") {
            line[pos + "call".len()..].trim()
        } else {
            return Err(BackendError::ParseError(format!(
                "malformed call: {}",
                line
            )));
        };
        let Some(paren) = rest.find('(') else {
            return Err(BackendError::ParseError(format!(
                "malformed call: {}",
                line
            )));
        };
        let raw_name = rest[..paren].trim().trim_start_matches('%');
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
        let args_inner = rest[paren + 1..].trim_end().trim_end_matches(')').trim();
        let arg_names: Vec<String> = split_args(args_inner)
            .into_iter()
            .map(sanitize_reg)
            .collect();

        if let Some((target, arity)) = quantum_intrinsic(raw_name) {
            let mut call_args = Vec::new();
            for arg in arg_names.iter().take(arity) {
                let actual = self.value_type(arg)?;
                let expr = self.convert(out, arg, &actual, &LlTy::I32)?;
                call_args.push(format!("i32 {}", expr));
            }
            let call = format!("call i32 @{}({})", target, call_args.join(", "));
            if let Some(lhs) = lhs {
                out.push_str(&format!("  %{} = {}\n", lhs, call));
                self.values.insert(lhs.to_string(), LlTy::I32);
            } else {
                out.push_str(&format!("  {}\n", call));
            }
            return Ok(());
        }

        if raw_name == "print" {
            if arg_names.is_empty() {
                return Err(BackendError::UnsupportedInstruction(format!(
                    "print requires an argument: {}",
                    line
                )));
            }
            let arg = arg_names.first().cloned().unwrap();
            let ty = self.value_type(&arg)?;
            let (fmt, arg_text) = match &ty {
                LlTy::Str => (".fmt_str", format!("i8* %{}", arg)),
                LlTy::F64 => (".fmt_f64", format!("double %{}", arg)),
                LlTy::F32 => {
                    let e = self.convert(out, &arg, &ty, &LlTy::F64)?;
                    (".fmt_f64", format!("double {}", e))
                }
                LlTy::I1 => {
                    let e = self.convert(out, &arg, &ty, &LlTy::I32)?;
                    (".fmt_i32", format!("i32 {}", e))
                }
                LlTy::I64 => (".fmt_i64", format!("i64 %{}", arg)),
                LlTy::Box => (".fmt_i64", format!("i64 %{}", arg)),
                LlTy::I8 => {
                    let e = self.convert(out, &arg, &ty, &LlTy::I32)?;
                    (".fmt_char", format!("i32 {}", e))
                }
                LlTy::I16 | LlTy::I32 | LlTy::Opaque => {
                    let e = self.convert(out, &arg, &ty, &LlTy::I32)?;
                    (".fmt_i32", format!("i32 {}", e))
                }
                LlTy::Ptr(_) | LlTy::Array(_, _) => (
                    ".fmt_ptr",
                    format!("i8* %{}", self.convert(out, &arg, &ty, &LlTy::Str)?),
                ),
                LlTy::Fn(_, _) => (".fmt_ptr", format!("i8* %{}", arg)),
                LlTy::Void | LlTy::Vec(_, _) => (".fmt_i32", "i32 0".into()),
            };
            if let Some(lhs) = lhs {
                out.push_str(&format!(
                    "  %{} = call i32 (i8*, ...) @printf(i8* getelementptr inbounds ([{} x i8], [{} x i8]* @{}, i64 0, i64 0), {})\n",
                    lhs,
                    fmt_len(fmt),
                    fmt_len(fmt),
                    fmt,
                    arg_text
                ));
                self.values.insert(lhs.to_string(), LlTy::I32);
            } else {
                out.push_str(&format!(
                    "  call i32 (i8*, ...) @printf(i8* getelementptr inbounds ([{} x i8], [{} x i8]* @{}, i64 0, i64 0), {})\n",
                    fmt_len(fmt),
                    fmt_len(fmt),
                    fmt,
                    arg_text
                ));
            }
            return Ok(());
        }

        if matches!(raw_name, "Some" | "Ok" | "Err") {
            // Option/Result constructors: box the payload.
            let tag = if raw_name == "Err" { 0 } else { 1 };
            let arg = arg_names.first().cloned().unwrap_or_else(|| "0".to_string());
            let arg_ty = self.value_type(&arg)?;
            let arg_expr = self.convert(out, &arg, &arg_ty, &LlTy::I64)?;
            if let Some(lhs) = lhs {
                out.push_str(&format!(
                    "  %{} = call i64 @lo_box(i32 {}, i64 {})\n",
                    lhs, tag, arg_expr
                ));
                self.values.insert(lhs.to_string(), LlTy::Box);
            } else {
                out.push_str(&format!(
                    "  call i64 @lo_box(i32 {}, i64 {})\n",
                    tag, arg_expr
                ));
            }
            return Ok(());
        }

        let sig = self.sigs.get(raw_name).cloned();
        let sanitized = sanitize_ident(call_name);
        let c_func = if self.externs.contains(raw_name)
            || self.externs.contains(call_name)
            || !self.sigs.contains_key(call_name)
        {
            sanitized
        } else {
            format!("lo_{}", sanitized)
        };

        let mut call_args = Vec::new();
        for (i, arg) in arg_names.iter().enumerate() {
            let actual = self.value_type(arg)?;
            let target = sig
                .as_ref()
                .and_then(|s| s.params.get(i).map(|(ty, _)| ty.clone()))
                .or_else(|| stdlib_kernel_param(raw_name, i))
                .unwrap_or(actual.clone());
            let expr = self.convert(out, arg, &actual, &target)?;
            call_args.push(format!("{} {}", target.ir(), expr));
        }

        let ret = sig.as_ref().map(|s| s.ret.clone()).unwrap_or_else(|| match raw_name {
            "len" => LlTy::I32,
            "concat" | "to_upper" | "to_lower" | "trim" | "substring" | "repeat"
            | "to_string" => LlTy::Str,
            "index_of" | "parse_int" | "char_at" => LlTy::I32,
            "contains" => LlTy::I1,
            // std.db
            "db_create_table" | "db_insert" | "db_update" | "db_delete" => LlTy::I1,
            "db_select" => LlTy::Str,
            _ => LlTy::Box,
        });
        let call = format!("call {} @{}({})", ret.ir(), c_func, call_args.join(", "));
        if let Some(lhs) = lhs {
            if ret == LlTy::Void {
                out.push_str(&format!("  {}\n", call));
            } else if raw_name == "char_at" {
                // The kernel returns i32; track the result as a char (i8) so
                // printing matches the C backend (%c).
                let tmp = self.fresh();
                out.push_str(&format!("  %{} = {}\n", tmp, call));
                out.push_str(&format!("  %{} = trunc i32 %{} to i8\n", lhs, tmp));
                self.values.insert(lhs.to_string(), LlTy::I8);
            } else {
                out.push_str(&format!("  %{} = {}\n", lhs, call));
                self.values.insert(lhs.to_string(), ret);
            }
        } else {
            out.push_str(&format!("  {}\n", call));
        }
        Ok(())
    }
}

impl LlvmBackend {
    pub fn new() -> Self {
        Self {
            target_arch: "x86_64".to_string(),
        }
    }

    fn sanitize_ident(&self, name: &str) -> String {
        name.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect()
    }

    fn sanitize_reg(&self, r: &str) -> String {
        r.trim().trim_start_matches('%').to_string()
    }

    pub fn emit_ir(&self, lir_source: &str) -> Result<String, BackendError> {
        let mut ir = String::new();
        ir.push_str("; Generated by loc 0.1.0 - LLVM IR backend\n");
        // Target triple follows the requested --target arch (default x86_64);
        // the runnable backends emit code for the machine running loc.
        let triple = crate::backend::target_triple(&self.target_arch);
        ir.push_str(&format!("target triple = \"{}\"\n\n", triple));
        ir.push_str("declare i32 @printf(i8*, ...)\n");
        ir.push_str("declare i32 @strcmp(i8*, i8*)\n");
        ir.push_str("%lo_gc_map = type { i32, i8* }\n");
        ir.push_str("declare i8* @lo_alloc_map(i64, i64, %lo_gc_map*)\n");
        ir.push_str("declare void @llvm.memcpy.p0i8.p0i8.i64(i8*, i8*, i64, i1)\n");
        ir.push_str("declare void @lo_gc_root_begin()\n");
        ir.push_str("declare void @lo_gc_root_add(i8*, i64)\n");
        ir.push_str("declare void @lo_gc_root_add_typed(i8*, i32)\n");
        ir.push_str("declare void @lo_gc_root_end()\n");
        ir.push_str(QUANTUM_RUNTIME_LLVM);
        ir.push_str(STRING_RUNTIME_LLVM);
        ir.push_str(STRING_KERNELS_DECL_LLVM);
        ir.push_str("declare i64 @lo_box(i32, i64)\n");
        ir.push_str(DB_RUNTIME_LLVM);
        ir.push('\n');

        let mut sigs: HashMap<String, LlFnSig> = HashMap::new();
        let mut externs: HashSet<String> = HashSet::new();
        let mut defined: HashSet<String> = HashSet::new();
        let mut function_names: Vec<String> = Vec::new();

        // First pass: signatures.
        for line in lir_source.lines() {
            let t = line.trim();
            if t.starts_with("extern fn ") {
                if let Some((name, sig)) = parse_fn_header(&t["extern ".len()..]) {
                    externs.insert(name.clone());
                    sigs.insert(name, sig);
                }
            } else if t.starts_with("fn ") {
                if let Some((name, sig)) = parse_fn_header(t) {
                    defined.insert(name.clone());
                    sigs.insert(name.clone(), sig);
                    function_names.push(name);
                }
            }
        }

        // Emit extern declarations.
        let mut extern_names: Vec<String> = externs.iter().cloned().collect();
        extern_names.sort();
        for name in &extern_names {
            if let Some(sig) = sigs.get(name) {
                let params = sig
                    .params
                    .iter()
                    .map(|(ty, pname)| format!("{} %{}", ty.ir(), sanitize_ident(pname)))
                    .collect::<Vec<_>>()
                    .join(", ");
                ir.push_str(&format!(
                    "declare {} @{}({})\n",
                    sig.ret.ir(),
                    sanitize_ident(name),
                    params
                ));
            }
        }
        if !extern_names.is_empty() {
            ir.push('\n');
        }

        // String constants, keyed by source line to avoid register-name
        // collisions between functions.
        let mut strings_by_line: HashMap<usize, usize> = HashMap::new();
        let mut strings: Vec<Vec<u8>> = Vec::new();
        let mut env_counter: usize = 0;
        for (line_no, line) in lir_source.lines().enumerate() {
            let t = line.trim();
            if t.contains("const.str") {
                if let Some(bytes) = extract_lir_string_bytes(t) {
                    strings_by_line.insert(line_no, strings.len());
                    strings.push(bytes);
                }
            }
        }
        for (i, bytes) in strings.iter().enumerate() {
            ir.push_str(&format!(
                "@.str{} = private unnamed_addr constant [{} x i8] c\"{}\\00\"\n",
                i,
                bytes.len() + 1,
                llvm_escape_bytes(bytes)
            ));
        }
        if !strings.is_empty() {
            ir.push('\n');
        }

        // printf format constants.
        for (name, text) in [
            (".fmt_i32", "%d\n"),
            (".fmt_i64", "%lld\n"),
            (".fmt_f64", "%g\n"),
            (".fmt_str", "%s\n"),
            (".fmt_char", "%c\n"),
            (".fmt_ptr", "%p\n"),
        ] {
            let bytes = text.as_bytes();
            ir.push_str(&format!(
                "@{} = private unnamed_addr constant [{} x i8] c\"{}\\00\"\n",
                name,
                bytes.len() + 1,
                llvm_escape_bytes(bytes)
            ));
        }
        ir.push('\n');

        // Function bodies.
        let lines: Vec<&str> = lir_source.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let t = lines[i].trim();
            if !t.starts_with("fn ") {
                i += 1;
                continue;
            }
            let (name, sig) = match parse_fn_header(t) {
                Some(parsed) => parsed,
                None => {
                    i += 1;
                    continue;
                }
            };
            i += 1;

            let asm_name = if name == "main" {
                "lo_main".to_string()
            } else {
                format!("lo_{}", sanitize_ident(&name))
            };
            let params = sig
                .params
                .iter()
                .map(|(ty, pname)| format!("{} %{}", ty.ir(), sanitize_ident(pname)))
                .collect::<Vec<_>>()
                .join(", ");

            // Environment descriptors for this function, emitted as
            // module-level constants before the function body.
            let mut env_maps: Vec<String> = Vec::new();
            {
                let mut j = i;
                while j < lines.len() {
                    let text = lines[j].trim();
                    j += 1;
                    if text == "}" {
                        break;
                    }
                    let Some((_, rhs)) = split_assignment(text) else {
                        continue;
                    };
                    let Some(rest) = rhs.strip_prefix("alloc.env") else {
                        continue;
                    };
                    let mut parts = rest.trim().split_whitespace();
                    let n: usize = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    let mask: u64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                    let mut bits = vec![0u8; ((n + 7) / 8).max(1)];
                    for word in 0..n.min(64) {
                        if mask & (1u64 << word) != 0 {
                            bits[word / 8] |= 1 << (word % 8);
                        }
                    }
                    env_counter += 1;
                    let bits_name = format!(".env_bits_{}", env_counter);
                    let map_name = format!(".env_map_{}", env_counter);
                    ir.push_str(&format!(
                        "@{} = private unnamed_addr constant [{} x i8] c\"{}\"\n",
                        bits_name,
                        bits.len(),
                        llvm_escape_bytes(&bits)
                    ));
                    ir.push_str(&format!(
                        "@{} = private unnamed_addr constant %lo_gc_map {{ i32 {}, i8* bitcast ([{} x i8]* @{} to i8*) }}\n",
                        map_name, n, bits.len(), bits_name
                    ));
                    env_maps.push(map_name);
                }
            }

            ir.push_str(&format!(
                "define {} @{}({}) {{\n",
                sig.ret.ir(),
                asm_name,
                params
            ));
            ir.push_str("entry:\n");
            let root_slots = collect_root_slots(&sig, &lines[i..]);
            let root_array = root_slots.len().max(1);
            emit_root_prologue(&mut ir, &sig, &root_slots, root_array);
            let fn_body_start = ir.len();

            let mut gen = FnGen::new(&sig, &sigs, &externs, &strings_by_line, &strings, env_maps);
            let mut terminated = false;
            let mut body_closed = false;

            while i < lines.len() {
                let l = lines[i].trim();
                let line_no = i;
                i += 1;
                if l.is_empty() {
                    continue;
                }
                if l == "}" {
                    if !terminated {
                        emit_default_ret(&sig.ret, &mut ir);
                    }
                    body_closed = true;
                    break;
                }
                if l == "entry:" {
                    continue;
                }
                if l.ends_with(':') && !l.contains(' ') && !l.contains('=') {
                    let label = sanitize_ident(l.trim_end_matches(':'));
                    if !terminated {
                        ir.push_str(&format!("  br label %{}\n", label));
                    }
                    ir.push_str(&format!("{}:\n", label));
                    terminated = false;
                    continue;
                }
                if terminated {
                    continue;
                }

                gen.emit_instr(l, line_no, &mut ir)?;
                if l.starts_with("ret ")
                    || l == "ret"
                    || l.starts_with("br ")
                    || l.starts_with("br.cond ")
                {
                    terminated = true;
                }
            }
            if !body_closed && !terminated {
                emit_default_ret(&sig.ret, &mut ir);
            }
            let body = ir.split_off(fn_body_start);
            ir.push_str(&instrument_llvm_roots(
                &body,
                &gen.values,
                &root_slots,
                root_array,
            ));
            ir.push_str("}\n\n");
        }

        if defined.contains("main") {
            ir.push_str("define i32 @main() {\n");
            ir.push_str("entry:\n");
            let main_ret = sigs.get("main").map(|s| s.ret.clone()).unwrap_or(LlTy::Void);
            if main_ret == LlTy::Void {
                ir.push_str("  call void @lo_main()\n");
                ir.push_str("  ret i32 0\n");
            } else {
                ir.push_str(&format!(
                    "  %entry_ret = call {} @lo_main()\n",
                    main_ret.ir()
                ));
                if main_ret == LlTy::I32 {
                    ir.push_str("  ret i32 %entry_ret\n");
                } else if main_ret.is_float() {
                    ir.push_str(&format!(
                        "  %entry_status = fptosi {} %entry_ret to i32\n",
                        main_ret.ir()
                    ));
                    ir.push_str("  ret i32 %entry_status\n");
                } else if main_ret.is_int() {
                    ir.push_str(&format!(
                        "  %entry_status = trunc {} %entry_ret to i32\n",
                        main_ret.ir()
                    ));
                    ir.push_str("  ret i32 %entry_status\n");
                } else {
                    ir.push_str("  ret i32 0\n");
                }
            }
            ir.push_str("}\n");
        }

        Ok(ir)
    }

    fn lir_type_to_llvm(&self, t: &str) -> String {
        parse_ll_type(t).ir()
    }
}

fn emit_default_ret(ret: &LlTy, ir: &mut String) {
    if *ret == LlTy::Void {
        ir.push_str("  ret void\n");
    } else {
        ir.push_str(&format!("  ret {} {}\n", ret.ir(), ret.zero()));
    }
}

fn parse_ll_type(raw: &str) -> LlTy {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix("fn(") {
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
                .map(parse_ll_type)
                .collect();
            let after = rest[close + 1..].trim();
            let ret = match after.strip_prefix("->") {
                Some(ret) => parse_ll_type(ret),
                None => LlTy::Void,
            };
            return LlTy::Fn(params, Box::new(ret));
        }
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = &t[1..t.len() - 1];
        if let Some(semi) = inner.rfind(';') {
            let elem = parse_ll_type(&inner[..semi]);
            let len = inner[semi + 1..].trim().parse::<usize>().unwrap_or(1);
            return LlTy::Array(Box::new(elem), len.max(1));
        }
        return LlTy::Ptr(Box::new(parse_ll_type(inner)));
    }
    if let Some(rest) = t.strip_prefix("&mut ") {
        return LlTy::Ptr(Box::new(parse_ll_type(rest)));
    }
    if let Some(rest) = t.strip_prefix('&') {
        return LlTy::Ptr(Box::new(parse_ll_type(rest)));
    }
    match t {
        "i1" | "bool" => LlTy::I1,
        "i8" | "int8" | "char" | "byte" | "u8" => LlTy::I8,
        "i16" | "int16" | "u16" => LlTy::I16,
        "i32" | "int32" | "u32" => LlTy::I32,
        "i64" | "int64" | "u64" | "i128" | "int128" | "u128" => LlTy::I64,
        "f32" => LlTy::F32,
        "f64" | "double" => LlTy::F64,
        "string" | "str" => LlTy::Str,
        "unit" => LlTy::Void,
        "v4f32" => LlTy::Vec(4, Box::new(LlTy::F32)),
        "v8f32" => LlTy::Vec(8, Box::new(LlTy::F32)),
        "v2f64" => LlTy::Vec(2, Box::new(LlTy::F64)),
        "v4i32" => LlTy::Vec(4, Box::new(LlTy::I32)),
        "v8i32" => LlTy::Vec(8, Box::new(LlTy::I32)),
        "v2i64" => LlTy::Vec(2, Box::new(LlTy::I64)),
        t if t.starts_with("option<") => LlTy::Box,
        t if t.starts_with("result<") => LlTy::Box,
        _ => LlTy::Opaque,
    }
}

fn common_type(a: &LlTy, b: &LlTy) -> LlTy {
    if a == b {
        return a.clone();
    }
    if matches!(a, LlTy::F64) || matches!(b, LlTy::F64) {
        return LlTy::F64;
    }
    if matches!(a, LlTy::F32) || matches!(b, LlTy::F32) {
        return LlTy::F32;
    }
    if matches!(a, LlTy::I64 | LlTy::Box) || matches!(b, LlTy::I64 | LlTy::Box) {
        return LlTy::I64;
    }
    if matches!(a, LlTy::I1) && matches!(b, LlTy::I1) {
        return LlTy::I1;
    }
    LlTy::I32
}

fn type_size_bytes(ty: &LlTy) -> usize {
    match ty {
        LlTy::I1 | LlTy::I8 => 1,
        LlTy::I16 => 2,
        LlTy::I32 | LlTy::F32 | LlTy::Opaque => 4,
        LlTy::I64 | LlTy::Box | LlTy::F64 | LlTy::Str | LlTy::Ptr(_) | LlTy::Fn(_, _) => 8,
        LlTy::Array(elem, len) => type_size_bytes(elem) * (*len).max(1),
        LlTy::Vec(len, elem) => type_size_bytes(elem) * (*len).max(1),
        LlTy::Void => 0,
    }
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

/// Expected parameter type for the shared std.string kernels, by position.
fn stdlib_kernel_param(name: &str, i: usize) -> Option<LlTy> {
    let tys: &[LlTy] = match name {
        "trim" => &[LlTy::Str],
        "index_of" => &[LlTy::Str, LlTy::Str],
        "substring" => &[LlTy::Str, LlTy::I32, LlTy::I32],
        "repeat" | "char_at" => &[LlTy::Str, LlTy::I32],
        "to_string" => &[LlTy::I64],
        "parse_int" => &[LlTy::Str],
        _ => return None,
    };
    tys.get(i).cloned()
}

fn sanitize_ident(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })        .collect()
}

/// Deterministic UTF-8 hex mangling for non-ASCII identifiers (SPEC-08).
/// Replaces every non-ASCII alphanumeric char with `_uXXXX_` so distinct
/// source identifiers can never collide. Prepends `_` for digit-leading
/// names or C reserved words.
fn sanitize_ident_strict(name: &str) -> String {
    let c_reserved: &[&str] = &[
        "auto", "break", "case", "char", "const", "continue", "default", "do",
        "double", "else", "enum", "extern", "float", "for", "goto", "if",
        "inline", "int", "long", "register", "restrict", "return", "short",
        "signed", "sizeof", "static", "struct", "switch", "typedef", "union",
        "unsigned", "void", "volatile", "while", "_Bool", "_Complex",
        "_Imaginary", "_Alignas", "_Alignof", "_Atomic", "_Generic",
        "_Noreturn", "_Static_assert", "_Thread_local",
        "main", "printf", "scanf", "malloc", "free", "calloc", "realloc",
        "exit", "abort", "assert", "strlen", "strcmp", "strcpy",
    ];
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push_str(&format!("_u{:x}_", ch as u32));
        }
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if c_reserved.contains(&out.as_str()) {
        out.insert(0, '_');
    }
    out
}

fn sanitize_reg(r: &str) -> String {
    sanitize_ident(r.trim().trim_start_matches('%'))
}

fn parse_fn_header(line: &str) -> Option<(String, LlFnSig)> {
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
            params.push((parse_ll_type(&ty), pname));
        }
    }

    let arrow = rest[paren_end..].find("->")? + paren_end;
    let ret = rest[arrow + 2..].trim().trim_end_matches('{').trim();

    Some((
        name,
        LlFnSig {
            params,
            ret: parse_ll_type(ret),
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

fn extract_lir_string_bytes(line: &str) -> Option<Vec<u8>> {
    let start = line.find('"')?;
    let end = line.rfind('"')?;
    if end <= start {
        return None;
    }
    Some(decode_lir_escapes(&line[start + 1..end]))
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

fn llvm_escape_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\22"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{:02X}", b)),
        }
    }
    out
}

fn quantum_intrinsic(name: &str) -> Option<(&'static str, usize)> {
    match name {
        "alloc_qubit" => Some(("lo_q_alloc", 0)),
        "KW_MEASURE" | "measure" => Some(("lo_q_measure", 1)),
        "H" => Some(("lo_q_h", 1)),
        "CNOT" => Some(("lo_q_cnot", 2)),
        _ => None,
    }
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

fn fmt_len(name: &str) -> usize {
    match name {
        ".fmt_i32" => 4,
        ".fmt_i64" => 6,
        ".fmt_f64" => 4,
        ".fmt_str" => 4,
        ".fmt_char" => 4,
        ".fmt_ptr" => 4,
        _ => 4,
    }
}

impl Backend for LlvmBackend {
    fn name(&self) -> &'static str {
        "llvm"
    }

    fn set_target_arch(&mut self, arch: &str) {
        self.target_arch = arch.to_string();
    }

    fn emit(
        &self,
        lir_source: &str,
        extra_objects: &[std::path::PathBuf],
    ) -> Result<Vec<u8>, BackendError> {
        let ir = self.emit_ir(lir_source)?;
        let td = TempDir::new("loc-llvm")?;
        let ll_path = td.path().join("loc-out.ll");
        let bin_path = td.path().join("loc-out-llvm");
        // Extended std.string kernels and option/result runtime: the same C
        // files the C backend embeds.
        let kernels_path = td.path().join("string_kernels.c");
        let kernels = format!(
            "#ifndef _WIN32\n#ifndef _POSIX_C_SOURCE\n#define _POSIX_C_SOURCE 200809L\n#endif\n#endif\n\
             #include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n\
             {}\n\
             #define malloc(size) lo_alloc_typed((size), 8, LO_MAP_LEAF)\n\
             {}\n\
             #undef malloc\n\
             #define malloc(size) lo_alloc((size), 8)\n\
             {}\n\
             #undef malloc\n\
             {}",
            crate::backend::c::GC_RUNTIME_C,
            crate::backend::c::STRING_KERNELS_C,
            crate::backend::c::OPTION_RUNTIME_C,
            crate::backend::c::PROFILE_KERNELS_C
        );
        fs::write(&kernels_path, kernels).map_err(BackendError::IoError)?;
        fs::write(&ll_path, &ir).map_err(BackendError::IoError)?;
        let mut compiled = false;
        for compiler in crate::backend::compiler_candidates() {
            let mut args = vec![
                "-x",
                "ir",
                ll_path.to_str().unwrap(),
                "-x",
                "c",
                kernels_path.to_str().unwrap(),
                "-o",
                bin_path.to_str().unwrap(),
                "-O3",
                crate::backend::target_march(&self.target_arch),
                "-flto",
                "-fomit-frame-pointer",
            ];
            // Append extra object files (e.g. from lo-bin-addon) for linking.
            for obj in extra_objects {
                args.push(obj.to_str().unwrap_or(""));
            }
            // lld and the console-subsystem flag are Windows-specific; other
            // hosts use their default linker.
            #[cfg(target_os = "windows")]
            {
                args.push("-fuse-ld=lld");
                args.push("-Wl,/SUBSYSTEM:CONSOLE");
                // The explicit host triple is intentional; clang adds its
                // MSVC toolchain version and overrides it.
                args.push("-Wno-override-module");
            }
            let result = Command::new(compiler).args(&args).status();
            match result {
                Ok(s) if s.success() => {
                    compiled = true;
                    break;
                }
                _ => continue,
            }
        }
        if !compiled {
            return Err(BackendError::LinkerError(
                "no compiler found for LLVM IR".into(),
            ));
        }
        fs::read(&bin_path).map_err(BackendError::IoError)
    }
}

/// Assign a root slot to every parameter and every register defined in the
/// function. The slot array is registered once at entry; definitions store
/// their current value into it.
fn collect_root_slots(sig: &LlFnSig, lines: &[&str]) -> HashMap<String, usize> {
    let mut slots: HashMap<String, usize> = HashMap::new();
    for (_, name) in &sig.params {
        let key = sanitize_ident(name);
        let next = slots.len();
        slots.entry(key).or_insert(next);
    }
    for line in lines {
        let text = line.trim();
        if text == "}" {
            break;
        }
        let Some(rest) = text.strip_prefix('%') else {
            continue;
        };
        let Some((name, _)) = rest.split_once(' ') else {
            continue;
        };
        if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            let next = slots.len();
            slots.entry(name.to_string()).or_insert(next);
        }
    }
    slots
}

fn emit_root_prologue(
    ir: &mut String,
    sig: &LlFnSig,
    slots: &HashMap<String, usize>,
    array: usize,
) {
    ir.push_str(&format!("  %lo_roots = alloca [{} x i8*]\n", array));
    ir.push_str("  call void @lo_gc_root_begin()\n");
    for (ty, name) in &sig.params {
        let key = sanitize_ident(name);
        if let Some(index) = slots.get(&key) {
            emit_root_store(ir, *index, array, &key, ty);
            emit_root_register(ir, &key, ty);
        }
    }
}

/// Store one SSA value into its root slot. Non-pointer values are converted to
/// `i8*`; the collector treats them conservatively (it only follows values that
/// point into the tracked heap).
fn emit_root_store(out: &mut String, index: usize, array: usize, name: &str, ty: &LlTy) {
    out.push_str(&format!(
        "  %lo_root_{name} = getelementptr [{} x i8*], [{} x i8*]* %lo_roots, i64 0, i64 {}\n",
        array, array, index
    ));
    let store = |out: &mut String, value: &str| {
        out.push_str(&format!("  store i8* {value}, i8** %lo_root_{name}\n"));
    };
    match ty {
        LlTy::Str | LlTy::Fn(_, _) => store(out, &format!("%{name}")),
        LlTy::Ptr(_) => {
            out.push_str(&format!(
                "  %lo_val_{name} = bitcast {} %{name} to i8*\n",
                ty.ir()
            ));
            store(out, &format!("%lo_val_{name}"));
        }
        LlTy::I64 => {
            out.push_str(&format!(
                "  %lo_val_{name} = inttoptr i64 %{name} to i8*\n"
            ));
            store(out, &format!("%lo_val_{name}"));
        }
        LlTy::I32 | LlTy::Opaque => {
            out.push_str(&format!("  %lo_val_{name}_i = sext i32 %{name} to i64\n"));
            out.push_str(&format!(
                "  %lo_val_{name} = inttoptr i64 %lo_val_{name}_i to i8*\n"
            ));
            store(out, &format!("%lo_val_{name}"));
        }
        LlTy::I16 | LlTy::I8 | LlTy::I1 => {
            out.push_str(&format!(
                "  %lo_val_{name}_i = zext i{} %{name} to i64\n",
                ty.bit_width()
            ));
            out.push_str(&format!(
                "  %lo_val_{name} = inttoptr i64 %lo_val_{name}_i to i8*\n"
            ));
            store(out, &format!("%lo_val_{name}"));
        }
        LlTy::F64 => {
            out.push_str(&format!(
                "  %lo_val_{name}_i = bitcast double %{name} to i64\n"
            ));
            out.push_str(&format!(
                "  %lo_val_{name} = inttoptr i64 %lo_val_{name}_i to i8*\n"
            ));
            store(out, &format!("%lo_val_{name}"));
        }
        LlTy::F32 => {
            out.push_str(&format!(
                "  %lo_val_{name}_i32 = bitcast float %{name} to i32\n"
            ));
            out.push_str(&format!(
                "  %lo_val_{name}_i = zext i32 %lo_val_{name}_i32 to i64\n"
            ));
            out.push_str(&format!(
                "  %lo_val_{name} = inttoptr i64 %lo_val_{name}_i to i8*\n"
            ));
            store(out, &format!("%lo_val_{name}"));
        }
        _ => {}
    }
}

/// Register a stored root slot with its descriptor: one pointer word for
/// pointer-bearing values, conservative for 64-bit opaque values, nothing for
/// scalars.
fn emit_root_register(out: &mut String, name: &str, ty: &LlTy) {
    let map = match ty {
        LlTy::Str | LlTy::Ptr(_) | LlTy::Fn(_, _) | LlTy::Box => Some(1),
        _ => None,
    };
    let Some(map) = map else {
        return;
    };
    out.push_str(&format!(
        "  %lo_root_{name}_addr = bitcast i8** %lo_root_{name} to i8*\n"
    ));
    if map == 0 {
        out.push_str(&format!(
            "  call void @lo_gc_root_add(i8* %lo_root_{name}_addr, i64 8)\n"
        ));
    } else {
        out.push_str(&format!(
            "  call void @lo_gc_root_add_typed(i8* %lo_root_{name}_addr, i32 {map})\n"
        ));
    }
}

/// Register the memory behind an alloca with per-element descriptors.
/// `ptr` is an SSA name of type `ty*`.
fn emit_region_roots(
    out: &mut String,
    ptr: &str,
    ty: &LlTy,
    unique: &str,
    counter: &mut usize,
) {
    match ty {
        LlTy::Str | LlTy::Ptr(_) | LlTy::Fn(_, _) => {
            let cast = format!("{unique}_root{}", *counter);
            *counter += 1;
            out.push_str(&format!(
                "  %{} = bitcast {}* %{} to i8*\n",
                cast,
                ty.ir(),
                ptr
            ));
            out.push_str(&format!(
                "  call void @lo_gc_root_add_typed(i8* %{}, i32 1)\n",
                cast
            ));
        }
        LlTy::I64 => {
            let cast = format!("{unique}_root{}", *counter);
            *counter += 1;
            out.push_str(&format!("  %{} = bitcast i64* %{} to i8*\n", cast, ptr));
            out.push_str(&format!(
                "  call void @lo_gc_root_add(i8* %{}, i64 8)\n",
                cast
            ));
        }
        LlTy::Array(elem, len) => {
            for index in 0..*len {
                let elem_ptr = format!("{unique}_root{}", *counter);
                *counter += 1;
                out.push_str(&format!(
                    "  %{} = getelementptr [{} x {}], [{} x {}]* %{}, i64 0, i64 {}\n",
                    elem_ptr,
                    (*len).max(1),
                    elem.ir(),
                    (*len).max(1),
                    elem.ir(),
                    ptr,
                    index
                ));
                emit_region_roots(out, &elem_ptr, elem, unique, counter);
            }
        }
        _ => {}
    }
}

/// Update the root slots after every definition and pop the root frame before
/// each return.
fn instrument_llvm_roots(
    body: &str,
    values: &HashMap<String, LlTy>,
    slots: &HashMap<String, usize>,
    array: usize,
) -> String {
    let mut out = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed == "ret" || trimmed.starts_with("ret ") {
            out.push_str("  call void @lo_gc_root_end()\n");
            out.push_str(line);
            out.push('\n');
            continue;
        }
        out.push_str(line);
        out.push('\n');
        if let Some(rest) = trimmed.strip_prefix('%') {
            if let Some((name, _)) = rest.split_once(" = ") {
                if let (Some(index), Some(ty)) = (slots.get(name), values.get(name)) {
                    emit_root_store(&mut out, *index, array, name, ty);
                    emit_root_register(&mut out, name, ty);
                    // The alloca's memory is not an SSA value: register its
                    // region with precise per-element maps.
                    if trimmed.contains(" = alloca ") {
                        if let LlTy::Ptr(inner) = ty {
                            let mut counter = 0usize;
                            emit_region_roots(&mut out, name, inner, name, &mut counter);
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_slots_and_stores() {
        let sig = LlFnSig {
            params: vec![(LlTy::Str, "s".into())],
            ret: LlTy::Void,
        };
        let slots = collect_root_slots(&sig, &["%r1 = add i32 0, 1", "}"]);
        assert_eq!(slots.len(), 2);
        let mut ir = String::new();
        emit_root_prologue(&mut ir, &sig, &slots, 2);
        assert!(ir.contains("call void @lo_gc_root_add_typed(i8*"));
        assert!(ir.contains("i32 1"));
        assert!(ir.contains("store i8* %s"));

        let boxed = LlFnSig {
            params: vec![(LlTy::Box, "box".into())],
            ret: LlTy::Void,
        };
        let boxed_slots = collect_root_slots(&boxed, &["}"]);
        let mut boxed_ir = String::new();
        emit_root_prologue(&mut boxed_ir, &boxed, &boxed_slots, 1);
        assert!(boxed_ir.contains("lo_gc_root_add_typed"));
        assert!(!boxed_ir.contains("@lo_gc_root_add(i8*"));

        // A plain i64 is not a GC pointer: it is not registered at all.
        let plain = LlFnSig {
            params: vec![(LlTy::I64, "n".into())],
            ret: LlTy::Void,
        };
        let plain_slots = collect_root_slots(&plain, &["}"]);
        let mut plain_ir = String::new();
        emit_root_prologue(&mut plain_ir, &plain, &plain_slots, 1);
        assert!(!plain_ir.contains("lo_gc_root_add"));

        let mut values = HashMap::new();
        values.insert("r1".to_string(), LlTy::I32);
        let body = instrument_llvm_roots("  %r1 = add i32 0, 1\n  ret void\n", &values, &slots, 2);
        assert!(body.contains("store i8*"));
        assert!(body.contains("call void @lo_gc_root_end()"));

        // alloca memory is not an SSA value: its whole region must be a root.
        let mut alloca_values = HashMap::new();
        alloca_values.insert(
            "r1".to_string(),
            LlTy::Ptr(Box::new(LlTy::Array(Box::new(LlTy::Str), 4))),
        );
        let alloca_slots = collect_root_slots(&sig, &["%r1 = alloca [4 x i8*]", "}"]);
        let alloca_array = alloca_slots.len();
        let alloca_body = instrument_llvm_roots(
            "  %r1 = alloca [4 x i8*]\n  ret void\n",
            &alloca_values,
            &alloca_slots,
            alloca_array,
        );
        assert_eq!(alloca_body.matches("getelementptr [4 x i8*]").count(), 4);
        assert!(!alloca_body.contains("i64 16"));
    }

    #[test]
    fn test_target_triple_matches_host() {
        let backend = LlvmBackend::new();
        let ir = backend
            .emit_ir("lir 1.2.0\nmodule main {\n}\n")
            .expect("empty module");
        let expected = if cfg!(target_os = "windows") {
            "x86_64-pc-windows-msvc"
        } else if cfg!(target_os = "macos") {
            "x86_64-apple-darwin"
        } else {
            "x86_64-unknown-linux-gnu"
        };
        assert!(
            ir.contains(&format!("target triple = \"{}\"", expected)),
            "IR must declare the host triple, got:\n{}",
            ir.lines().take(3).collect::<Vec<_>>().join("\n")
        );
    }
}

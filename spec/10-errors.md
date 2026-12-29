# SPEC-10: Error Codes, Capabilities, and Sandbox

Version: 0.1 (Draft)
Status: Draft â€” open for RFC review
Dependencies: spec/00-conventions.md (spec-0.1), spec/01-ast.md (spec-0.1), spec/04-type-system.md (spec-0.1), spec/05-modules.md (spec-0.1)
Applies to: every `loc` implementation, every `lopm` command, every language pack under `langpacks/`

## 1. Motivation

Error codes MUST be stable across versions so that tools (lolsp, lodoc, CI scripts) can rely on them. Every error code has a stable identifier (E-examples, M-module, T-type, L-lexical, G-grammar, CAP-capability) and a human-readable message.

Effects and capabilities are opt-in. Without `--sandbox`, the capability checker is permissive (trusted code). With `--sandbox`, undeclared effects and missing capabilities are rejected.

## 2. Normative specification

### 2.1 Error code structure

**ERR-001.** Error codes have the format `<category><NNN>_<name>` where:
- `L` = Lexical (LEX-001 to LEX-999)
- `G` = Grammar (GRAM-001 to GRAM-999)
- `T` = Type (TYPE-001 to TYPE-999)
- `E` = Effect (EFF-001 to EFF-999)
- `M` = Module/Backend (MEM-001 to MEM-999, BCK-001 to BCK-999)
- `C` = Capability (CAP-001 to CAP-999)

**ERR-002.** Each error code MUST have a unique, stable string identifier that never changes between spec-0.1 minor versions.

**ERR-003.** Each error code MUST have a human-readable message.

**ERR-004.** Human-readable messages MAY be localized by language packs (`langpacks/{iso}/errors.json`, SPEC-00 CONV-065). The error code is normative and MUST NOT change with the language; when no translation exists the English message is used.

### 2.2 Lexical errors (L)

| Code | Meaning |
|------|---------|
| L0001 | BOM forbidden (lexer rejects leading BOM) |
| L0002 | Invalid UTF-8 |
| L0003 | NUL byte in source |
| L004 | Shebang only on first line |
| L020 | Bidi control character in identifier |
| L030 | Bad digit separator |
| L031 | Integer overflow |
| L040 | Bad escape in string |
| L041 | Invalid UTF-8 in string |
| L050 | Unterminated comment |
| L051 | Comment nesting limit |
| L060 | Unknown language pack |
| L062 | Bad directive |
| L063 | Missing pragma argument |
| L070 | Ambiguous lingua directive |
| L071 | Tab or Unicode indent |
| L072 | Unexpected indent |
| L073 | Inconsistent dedent |
| L075 | Chained comparison |
| L076 | Misplaced try |
| L080 | Missing then |
| L081 | Oneline block |
| L082 | Effects position |

### 2.3 Grammar errors (G)

| Code | Meaning |
|------|---------|
| G001 | Bad grammar JSON |
| G002 | Keyword prefix conflict |
| G003 | Multiphrase not declared |

### 2.4 Type errors (T)

| Code | Meaning |
|------|---------|
| T001 | Cannot infer generic |
| T002 | Bound not satisfied |
| T003 | Inference failed |
| T004 | Return type mismatch |
| T005 | Literal type mismatch |
| T006 | Negate unsigned |
| T007 | Null on non-Option |
| T008 | Cannot infer generic argument |
| T010 | Qubit not copy (linear type) |

### 2.5 Effect errors (E)

| Code | Meaning |
|------|---------|
| E001 | Undeclared effect |
| E002 | Effect mismatch |
| E020 | Await outside async |
| E040 | Missing capability |

### 2.6 Module errors (M)

| Code | Meaning |
|------|---------|
| M001 | Duplicate module |
| M002 | Circular import |
| M003 | Module not found |
| M004 | Re-export conflict |
| M005 | Re-export of non-exported name |
| M010 | Use after move |
| M011 | Partial move / copy |
| M020 | Borrow conflict |
| M021 | Dangling reference |
| M024 | Return local ref |
| M025 | Reborrow conflict |
| M030 | Lifetime mismatch |
| M031 | Lifetime transitivity |
| M034 | Stack overflow |
| M040 | Double drop |
| M041 | Panic in drop |
| M060 | Qubit not released |
| M061 | Qubit alias |
| M062 | Qubit consumed by measure |

### 2.7 Capability errors (CAP)

| Code | Meaning |
|------|---------|
| CAP-001 | Missing capability |

### 2.8 Capabilityâ†”Effect map

| Effect | Capability |
|--------|------------|
| `[IO]` | `io` |
| `[DATABASE]` | `database` |
| `[NETWORK]` | `network` |
| `[FILESYSTEM]` | `filesystem` |
| `[QUANTUM]` | `quantum` |

## 3. Capability checking

**CAP-001.** Effects are enforced at type-check time. A function that uses `print` requires `[IO]`; `read_file` requires `[FILESYSTEM]`; `write_file` requires `[FILESYSTEM]`; quantum blocks require `[QUANTUM]`.

**CAP-002.** `--sandbox` enables default-deny capability checking. Without `--sandbox`, the checker is permissive (trusted code).

**CAP-003.** `--capabilities io,database` grants capabilities on the command line, merging with `lopm.toml` `[capabilities]` grants.

**CAP-004.** `capability_for_effect` maps: `read_file`â†’`filesystem`, `write_file`â†’`filesystem`, `print`â†’`io`, `quantum.alloc`â†’`QUANTUM`, etc.

**CAP-005.** `--sandbox` with no grants denies all capabilities except those explicitly granted.

## 3. What is NOT claimed

1. **OS-level syscall sandbox** â€” `--sandbox` is opt-in capability checking at compile time, not OS-level syscall interception.
2. **Package signing** â€” not implemented in spec-0.1.
3. **Runtime dynamic dispatch checks** â€” capability checking is static (compile-time), not runtime.
4. **`read_file` uses `[FILESYSTEM]`** â€” implemented: `read_file`/`write_file` check `[FILESYSTEM]` and require the `filesystem` capability (SPEC-05 EFF-007, SPEC-06 STD-003).
5. **Print checked only when sandbox enabled** â€” print capability checking is conditional on `--sandbox`.

## 4. Testing

Every rule in this specification carries a stable identifier (CAP-001 through CAP-030+, E-001 through E-040+, M-001 through M-060+). Conformance tests must verify that:

1. Each error code has a unique, stable identifier.
2. Error messages match the specification.
3. A type error in English produces the same error code in Romanian, French, Arabic, Chinese, Russian, Japanese.
4. Capability checking rejects undeclared effects and missing capabilities when `--sandbox` is enabled.
5. Capability checking is permissive when `--sandbox` is not enabled.

## 5. What is NOT claimed

1. **Byte-identical machine code** across languages or backends. Only normalized LIR structure and supported-core behavior are verified.
2. **Complete type checking**. Some type errors may not be caught at spec-0.1; the type checker is partial.
3. **Full quantum semantics**. Quantum is a deterministic state-vector simulator; shot sampling, noise, and hardware execution are not modeled.
4. **Async/await/spawn scheduling**. `spawn` runs on a real OS thread, but there is no lightweight-thread scheduler or async I/O suspension; the `'static`/`Send` bounds are checked for spawn closures (EFF-031/EFF-032).
5. **Escaping or higher-order closures**. Closures are lowered to direct calls with captured values as arguments. Storing a closure in a data structure, returning it, or calling it through a function pointer is not supported.
6. **OS-level syscall sandbox** â€” `--sandbox` is opt-in capability checking at compile time, not OS-level syscall interception.
7. **`read_file` uses `[FILESYSTEM]`** â€” implemented: `read_file`/`write_file` check `[FILESYSTEM]` and require the `filesystem` capability (SPEC-05 EFF-007, SPEC-06 STD-003).
8. **Print checked only when sandbox enabled** â€” print capability checking is conditional on `--sandbox`.


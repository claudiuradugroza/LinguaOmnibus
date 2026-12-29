# SPEC-05: Modules, Imports, and Scoping

Version: 0.1 (Draft)
Status: Draft â€” open for RFC review
Dependencies: spec/00-conventions.md (spec-0.1), spec/01-ast.md (spec-0.1), spec/04-type-system.md (spec-0.1)
Applies to: every `.lo` source file, every `loc` implementation, every language pack under `langpacks/`, every `lopm` operation

## 1. Motivation

Modules are the unit of code organization in Lingua Omnibus. A module is a single `.lo` file. Imports are explicit, lexical, and resolve to a single canonical module path. There is no implicit global namespace, no wildcard imports, and no automatic module merging.

This document defines:
- How modules are declared and named
- How imports resolve to files
- What is exported and how visibility works
- Scope rules for names (module-level, block-level, loop-level)
- How names are canonicalized for cross-language AST parity

## 2. Normative specification

### 2.1 Module declaration

**MOD-001.** A `.lo` source file is a module. The module name is derived from the file path relative to the project root or package root, using `/` as separator and stripping the `.lo` extension.

**MOD-002.** A module may optionally declare its own name with `#module: <name>` as the first line (before `#lingua:`). If present, this overrides the file-path-derived name. If absent, the file path is used.

**MOD-003.** Module names MUST be unique within a package. Two modules with the same name is a compile error `MOD-003_duplicate_module`.

### 2.2 Import declaration

**MOD-010.** Import syntax: `import <path>;` or `import <path> as <alias>;`. The `import` statement MUST appear at the top of the file, after the `#lingua:` directive and optional `#module:` directive, before any declarations.

**MOD-011.** Import paths are resolved relative to the importing module's directory, then relative to the package root (the directory containing `loc.toml`), then relative to the standard library path. Resolution order:
1. Relative to the importing module's directory
2. Relative to the package root
3. Relative to the standard library path

**MOD-012.** An imported module's public items are accessible via the import name: `modulename.item`. If an alias is declared with `import path as alias`, the alias is used instead.

**MOD-013.** Wildcard imports (`import *`) are NOT supported in spec-0.1. Each imported name must be explicitly referenced.

**MOD-014.** Circular imports are detected and rejected with error `MOD-014_circular_import`.

**MOD-015.** Importing a non-existent module is rejected with error `MOD-015_module_not_found`.

**MOD-016.** Importing a module that has no exported items is allowed but produces no bindings.

### 2.3 Exports and visibility

**MOD-020.** All top-level declarations in a module are public by default: functions, structs, enums, interfaces, impls, consts, vars, macros. There is no `private` keyword in spec-0.1.

**MOD-021.** A module may re-export an imported name with `reexport name as newname;` or `reexport name;`. The re-exported name is accessible to importers of the re-exporting module.

**MOD-022.** Re-exporting a name that collides with a locally defined name is rejected with error `MOD-022_reexport_conflict`.

**MOD-023.** Re-exporting a name that was imported but not exported by the source module is rejected with error `MOD-023_not_exported`.

### 2.4 Name resolution and scope

**MOD-030.** Scope levels, from outermost to innermost:
1. Module scope â€” function names, struct names, enum names, interface names, impl names, const names, var names, macro names, import names
2. Block scope â€” variables declared inside a block `{ ... }` are scoped to that block
3. Loop scope â€” loop variables declared in `while` condition or `for` pattern are scoped to the loop body
4. Match scope â€” pattern bindings in match arms are scoped to the arm body

**MOD-031.** A variable declared in an inner scope shadows a variable with the same name in an outer scope. Shadowing is allowed.

**MOD-032.** A variable declared in an outer scope is accessible in an inner scope unless shadowed.

**MOD-033.** A variable declared in a block is NOT accessible outside that block.

**MOD-034.** A function parameter is scoped to the function body.

**MOD-035.** A pattern binding in a match arm is scoped to that arm's body.

### 2.5 Canonical module naming

**MOD-040.** In canonical LIR and canonical AST, module names are normalized:
- All path separators `/` are replaced with `_`
- The module name is lowercased
- Non-alphanumeric characters (except `_`) are replaced with `_`

**MOD-041.** In canonical LIR, function names are qualified as `module_name.function_name`. Struct names are qualified as `module_name.StructName`. Etc.

**MOD-042.** Two modules with the same canonical name (after normalization) is a compile error, even if they differ in case or separator style.

## 3. Examples

### Example 1: Basic import

**File `math/vec.lo`:**
```lo
#lingua: EN
pub function add(a: i32, b: i32) returns i32:
    return a + b
```

**File `main.lo`:**
```lo
#lingua: EN
import math/vec

function main() returns Unit:
    var r = vec::add(3, 4)
    print(r)
    return ()
```

**Canonical AST:**
```json
{
  "kind": "File",
  "items": [
    {
      "kind": "Import",
      "path": "math_vec",
      "alias": null
    },
    {
      "kind": "FunctionDecl",
      "name": "math_vec_add",
      "params": [
        { "kind": "Type::Int32", "name": "a" },
        { "kind": "Type::Int32", "name": "b" }
      ],
      "ret": { "kind": "Type::Int32" },
      "effects": [],
      "body": {
        "kind": "Block",
        "stmts": [
          {
            "kind": "ReturnStmt",
            "expr": {
              "kind": "BinaryOp",
              "op": "+",
              "left": { "kind": "Ident", "name": "a" },
              "right": { "kind": "Ident", "name": "b" }
            }
          }
        ]
      }
    },
    {
      "kind": "FunctionDecl",
      "name": "main",
      "params": [],
      "ret": { "kind": "Type::Unit" },
      "effects": [],
      "body": {
        "kind": "Block",
        "stmts": [
          {
            "kind": "VarDecl",
            "name": "r",
            "ty": { "kind": "Type::Int32" },
            "value": {
              "kind": "CallExpr",
              "callee": { "kind": "Ident", "name": "math_vec_add" },
              "args": [
                { "kind": "Literal", "value": 3 },
                { "kind": "Literal", "value": 4 }
              ]
            }
          },
          {
            "kind": "ExprStmt",
            "expr": {
              "kind": "CallExpr",
              "callee": { "kind": "Ident", "name": "print" },
              "args": [
                { "kind": "Ident", "name": "r" }
              ]
            }
          },
          {
            "kind": "ReturnStmt",
            "expr": null
          }
        ]
      }
    }
  ]
}
```

## 4. What is NOT claimed

1. **Byte-identical machine code** across languages or backends. Only normalized LIR structure and supported-core behavior are verified.
2. **Module resolution across package boundaries** is not specified in detail; `loc.toml` format is defined in spec-04-packages.md.
3. **Circular import detection** may vary in error message text but MUST reject with `MOD-014_circular_import`.
4. **Wildcard imports** (`import *`) are explicitly not supported in spec-0.1.
5. **Private visibility** is not supported in spec-0.1; all top-level declarations are public.

## 4. Testing

Every rule in this specification carries a stable identifier (MOD-001 through MOD-042). Conformance tests in `tests/conformance/mod/` must verify that:

1. Module name derivation from file path is correct.
2. Import resolution finds the correct file.
3. Import aliasing works correctly.
4. Circular imports are rejected with `MOD-014_circular_import`.
5. Module-not-found is rejected with `MOD-015_module_not_found`.
6. Re-export conflicts are rejected with `MOD-022_reexport_conflict`.
7. Non-exported re-export is rejected with `MOD-023_not_exported`.
8. Scope rules are respected (block scope, loop scope, match arm scope).
9. Shadowing works correctly.
10. Module name normalization works correctly (path separators â†’ `_`, lowercase).

A module resolution test that passes in English must also pass in Romanian, French, Arabic, Chinese, Russian, and Japanese with the same result.

## 5. What is NOT claimed

1. **Byte-identical machine code** across languages or backends. Only normalized LIR structure and supported-core behavior are verified.
2. **Module resolution across package boundaries** is not fully specified; `loc.toml` format is defined in spec-04-packages.md.
3. **Wildcard imports** (`import *`) are explicitly not supported in spec-0.1.
4. **Private visibility** is not supported in spec-0.1; all top-level declarations are public.
5. **Circular import detection** may vary in error message text but MUST reject with `MOD-014_circular_import`.


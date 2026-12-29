# SPEC-08: Package Manager (lopm) and Package Manifest

Version: 0.1 (Draft)
Status: Draft â€” open for RFC review
Dependencies: spec/00-conventions.md (spec-0.1), spec/01-ast.md (spec-0.1), spec/04-type-system.md (spec-0.1), spec/05-modules.md (spec-0.1)
Applies to: every `loc.toml` file, every `lopm` command, every `impl/loc/build` operation, every `impl/loc/run` operation

## 1. Motivation

Lingua Omnibus packages are self-contained directories with a `loc.toml` manifest and `.lo` source files. The package manager (`lopm`) handles local packaging, vendor staging, and install. There is NO remote registry in spec-0.1; `publish` is verified local package staging, not registry upload.

This document defines:
- Package manifest format (`loc.toml`)
- Package directory structure
- `lopm` commands and their semantics
- How `loc` resolves package dependencies at build/run time
- What is NOT claimed about remote registries or signing

## 2. Normative specification

### 2.1 Package manifest (`loc.toml`)

**PKG-001.** Every package root MUST contain a `loc.toml` file in TOML format.

**PKG-002.** The manifest MUST contain a `[package]` table with:
- `name` â€” package name, lowercase, alphanumeric + hyphens/underscores only
- `version` â€” semver string (semver 2.0.0)
- `description` â€” human-readable description
- `license` â€” SPDX license identifier
- `authors` â€” array of strings
- `spec_compatibility` â€” Lingua Omnibus spec version this package targets (e.g. `"0.1"`)
- `lir_version` â€” LIR version this package targets (e.g. `"1.2.0"`)

**PKG-003.** The manifest MAY contain a `[dependencies]` table mapping package names to version constraints:
```
[dependencies]
std.io   = "0.1"
std.net  = "0.1"
std.json = "0.1"
```

**PKG-004.** The manifest MAY contain a `[pons]` table for Pons framework configuration:
```
[pons]
default_lang = "en"
languages = ["en", "ro", "fr"]
```

**PKG-005.** Version strings MUST follow semver 2.0.0: `MAJOR.MINOR.PATCH` optionally followed by pre-release and build metadata.

**PKG-006.** Package names MUST match the regex `^[a-z0-9]([a-z0-9_-]*[a-z0-9])?$`.

### 2.3 Package directory structure

**PKG-010.** A package directory MUST contain:
- `loc.toml` â€” package manifest
- `src/` â€” source directory containing `.lo` files

**PKG-011.** A package directory MAY contain:
- `tests/` â€” test directory containing `.lo` files
- `examples/` â€” example directory containing `.lo` files
- `locales/` â€” language pack keyword files
- `LICENSE` â€” license file
- `README.md` â€” package documentation

**PKG-012.** All `.lo` files inside a package MUST start with `#lingua: <iso>` directive.

**PKG-013.** All `.lo` files MUST be UTF-8 without BOM.

### 2.4 lopm commands

**PKG-020.** `lopm init <name>` â€” creates a new package directory with `loc.toml`, `src/`, and `tests/`.

**PKG-021.** `lopm check` â€” validates `loc.toml` and all `.lo` files in the current package.

**PKG-022.** `lopm list` â€” lists installed packages in `vendor/` or `.lopm/cache/`.

**PKG-023.** `lopm version` â€” prints lopm version, spec compatibility, and LIR version.

**PKG-024.** `lopm install <path>` â€” installs a local directory package into `vendor/<name>/`.

**PKG-025.** `lopm install --vendor` â€” installs all packages from `vendor/` into `.lopm/cache/`.

**PKG-026.** `lopm install --offline` â€” same as `--vendor`; no network fetch.

**PKG-027.** `lopm publish` â€” verifies the current package checks out, then stages a distributable package directory in `.lopm-packages/`. No remote registry upload, no archive compression, no package signing.

**PKG-028.** Remote registry install is NOT implemented in spec-0.1. `lopm install` without a local directory path and without `--vendor`/`--offline` is rejected.

**PKG-029.** Package signing is NOT required in spec-0.1. (The reference implementation provides an opt-in extension: `lopm keygen` creates an Ed25519 key pair; `lopm publish` writes `CHECKSUMS.sha256` and signs it; `lopm install`/`verify` reject tampered or badly signed packages.)

**PKG-030.** Remote registry is NOT implemented in spec-0.1.

### 2.5 Capability grants

**PKG-031.** The `lopm.toml` manifest MAY contain a `[capabilities]` section granting capabilities:
```
[capabilities]
io = true
database = true
network = false
quantum = true
```

**PKG-032.** Capabilities are opt-in. Without sandbox enabled, the capability checker is permissive.

**PKG-033.** CLI `--capabilities` grants merge with `lopm.toml` grants.

## 3. What is NOT claimed

1. **Remote registry** â€” `lopm install` without a local path and without `--vendor`/`--offline` is rejected.
2. **Package signing** â€” not implemented in spec-0.1.
3. **Remote registry install** â€” not implemented in spec-0.1.
4. **`lopm test`** â€” not implemented in spec-0.1.
5. **Publish as registry upload** â€” `publish` is verified local package staging, not registry upload.

## 4. Testing

Every rule in this specification carries a stable identifier (PKG-001 through PKG-030+). Conformance tests must verify that:

1. `loc.toml` parsing accepts valid manifests and rejects invalid ones.
2. Package directory structure requirements are enforced.
3. `lopm init`, `check`, `list`, `version`, `publish`, `install` work as specified.
4. Remote registry install is rejected.
5. Capability grants are parsed correctly from `lopm.toml`.
6. Package name validation rejects invalid names.

A package test that passes on one machine must also pass on another with the same `loc.toml`.

## 5. What is NOT claimed

1. **Remote registry** â€” not implemented in spec-0.1.
2. **Package signing** â€” not implemented in spec-0.1.
3. **`lopm test`** â€” not implemented in spec-0.1.
4. **Publish as registry upload** â€” publish is verified local package staging, not registry upload.
5. **Cross-process concurrency** â€” linguadb is per-process only.


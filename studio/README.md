# Lingua Omnibus Studio

Desktop UI for the Lingua Omnibus toolchain, with two modes:

- **Playground** — edit a `.lo` program, then check it, run it, dump its
  canonical AST, emit LIR, or ask for a deterministic explanation.
- **Verify** — the measured state of the project: cross-language LIR and
  semantic parity, the conformance/negative test suite, backend equivalence,
  language packs, and keyword collisions.

## Architecture

| Path | Responsibility |
|---|---|
| `src-tauri/` | Tauri 2 shell. Rust commands spawn `loc`, `lotest`, and the Python verification scripts as subprocesses and return typed results. |
| `src/components/` | Renderable components, their Zod schemas, and the single registry that joins names, schemas, and implementations. |
| `src/genui/` | The GenUI contract: `ScreenSpec`/`ComponentSpec`, the whitelist and limits (`guards.ts`), the composer that validates before rendering, and the deterministic router from user actions to screens. |
| `src/modes/` | The Playground and Verify shells plus their slot layouts. |
| `src/stores/` | Zustand stores: session (source, caches, errors, history), mode, preferences. |
| `src/lib/` | Typed Tauri `invoke()` wrappers with browser fallbacks, shared result types, the SQLite/localStorage persistence layer (`db.ts`), and the `t()` i18n helper. |
| `src/i18n/` | Flat JSON dictionaries (`en.json`, `ro.json`). |
| `src/fixtures/` | Sample `.lo` programs copied from `examples/`, imported with Vite `?raw`. |

The GenUI layer can only render components that exist in
`src/components/registry.ts` and whose props validate against
`src/components/schemas.ts`. An invalid `ComponentSpec` is skipped and logged;
it never crashes the screen.

The LLM never produces truth about the language. Parity, test, and
equivalence numbers come deterministically from `loc`, `lotest`, and the
Python scripts; the GenUI layer only composes presentation. Verify mode never
imports the LLM path.

## Development

```sh
npm run setup        # build loc/lotest and install dependencies
npm run dev          # browser preview on http://localhost:1420
npm test             # Vitest unit tests (GenUI, i18n, fixtures)
npm run typecheck    # tsc --noEmit
npm run build        # typecheck + production bundle
npm run check:rust   # cargo check for the Tauri shell
npm run test:rust    # cargo test for the Tauri shell
npm run tauri dev    # desktop app (requires the Rust toolchain)
```

`scripts/setup.mjs` is the one-command installer: it locates the repository
root, builds `loc` and `lotest` in release mode, and runs `npm install`. Pass
`--run` to launch the desktop app afterwards, or `--browser` for the browser
preview.

Outside the Tauri shell the UI runs with deterministic preview data and the
header shows a **browser preview** badge.

### Toolchain discovery

The Tauri shell resolves the tools once at startup:

1. `LOC_BIN`, `LOTEST_BIN`, `PYTHON` environment variables, when set.
2. `impl/target/release/<tool>` (or `debug`) under the repository root.
3. The command name on `PATH`.

The repository root is found by walking up from the current directory until
`langpacks/` and `spec/` are found; `LINGUA_OMNIBUS_ROOT` overrides the search.
Verify mode's footer shows whether `loc`, `lotest`, and `python` were found.

The parity commands run the Python scripts in `ci/`, which expect a built
`impl/target/release/loc`.

## Persistence

`src-tauri` registers `tauri-plugin-sql` with a `sqlite:lingua-studio.db`
database (in the app config directory) and one migration:

| Table | Contents |
|---|---|
| `kv` | Preferences and cached verification results (JSON values). |
| `history` | Last 50 Playground actions (action, language, mode, source, summary). |

`src/lib/db.ts` is the only module that talks to the database. In the browser
preview it falls back to `localStorage`, so preferences, caches, and history
survive reloads without the desktop shell.

## Internationalization

All UI strings go through `t()` / `useT()` from `src/lib/i18n.ts`, backed by
flat JSON dictionaries in `src/i18n/`. English and Romanian are included; a
missing key falls back to English. Add a language by adding a dictionary and
an entry to `UI_LANGUAGES`. The selection is stored in the preferences table.

## Fixtures

`src/fixtures/index.ts` imports sample programs from `examples/` with Vite's
`?raw`, so the Playground can load content without filesystem access. The
`Load example…` selector switches both the source and its language (including
right-to-left layout for Arabic).

## Tauri commands

| Command | Returns |
|---|---|
| `toolchain_status` | Resolved paths and availability |
| `loc_check(source, language)` | Diagnostics |
| `loc_run(source, language)` | stdout/stderr/exit code/duration |
| `loc_dump_ast(source, language)` | Canonical AST JSON |
| `loc_emit_lir(source, language)` | LIR text |
| `lotest_run()` | Test totals by category |
| `verify_lir_parity()` | Parity groups |
| `verify_semantic_parity()` | Parity groups |
| `verify_backend_equivalence()` | Backend pairs |
| `list_packs()` | Language packs |
| `keyword_collisions()` | Collision warnings |

Commands return a structured error (`kind`, `message`, `exitCode`, `stdout`,
`stderr`) instead of panicking; the UI shows it in the error banner.

## Adding a component

1. Implement it in `src/components/`.
2. Add its Zod schema to `src/components/schemas.ts`.
3. Register it in `src/components/registry.ts`.
4. Emit it from `src/genui/router.ts` (and add a layout slot if needed).

## Adding a Tauri command

1. Add the Rust command under `src-tauri/src/commands/` and register it in
   `src-tauri/src/lib.rs`.
2. Add a typed wrapper and browser fallback in `src/lib/tauri.ts`.
3. Keep the shared shape in `src/lib/types.ts` in sync with Rust.
4. Call it from a store action in `src/stores/sessionStore.ts`.

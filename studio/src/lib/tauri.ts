// Typed wrappers over Tauri invoke().
// In a plain browser (no Tauri shell) every command falls back to
// deterministic preview data so the UI can be developed with `npm run dev`.
import { invoke } from "@tauri-apps/api/core";
import type {
  BackendEquivalenceResult,
  Collision,
  LocAstResult,
  LocCheckResult,
  LocRunResult,
  PackInfo,
  ParityResult,
  TestStatusResult,
} from "./types";

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(
  cmd: string,
  args: Record<string, unknown>,
  fallback: () => T,
): Promise<T> {
  if (!isTauri()) {
    return fallback();
  }
  return invoke<T>(cmd, args);
}

const PREVIEW_NOTE = " [browser preview: run inside the Tauri shell for real data]";

export function locCheck(source: string, language: string): Promise<LocCheckResult> {
  return call("loc_check", { source, language }, () => ({
    ok: true,
    diagnostics: [],
    fileCount: 1,
  }));
}

export function locRun(source: string, language: string): Promise<LocRunResult> {
  return call("loc_run", { source, language }, () => ({
    stdout: "",
    stderr: "loc run is not available in the browser preview" + PREVIEW_NOTE,
    exitCode: 1,
    durationMs: 0,
  }));
}

export function locDumpAst(source: string, language: string): Promise<LocAstResult> {
  return call("loc_dump_ast", { source, language }, () => ({
    canonical: { kind: "File", note: "AST dump requires the Tauri shell" + PREVIEW_NOTE },
  }));
}

export function lotestRun(): Promise<TestStatusResult> {
  return call("lotest_run", {}, () => ({
    total: 153,
    passed: 153,
    failed: 0,
    byCategory: {
      conformance: { passed: 116, total: 116 },
      negative: { passed: 37, total: 37 },
    },
  }));
}

export function verifyLirParity(): Promise<ParityResult> {
  return call("verify_lir_parity", {}, () => ({
    groups: [
      { id: "hello", languages: ["en", "ro", "de", "ja", "es", "ru", "fr", "ar", "zh"], status: "pass" },
      { id: "fibonacci", languages: ["en", "ro", "de", "ja", "es", "ru", "ar", "zh"], status: "pass" },
    ],
    totalGroups: 22,
    totalVariants: 189,
    identicalGroups: 22,
  }));
}

export function verifySemanticParity(): Promise<ParityResult> {
  return call("verify_semantic_parity", {}, () => ({
    groups: [],
    totalGroups: 22,
    totalVariants: 189,
    identicalGroups: 22,
  }));
}

export function verifyBackendEquivalence(): Promise<BackendEquivalenceResult> {
  return call("verify_backend_equivalence", {}, () => ({
    pairs: [
      { source: "C", target: "LLVM", agreed: 115, skipped: 11, disagreed: 0 },
      { source: "C", target: "x86_64", agreed: 99, skipped: 27, disagreed: 0 },
    ],
  }));
}

export function listPacks(): Promise<PackInfo[]> {
  return call("list_packs", {}, () => [
    { name: "English", code: "en", keywordCount: 44, exercised: true },
    { name: "Romanian", code: "ro", keywordCount: 44, exercised: true },
  ]);
}

export function keywordCollisions(): Promise<Collision[]> {
  return call("keyword_collisions", {}, () => [
    { pack: "es", keyword: "y", note: "KW_AND also appears in the common-identifier list" },
  ]);
}

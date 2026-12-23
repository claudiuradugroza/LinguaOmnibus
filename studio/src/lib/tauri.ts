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
  ToolchainStatus,
  ExplanationResult,
} from "./types";

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Shape of the structured error returned by the Rust commands. */
interface CommandErrorPayload {
  kind?: string;
  message?: string;
  exitCode?: number | null;
  stdout?: string;
  stderr?: string;
}

function toError(error: unknown): Error {
  if (error instanceof Error) {
    return error;
  }
  if (typeof error === "object" && error !== null && "message" in error) {
    const payload = error as CommandErrorPayload;
    const message = payload.message ?? "command failed";
    const detail = payload.stderr?.trim() || payload.stdout?.trim();
    return new Error(detail && !message.includes(detail) ? `${message}\n${detail}` : message);
  }
  return new Error(String(error));
}

async function call<T>(
  cmd: string,
  args: Record<string, unknown>,
  fallback: () => T,
): Promise<T> {
  if (!isTauri()) {
    return fallback();
  }
  try {
    return await invoke<T>(cmd, args);
  } catch (error) {
    throw toError(error);
  }
}

const PREVIEW_NOTE = " (browser preview: run inside the Tauri shell for real data)";

export function toolchainStatus(): Promise<ToolchainStatus> {
  return call("toolchain_status", {}, () => ({
    repoRoot: "browser preview",
    loc: "loc",
    lotest: "lotest",
    python: "python",
    locAvailable: false,
    lotestAvailable: false,
    pythonAvailable: false,
  }));
}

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
    stderr: "loc run is not available" + PREVIEW_NOTE,
    exitCode: 1,
    durationMs: 0,
  }));
}

export function locDumpAst(source: string, language: string): Promise<LocAstResult> {
  return call("loc_dump_ast", { source, language }, () => ({
    canonical: { kind: "File", note: "AST dump requires the Tauri shell" + PREVIEW_NOTE },
  }));
}

export function locEmitLir(source: string, language: string): Promise<string> {
  return call("loc_emit_lir", { source, language }, () =>
    [`; LIR preview for ${language}`, "; run inside the Tauri shell to emit real LIR", "func main() -> unit:", "  return"].join(
      "\n",
    ),
  );
}

export function lotestRun(): Promise<TestStatusResult> {
  return call("lotest_run", {}, () => ({
    total: 163,
    passed: 163,
    failed: 0,
    byCategory: {
      conformance: { passed: 122, total: 122 },
      negative: { passed: 41, total: 41 },
    },
  }));
}

export function verifyLirParity(): Promise<ParityResult> {
  return call("verify_lir_parity", {}, () => ({
    groups: [
      { id: "hello", languages: ["en", "ro", "de", "ja", "es", "ru", "fr", "ar", "zh"], status: "pass" },
      { id: "fibonacci", languages: ["en", "ro", "de", "ja", "es", "ru", "ar", "zh"], status: "pass" },
    ],
    totalGroups: 2,
    totalVariants: 17,
    identicalGroups: 2,
  }));
}

export function verifySemanticParity(): Promise<ParityResult> {
  return call("verify_semantic_parity", {}, () => ({
    groups: [],
    totalGroups: 0,
    totalVariants: 0,
    identicalGroups: 0,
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

export function explainTopic(
  topic: string,
  level: string,
  source: string,
  diagnostics: string[],
): Promise<ExplanationResult> {
  return call("explain", { topic, level, source, diagnostics }, () => ({
    topic,
    body: "LLM explanations are only available in the desktop shell.",
    level: level as ExplanationResult["level"],
    citations: ["docs/proof.md"],
    provider: "unavailable",
  }));
}

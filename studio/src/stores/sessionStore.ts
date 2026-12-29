// src/stores/sessionStore.ts
// Session state shared by both modes: switching Playground <-> Verify must
// never reset it. Verification caches and the run history are persisted
// locally (SQLite in the desktop shell, localStorage in the browser preview).
import { create } from "zustand";
import {
  keywordCollisions,
  listPacks,
  locCheck,
  locDumpAst,
  locEmitLir,
  locRun,
  lotestRun,
  toolchainStatus,
  verifyBackendEquivalence,
  verifyLirParity,
  verifySemanticParity,
  explainTopic,
  isTauri,
} from "@/lib/tauri";
import type {
  BackendEquivalenceResult,
  Collision,
  ExplanationResult,
  LocCheckResult,
  LocRunResult,
  PackInfo,
  ParityResult,
  TestStatusResult,
  ToolchainStatus,
} from "@/lib/types";
import { DEFAULT_FIXTURE } from "@/fixtures";
import {
  appendHistory,
  clearHistory as clearHistoryDb,
  readHistory,
  readJson,
  writeJson,
  type HistoryEntry,
} from "@/lib/db";
import { useModeStore } from "./modeStore";
import { usePreferencesStore } from "./preferencesStore";

const CACHE_KEYS = {
  parity: "cache.parity",
  semantic: "cache.semantic",
  tests: "cache.tests",
  backend: "cache.backend",
} as const;

interface SessionState {
  source: string;
  language: string;
  busy: boolean;
  lastError?: string;
  lastCheck?: LocCheckResult;
  lastRun?: LocRunResult;
  lastAST?: unknown;
  lastLIR?: string;
  parityCache?: ParityResult;
  semanticCache?: ParityResult;
  testCache?: TestStatusResult;
  backendCache?: BackendEquivalenceResult;
  packsCache?: PackInfo[];
  collisionsCache?: Collision[];
  toolchain?: ToolchainStatus;
  explainCache?: ExplanationResult;
  history: HistoryEntry[];
  setSource: (source: string) => void;
  setLanguage: (language: string) => void;
  clearError: () => void;
  runCheck: () => Promise<void>;
  run: () => Promise<void>;
  dumpAST: () => Promise<void>;
  emitLIR: () => Promise<void>;
  loadParity: () => Promise<void>;
  loadSemanticParity: () => Promise<void>;
  loadTests: () => Promise<void>;
  loadBackendEquivalence: () => Promise<void>;
  loadPacks: () => Promise<void>;
  loadToolchain: () => Promise<void>;
  explain: (topic: string) => Promise<void>;
  hydrateCaches: () => Promise<void>;
  loadHistory: () => Promise<void>;
  clearHistory: () => Promise<void>;
  restoreHistory: (id: number) => void;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const useSessionStore = create<SessionState>((set, get) => {
  const load = async <T>(run: () => Promise<T>, apply: (value: T) => void) => {
    set({ busy: true, lastError: undefined });
    try {
      apply(await run());
    } catch (error) {
      set({ lastError: errorMessage(error) });
    } finally {
      set({ busy: false });
    }
  };

  const persist = (key: string, value: unknown) => {
    void writeJson(key, value).catch((error: unknown) =>
      console.error(`cannot persist ${key}`, error),
    );
  };

  const recordHistory = (action: string, summary: string) => {
    const { source, language } = get();
    void appendHistory({
      action,
      language,
      mode: useModeStore.getState().mode,
      source,
      summary,
    })
      .then(() => get().loadHistory())
      .catch((error: unknown) => console.error("cannot record history", error));
  };

  return {
    source: DEFAULT_FIXTURE.source,
    language: DEFAULT_FIXTURE.language,
    busy: false,
    history: [],
    setSource: (source) => set({ source }),
    setLanguage: (language) => set({ language }),
    clearError: () => set({ lastError: undefined }),
    runCheck: () =>
      load(
        () => {
          const { source, language } = get();
          return locCheck(source, language);
        },
        (lastCheck) => {
          set({ lastCheck });
          recordHistory(
            "check",
            lastCheck.ok ? "ok" : `${lastCheck.diagnostics.length} diagnostic(s)`,
          );
        },
      ),
    run: () =>
      load(
        () => {
          const { source, language } = get();
          return locRun(source, language);
        },
        (lastRun) => {
          set({ lastRun });
          recordHistory("run", `exit ${lastRun.exitCode}`);
        },
      ),
    dumpAST: () =>
      load(
        () => {
          const { source, language } = get();
          return locDumpAst(source, language);
        },
        (ast) => {
          set({ lastAST: ast.canonical });
          recordHistory("dump_ast", "AST");
        },
      ),
    emitLIR: () =>
      load(
        () => {
          const { source, language } = get();
          return locEmitLir(source, language);
        },
        (lastLIR) => {
          set({ lastLIR });
          recordHistory("emit_lir", `${lastLIR.split("\n").length} lines`);
        },
      ),
    loadParity: () =>
      load(verifyLirParity, (parityCache) => {
        set({ parityCache });
        persist(CACHE_KEYS.parity, parityCache);
      }),
    loadSemanticParity: () =>
      load(verifySemanticParity, (semanticCache) => {
        set({ semanticCache });
        persist(CACHE_KEYS.semantic, semanticCache);
      }),
    loadTests: () =>
      load(lotestRun, (testCache) => {
        set({ testCache });
        persist(CACHE_KEYS.tests, testCache);
      }),
    loadBackendEquivalence: () =>
      load(verifyBackendEquivalence, (backendCache) => {
        set({ backendCache });
        persist(CACHE_KEYS.backend, backendCache);
      }),
    loadPacks: () =>
      load(
        () => Promise.all([listPacks(), keywordCollisions()]),
        ([packsCache, collisionsCache]) => set({ packsCache, collisionsCache }),
      ),
    loadToolchain: () => load(toolchainStatus, (toolchain) => set({ toolchain })),
    explain: async (topic) => {
      const preferences = usePreferencesStore.getState();
      if (!preferences.llmEnabled || !isTauri()) {
        // The deterministic explanation in the router stays in charge.
        set({ explainCache: undefined });
        return;
      }
      set({ busy: true, lastError: undefined });
      try {
        const { source, lastCheck } = get();
        const diagnostics = (lastCheck?.diagnostics ?? []).map(
          (d) => `${d.file}:${d.line}:${d.column} ${d.severity}: ${d.message}`,
        );
        const explainCache = await explainTopic(
          topic,
          preferences.explanationLevel,
          source,
          diagnostics,
        );
        set({ explainCache });
      } catch (error) {
        set({ explainCache: undefined, lastError: errorMessage(error) });
      } finally {
        set({ busy: false });
      }
    },
    hydrateCaches: async () => {
      try {
        const [parityCache, semanticCache, testCache, backendCache] = await Promise.all([
          readJson<ParityResult>(CACHE_KEYS.parity),
          readJson<ParityResult>(CACHE_KEYS.semantic),
          readJson<TestStatusResult>(CACHE_KEYS.tests),
          readJson<BackendEquivalenceResult>(CACHE_KEYS.backend),
        ]);
        const patch: Partial<SessionState> = {};
        if (parityCache) patch.parityCache = parityCache;
        if (semanticCache) patch.semanticCache = semanticCache;
        if (testCache) patch.testCache = testCache;
        if (backendCache) patch.backendCache = backendCache;
        set(patch);
      } catch (error) {
        set({ lastError: errorMessage(error) });
      }
    },
    loadHistory: async () => {
      try {
        set({ history: await readHistory() });
      } catch (error) {
        set({ lastError: errorMessage(error) });
      }
    },
    clearHistory: async () => {
      try {
        await clearHistoryDb();
        set({ history: [] });
      } catch (error) {
        set({ lastError: errorMessage(error) });
      }
    },
    restoreHistory: (id) => {
      const entry = get().history.find((item) => item.id === id);
      if (entry) {
        set({ source: entry.source, language: entry.language });
      }
    },
  };
});

// src/stores/sessionStore.ts
// Session state shared by both modes: switching Playground <-> Verify must
// never reset it.
import { create } from "zustand";
import {
  keywordCollisions,
  listPacks,
  locCheck,
  locDumpAst,
  locRun,
  lotestRun,
  verifyBackendEquivalence,
  verifyLirParity,
} from "@/lib/tauri";
import type {
  BackendEquivalenceResult,
  Collision,
  LocCheckResult,
  LocRunResult,
  PackInfo,
  ParityResult,
  TestStatusResult,
} from "@/lib/types";

const SAMPLE_SOURCE = `#lingua: EN
function fib(n: int32) returns int32:
    if n <= 1 then:
        return n
    return fib(n - 1) + fib(n - 2)

function main() returns Unit:
    print(fib(10))
    return ()
`;

interface SessionState {
  source: string;
  language: string;
  busy: boolean;
  lastCheck?: LocCheckResult;
  lastRun?: LocRunResult;
  lastAST?: unknown;
  parityCache?: ParityResult;
  testCache?: TestStatusResult;
  backendCache?: BackendEquivalenceResult;
  packsCache?: PackInfo[];
  collisionsCache?: Collision[];
  setSource: (source: string) => void;
  setLanguage: (language: string) => void;
  runCheck: () => Promise<void>;
  run: () => Promise<void>;
  dumpAST: () => Promise<void>;
  loadParity: () => Promise<void>;
  loadTests: () => Promise<void>;
  loadBackendEquivalence: () => Promise<void>;
  loadPacks: () => Promise<void>;
}

export const useSessionStore = create<SessionState>((set, get) => ({
  source: SAMPLE_SOURCE,
  language: "en",
  busy: false,
  setSource: (source) => set({ source }),
  setLanguage: (language) => set({ language }),
  runCheck: async () => {
    set({ busy: true });
    const { source, language } = get();
    const lastCheck = await locCheck(source, language);
    set({ lastCheck, busy: false });
  },
  run: async () => {
    set({ busy: true });
    const { source, language } = get();
    const lastRun = await locRun(source, language);
    set({ lastRun, busy: false });
  },
  dumpAST: async () => {
    set({ busy: true });
    const { source, language } = get();
    const ast = await locDumpAst(source, language);
    set({ lastAST: ast.canonical, busy: false });
  },
  loadParity: async () => {
    const parityCache = await verifyLirParity();
    set({ parityCache });
  },
  loadTests: async () => {
    const testCache = await lotestRun();
    set({ testCache });
  },
  loadBackendEquivalence: async () => {
    const backendCache = await verifyBackendEquivalence();
    set({ backendCache });
  },
  loadPacks: async () => {
    const packsCache = await listPacks();
    const collisionsCache = await keywordCollisions();
    set({ packsCache, collisionsCache });
  },
}));

// src/modes/snapshot.ts
// Read-only view of the session store for the GenUI router. Both modes use
// the same snapshot so switching Playground <-> Verify keeps one source of truth.
import type { SessionSnapshot } from "@/genui/router";
import { usePreferencesStore } from "@/stores/preferencesStore";
import { useSessionStore } from "@/stores/sessionStore";

export function sessionSnapshot(): SessionSnapshot {
  const s = useSessionStore.getState();
  return {
    source: s.source,
    language: s.language,
    uiLanguage: usePreferencesStore.getState().uiLanguage,
    explanationLevel: usePreferencesStore.getState().explanationLevel,
    lastCheck: s.lastCheck,
    lastRun: s.lastRun,
    lastAST: s.lastAST,
    lastLIR: s.lastLIR,
    parityCache: s.parityCache,
    semanticCache: s.semanticCache,
    testCache: s.testCache,
    backendCache: s.backendCache,
    explainCache: s.explainCache,
    history: s.history,
  };
}

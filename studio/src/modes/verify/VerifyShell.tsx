// src/modes/verify/VerifyShell.tsx
// The Verify mode is strictly deterministic: it never imports or calls the
// LLM path. All numbers come from loc/lotest/verify scripts.
import { useCallback, useEffect, useState } from "react";
import { useSessionStore } from "@/stores/sessionStore";
import { composeScreen } from "@/genui/composer";
import { routeIntent, type SessionSnapshot } from "@/genui/router";
import { ScreenSlots } from "@/genui/ScreenSlots";
import type { ScreenSpec, UserAction } from "@/genui/schema";
import { verifyLayout } from "./layout";

function snapshot(): SessionSnapshot {
  const s = useSessionStore.getState();
  return {
    source: s.source,
    language: s.language,
    lastCheck: s.lastCheck,
    lastRun: s.lastRun,
    lastAST: s.lastAST,
    parityCache: s.parityCache,
    testCache: s.testCache,
    backendCache: s.backendCache,
  };
}

const buttonClass =
  "rounded border border-slate-700 px-3 py-1 text-sm text-slate-200 hover:border-slate-500 disabled:opacity-40";

export function VerifyShell() {
  const [spec, setSpec] = useState<ScreenSpec>({ mode: "verify", components: [] });

  const act = useCallback(
    async (action: UserAction, sideEffect?: () => Promise<void>) => {
      if (sideEffect) {
        await sideEffect();
      }
      setSpec(await routeIntent("verify", action, snapshot()));
    },
    [],
  );

  const loadParity = useSessionStore((s) => s.loadParity);
  const loadTests = useSessionStore((s) => s.loadTests);
  const loadBackend = useSessionStore((s) => s.loadBackendEquivalence);
  const loadPacks = useSessionStore((s) => s.loadPacks);
  const tests = useSessionStore((s) => s.testCache);
  const parity = useSessionStore((s) => s.parityCache);
  const backend = useSessionStore((s) => s.backendCache);
  const packs = useSessionStore((s) => s.packsCache);
  const collisions = useSessionStore((s) => s.collisionsCache);
  const loadedParity = parity !== undefined;
  const loadedTests = tests !== undefined;
  const loadedBackend = backend !== undefined;

  useEffect(() => {
    void loadPacks();
  }, [loadPacks]);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-slate-800 px-4 py-2">
        <span className="mr-2 text-xs uppercase tracking-wide text-slate-500">Verify</span>
        <button className={buttonClass} onClick={() => act({ kind: "check_parity" }, loadParity)}>
          LIR parity
        </button>
        <button className={buttonClass} onClick={() => act({ kind: "run_tests" }, loadTests)}>
          Test suite
        </button>
        <button className={buttonClass} onClick={() => act({ kind: "backend_equivalence" }, loadBackend)}>
          Backend equivalence
        </button>
      </div>
      <ScreenSlots slots={composeScreen(spec)} layout={verifyLayout} />
      <div className="border-t border-slate-800 px-4 py-2 text-xs text-slate-500">
        parity {loadedParity ? "loaded" : "not loaded"} · tests{" "}
        {loadedTests ? "loaded" : "not loaded"} · backend{" "}
        {loadedBackend ? "loaded" : "not loaded"} · packs {packs?.length ?? 0} · collisions{" "}
        {collisions?.length ?? 0}
      </div>
    </div>
  );
}

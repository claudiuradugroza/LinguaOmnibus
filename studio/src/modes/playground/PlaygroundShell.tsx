// src/modes/playground/PlaygroundShell.tsx
import { useCallback, useState } from "react";
import { useSessionStore } from "@/stores/sessionStore";
import { composeScreen } from "@/genui/composer";
import { defaultLayoutFor, routeIntent, type SessionSnapshot } from "@/genui/router";
import { ScreenSlots } from "@/genui/ScreenSlots";
import type { ScreenSpec, UserAction } from "@/genui/schema";
import { playgroundLayout } from "./layout";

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

export function PlaygroundShell() {
  const [spec, setSpec] = useState<ScreenSpec>(() =>
    defaultLayoutFor("playground", snapshot()),
  );

  const act = useCallback(
    async (action: UserAction, sideEffect?: () => Promise<void>) => {
      if (sideEffect) {
        await sideEffect();
      }
      setSpec(await routeIntent("playground", action, snapshot()));
    },
    [],
  );

  const setSource = useSessionStore((s) => s.setSource);
  const busy = useSessionStore((s) => s.busy);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-slate-800 px-4 py-2">
        <span className="mr-2 text-xs uppercase tracking-wide text-slate-500">Playground</span>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "check" }, useSessionStore.getState().runCheck)}>
          Check
        </button>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "run" }, useSessionStore.getState().run)}>
          Run
        </button>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "dump_ast" }, useSessionStore.getState().dumpAST)}>
          AST
        </button>
        <button className={buttonClass} onClick={() => act({ kind: "explain", topic: "closures" })}>
          Explain
        </button>
        {busy ? <span className="text-xs text-amber-400">working…</span> : null}
      </div>
      <ScreenSlots
        slots={composeScreen(spec, { CodeEditor: { onChange: setSource } })}
        layout={playgroundLayout}
      />
    </div>
  );
}

// src/modes/verify/VerifyShell.tsx
// The Verify mode is strictly deterministic: it never imports or calls the
// LLM path. All numbers come from loc/lotest/verify scripts.
import { useCallback, useEffect, useState } from "react";
import { useSessionStore } from "@/stores/sessionStore";
import { composeScreen } from "@/genui/composer";
import { defaultLayoutFor, routeIntent } from "@/genui/router";
import { ScreenSlots } from "@/genui/ScreenSlots";
import type { ScreenSpec, UserAction } from "@/genui/schema";
import { sessionSnapshot } from "@/modes/snapshot";
import { useT } from "@/lib/i18n";
import { verifyLayout } from "./layout";

const buttonClass =
  "rounded border border-slate-700 px-3 py-1 text-sm text-slate-200 hover:border-slate-500 disabled:opacity-40";

function availability(ok: boolean | undefined, label: string) {
  const color =
    ok === undefined ? "text-slate-500" : ok ? "text-emerald-400" : "text-rose-400";
  return (
    <span>
      <span className={color}>●</span> {label}
    </span>
  );
}

export function VerifyShell() {
  const t = useT();
  const [spec, setSpec] = useState<ScreenSpec>(() =>
    defaultLayoutFor("verify", sessionSnapshot()),
  );
  const [ready, setReady] = useState(false);

  const hydrateCaches = useSessionStore((s) => s.hydrateCaches);

  useEffect(() => {
    let cancelled = false;
    void hydrateCaches().finally(() => {
      if (!cancelled) {
        setSpec(defaultLayoutFor("verify", sessionSnapshot()));
        setReady(true);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [hydrateCaches]);

  const act = useCallback(
    async (action: UserAction, sideEffect?: () => Promise<void>) => {
      if (sideEffect) {
        await sideEffect();
      }
      setSpec(await routeIntent("verify", action, sessionSnapshot()));
    },
    [],
  );

  const loadParity = useSessionStore((s) => s.loadParity);
  const loadSemantic = useSessionStore((s) => s.loadSemanticParity);
  const loadTests = useSessionStore((s) => s.loadTests);
  const loadBackend = useSessionStore((s) => s.loadBackendEquivalence);
  const loadPacks = useSessionStore((s) => s.loadPacks);
  const loadToolchain = useSessionStore((s) => s.loadToolchain);
  const busy = useSessionStore((s) => s.busy);
  const tests = useSessionStore((s) => s.testCache);
  const parity = useSessionStore((s) => s.parityCache);
  const semantic = useSessionStore((s) => s.semanticCache);
  const backend = useSessionStore((s) => s.backendCache);
  const packs = useSessionStore((s) => s.packsCache);
  const collisions = useSessionStore((s) => s.collisionsCache);
  const toolchain = useSessionStore((s) => s.toolchain);
  const loadedParity = parity !== undefined;
  const loadedSemantic = semantic !== undefined;
  const loadedTests = tests !== undefined;
  const loadedBackend = backend !== undefined;
  const stateLabel = (loaded: boolean) =>
    loaded ? t("common.loaded") : t("common.notLoaded");

  useEffect(() => {
    if (packs === undefined) {
      void loadPacks();
    }
    if (toolchain === undefined) {
      void loadToolchain();
    }
  }, [loadPacks, loadToolchain, packs, toolchain]);

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-slate-800 px-4 py-2">
        <span className="mr-2 text-xs uppercase tracking-wide text-slate-500">
          {t("verify.title")}
        </span>
        <button
          className={buttonClass}
          disabled={busy}
          onClick={() => act({ kind: "check_parity" }, loadParity)}
        >
          {t("verify.lirParity")}
        </button>
        <button
          className={buttonClass}
          disabled={busy}
          onClick={() => act({ kind: "check_semantic_parity" }, loadSemantic)}
        >
          {t("verify.semanticParity")}
        </button>
        <button
          className={buttonClass}
          disabled={busy}
          onClick={() => act({ kind: "run_tests" }, loadTests)}
        >
          {t("verify.testSuite")}
        </button>
        <button
          className={buttonClass}
          disabled={busy}
          onClick={() => act({ kind: "backend_equivalence" }, loadBackend)}
        >
          {t("verify.backendEquivalence")}
        </button>
        {busy ? <span className="text-xs text-amber-400">{t("common.working")}</span> : null}
      </div>
      {ready ? (
        <ScreenSlots
          slots={composeScreen(spec, {
            ParityMatrix: {
              onSelectGroup: (id: string) => act({ kind: "select", rowId: id }),
            },
          })}
          layout={verifyLayout}
        />
      ) : (
        <div className="p-4 text-sm text-slate-500">{t("common.loading")}</div>
      )}
      <div className="flex flex-wrap items-center gap-x-4 border-t border-slate-800 px-4 py-2 text-xs text-slate-500">
        <span>
          {t("verify.lirParity")} {stateLabel(loadedParity)}
        </span>
        <span>
          {t("verify.semantic")} {stateLabel(loadedSemantic)}
        </span>
        <span>
          {t("verify.tests")} {stateLabel(loadedTests)}
        </span>
        <span>
          {t("verify.backend")} {stateLabel(loadedBackend)}
        </span>
        <span>
          {t("verify.packs")} {packs?.length ?? 0}
        </span>
        <span>
          {t("verify.collisions")} {collisions?.length ?? 0}
        </span>
        <span className="ml-auto flex items-center gap-3">
          {availability(toolchain?.locAvailable, t("tool.loc"))}
          {availability(toolchain?.lotestAvailable, t("tool.lotest"))}
          {availability(toolchain?.pythonAvailable, t("tool.python"))}
        </span>
      </div>
    </div>
  );
}

// src/modes/playground/PlaygroundShell.tsx
import { useCallback, useEffect, useState } from "react";
import { useSessionStore } from "@/stores/sessionStore";
import { usePreferencesStore, type ExplanationLevel } from "@/stores/preferencesStore";
import { composeScreen } from "@/genui/composer";
import { defaultLayoutFor, routeIntent } from "@/genui/router";
import { ScreenSlots } from "@/genui/ScreenSlots";
import type { ScreenSpec, UserAction } from "@/genui/schema";
import { sessionSnapshot } from "@/modes/snapshot";
import { FIXTURES } from "@/fixtures";
import { useT } from "@/lib/i18n";
import { playgroundLayout } from "./layout";

const buttonClass =
  "rounded border border-slate-700 px-3 py-1 text-sm text-slate-200 hover:border-slate-500 disabled:opacity-40";

export function PlaygroundShell() {
  const t = useT();
  const [spec, setSpec] = useState<ScreenSpec>(() =>
    defaultLayoutFor("playground", sessionSnapshot()),
  );

  const act = useCallback(
    async (action: UserAction, sideEffect?: () => Promise<void>) => {
      if (sideEffect) {
        await sideEffect();
      }
      setSpec(await routeIntent("playground", action, sessionSnapshot()));
    },
    [],
  );

  const setSource = useSessionStore((s) => s.setSource);
  const source = useSessionStore((s) => s.source);
  const setLanguage = useSessionStore((s) => s.setLanguage);
  const language = useSessionStore((s) => s.language);
  const busy = useSessionStore((s) => s.busy);
  const history = useSessionStore((s) => s.history);
  const loadHistory = useSessionStore((s) => s.loadHistory);
  const restoreHistory = useSessionStore((s) => s.restoreHistory);
  const clearHistory = useSessionStore((s) => s.clearHistory);
  const explanationLevel = usePreferencesStore((s) => s.explanationLevel);
  const setExplanationLevel = usePreferencesStore((s) => s.setExplanationLevel);
  const llmEnabled = usePreferencesStore((s) => s.llmEnabled);
  const setLlmEnabled = usePreferencesStore((s) => s.setLlmEnabled);
  const [fixtureId, setFixtureId] = useState("");

  useEffect(() => {
    void loadHistory();
  }, [loadHistory]);

  const loadFixture = (id: string) => {
    setFixtureId(id);
    const fixture = FIXTURES.find((f) => f.id === id);
    if (fixture) {
      setSource(fixture.source);
      setLanguage(fixture.language);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-slate-800 px-4 py-2">
        <span className="mr-2 text-xs uppercase tracking-wide text-slate-500">{t("playground.title")}</span>
        <select
          className="rounded border border-slate-700 bg-slate-900 px-2 py-1 text-sm text-slate-200"
          value={fixtureId}
          onChange={(e) => loadFixture(e.target.value)}
          aria-label={t("playground.loadExample")}
        >
          <option value="" disabled>
            {t("playground.loadExample")}
          </option>
          {FIXTURES.map((fixture) => (
            <option key={fixture.id} value={fixture.id}>
              {fixture.label}
            </option>
          ))}
        </select>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "check" }, useSessionStore.getState().runCheck)}>
          {t("playground.check")}
        </button>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "run" }, useSessionStore.getState().run)}>
          {t("playground.run")}
        </button>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "dump_ast" }, useSessionStore.getState().dumpAST)}>
          {t("playground.ast")}
        </button>
        <button className={buttonClass} disabled={busy} onClick={() => act({ kind: "emit_lir" }, useSessionStore.getState().emitLIR)}>
          {t("playground.lir")}
        </button>
        <button className={buttonClass} onClick={() => act({ kind: "explain", topic: "closures" }, () => useSessionStore.getState().explain("closures"))}>
          {t("playground.explain")}
        </button>
        {busy ? <span className="text-xs text-amber-400">{t("common.working")}</span> : null}
        <label className="ml-auto flex items-center gap-1 text-xs text-slate-500">
          {t("playground.explanationLevel")}
          <select
            className="rounded border border-slate-700 bg-slate-900 px-1 py-0.5 text-xs text-slate-200"
            value={explanationLevel}
            onChange={(e) => setExplanationLevel(e.target.value as ExplanationLevel)}
          >
            <option value="beginner">{t("level.beginner")}</option>
            <option value="intermediate">{t("level.intermediate")}</option>
            <option value="advanced">{t("level.advanced")}</option>
          </select>
        </label>
        <label className="flex items-center gap-1 text-xs text-slate-500">
          <input
            type="checkbox"
            checked={llmEnabled}
            onChange={(e) => setLlmEnabled(e.target.checked)}
          />
          {t("playground.llm")}
        </label>
      </div>
      <ScreenSlots
        slots={composeScreen(spec, {
          // The spec carries the source as of the last routed action; bind the
          // live store value so typing in the editor is reflected immediately.
          CodeEditor: { source, language, onChange: setSource },
          HistoryList: {
            entries: history.map(({ id, action, language, createdAt, summary }) => ({
              id,
              action,
              language,
              createdAt,
              summary,
            })),
            onRestore: restoreHistory,
            onClear: () => {
              void clearHistory();
            },
          },
        })}
        layout={playgroundLayout}
      />
    </div>
  );
}

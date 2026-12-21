// src/app/App.tsx
import { useEffect } from "react";
import { useModeStore } from "@/stores/modeStore";
import { usePreferencesStore } from "@/stores/preferencesStore";
import { useSessionStore } from "@/stores/sessionStore";
import { isTauri } from "@/lib/tauri";
import { UI_LANGUAGES, useT } from "@/lib/i18n";
import { PlaygroundShell } from "@/modes/playground/PlaygroundShell";
import { VerifyShell } from "@/modes/verify/VerifyShell";
import { ModeSwitch } from "./ModeSwitch";

export function App() {
  const t = useT();
  const mode = useModeStore((s) => s.mode);
  const setMode = useModeStore((s) => s.setMode);
  const lastError = useSessionStore((s) => s.lastError);
  const clearError = useSessionStore((s) => s.clearError);
  const uiLanguage = usePreferencesStore((s) => s.uiLanguage);
  const setUiLanguage = usePreferencesStore((s) => s.setUiLanguage);
  const hydratePreferences = usePreferencesStore((s) => s.hydrate);
  const preview = !isTauri();

  useEffect(() => {
    void hydratePreferences();
  }, [hydratePreferences]);

  useEffect(() => {
    document.documentElement.lang = uiLanguage;
  }, [uiLanguage]);

  return (
    <div className="flex h-screen flex-col">
      <header className="flex items-center justify-between border-b border-slate-800 px-4 py-2">
        <div className="flex items-baseline gap-3">
          <span className="font-semibold text-slate-100">Lingua Omnibus Studio</span>
          <span className="text-xs text-slate-500">{t("app.subtitle")}</span>
          {preview ? (
            <span className="rounded bg-amber-950/60 px-1.5 py-0.5 text-xs text-amber-300">
              {t("app.preview")}
            </span>
          ) : null}
        </div>
        <div className="flex items-center gap-3">
          <label className="flex items-center gap-1 text-xs text-slate-500">
            {t("app.uiLanguage")}
            <select
              className="rounded border border-slate-700 bg-slate-900 px-1 py-0.5 text-xs text-slate-200"
              value={uiLanguage}
              onChange={(e) => setUiLanguage(e.target.value)}
            >
              {UI_LANGUAGES.map((language) => (
                <option key={language.code} value={language.code}>
                  {language.name}
                </option>
              ))}
            </select>
          </label>
          <ModeSwitch value={mode} onChange={setMode} />
        </div>
      </header>
      {lastError ? (
        <div
          role="alert"
          className="flex items-center justify-between gap-4 border-b border-rose-900 bg-rose-950/40 px-4 py-1 text-xs text-rose-300"
        >
          <span className="min-w-0 truncate">{lastError}</span>
          <button className="shrink-0 rounded px-2 py-0.5 hover:bg-rose-900/50" onClick={clearError}>
            {t("app.dismiss")}
          </button>
        </div>
      ) : null}
      <main className="min-h-0 flex-1 overflow-hidden">
        {mode === "playground" ? <PlaygroundShell /> : <VerifyShell />}
      </main>
    </div>
  );
}

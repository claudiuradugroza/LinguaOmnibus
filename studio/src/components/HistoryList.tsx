// src/components/HistoryList.tsx
import { localeFor, useT, useUiLanguage } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

const ACTION_KEYS = {
  check: "history.action.check",
  run: "history.action.run",
  dump_ast: "history.action.dump_ast",
  emit_lir: "history.action.emit_lir",
} as const;

export function HistoryList({
  entries,
  onRestore,
  onClear,
}: ComponentProps<"HistoryList"> & {
  onRestore?: (id: number) => void;
  onClear?: () => void;
}) {
  const t = useT();
  const uiLanguage = useUiLanguage();
  const actionLabel = (action: string) =>
    ACTION_KEYS[action as keyof typeof ACTION_KEYS]
      ? t(ACTION_KEYS[action as keyof typeof ACTION_KEYS])
      : action;

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between text-xs uppercase tracking-wide text-slate-400">
        <span>{t("history.title")}</span>
        {entries.length > 0 && onClear ? (
          <button
            className="rounded border border-slate-700 px-2 py-0.5 text-xs text-slate-300 hover:border-slate-500"
            onClick={onClear}
          >
            {t("history.clear")}
          </button>
        ) : null}
      </div>
      {entries.length === 0 ? (
        <p className="text-sm text-slate-500">{t("history.empty")}</p>
      ) : (
        <ul className="flex max-h-64 flex-col gap-1 overflow-auto">
          {entries.map((entry) => (
            <li key={entry.id}>
              <button
                className="w-full rounded border border-slate-800 px-2 py-1 text-left text-xs text-slate-300 hover:border-slate-600"
                onClick={() => onRestore?.(entry.id)}
              >
                <span className="font-mono text-slate-200">{actionLabel(entry.action)}</span>{" "}
                · {entry.language}
                {entry.summary ? ` · ${entry.summary}` : ""}
                <span className="block text-slate-500">
                  {new Date(entry.createdAt).toLocaleString(localeFor(uiLanguage))}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

// src/components/CodeEditor.tsx
import { useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

// Right-to-left language packs (see langpacks/*/keywords.json "direction").
const RTL_LANGUAGES = new Set(["ar", "he"]);

export function CodeEditor({
  language,
  source,
  readOnly = false,
  highlightLines = [],
  onChange,
}: ComponentProps<"CodeEditor"> & { onChange?: (value: string) => void }) {
  const t = useT();
  return (
    <div className="flex h-full flex-col gap-2">
      <div className="flex items-center justify-between text-xs text-slate-400">
        <span className="uppercase tracking-wide">
          {t("editor.title")} · {language}
        </span>
        {readOnly ? <span>{t("common.readOnly")}</span> : null}
      </div>
      <textarea
        className="h-full min-h-[24rem] w-full resize-none rounded-md border border-slate-800 bg-slate-900 p-3 font-mono text-sm leading-6 text-slate-100 outline-none focus:border-slate-600"
        spellCheck={false}
        readOnly={readOnly}
        lang={language}
        dir={RTL_LANGUAGES.has(language) ? "rtl" : "ltr"}
        value={source}
        onChange={(e) => onChange?.(e.target.value)}
      />
      {highlightLines.length > 0 ? (
        <div className="text-xs text-amber-400">
          {t("common.highlightedLines", { lines: highlightLines.join(", ") })}
        </div>
      ) : null}
    </div>
  );
}

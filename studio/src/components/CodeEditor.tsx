// src/components/CodeEditor.tsx
import type { ComponentProps } from "./registry-types";

export function CodeEditor({
  language,
  source,
  readOnly = false,
  highlightLines = [],
  onChange,
}: ComponentProps<"CodeEditor"> & { onChange?: (value: string) => void }) {
  return (
    <div className="flex h-full flex-col gap-2">
      <div className="flex items-center justify-between text-xs text-slate-400">
        <span className="uppercase tracking-wide">Editor · {language}</span>
        {readOnly ? <span>read-only</span> : null}
      </div>
      <textarea
        className="h-full min-h-[24rem] w-full resize-none rounded-md border border-slate-800 bg-slate-900 p-3 font-mono text-sm leading-6 text-slate-100 outline-none focus:border-slate-600"
        spellCheck={false}
        readOnly={readOnly}
        value={source}
        onChange={(e) => onChange?.(e.target.value)}
      />
      {highlightLines.length > 0 ? (
        <div className="text-xs text-amber-400">
          highlighted lines: {highlightLines.join(", ")}
        </div>
      ) : null}
    </div>
  );
}

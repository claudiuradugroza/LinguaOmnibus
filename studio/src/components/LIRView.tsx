// src/components/LIRView.tsx
import { useState } from "react";
import { useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

export function LIRView({ lir, language, collapsed = true }: ComponentProps<"LIRView">) {
  const t = useT();
  const [open, setOpen] = useState(!collapsed);
  const lines = lir.split("\n").length;
  return (
    <div className="flex flex-col gap-2">
      <button
        className="self-start rounded border border-slate-700 px-2 py-1 text-xs text-slate-300 hover:border-slate-500"
        onClick={() => setOpen((v) => !v)}
      >
        {open ? `▾ ${t("common.collapse")}` : `▸ ${t("common.expand")}`} {t("lir.title")} · {language} ·{" "}
        {t("common.lines", { count: lines })}
      </button>
      {open ? (
        <pre className="max-h-96 overflow-auto rounded-md bg-slate-900 p-3 font-mono text-xs text-slate-200">
          {lir}
        </pre>
      ) : null}
    </div>
  );
}

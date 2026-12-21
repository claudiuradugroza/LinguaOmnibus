// src/components/ASTView.tsx
import { useState } from "react";
import { useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

export function ASTView({
  canonical,
  language,
  collapsed = true,
}: ComponentProps<"ASTView">) {
  const t = useT();
  const [open, setOpen] = useState(!collapsed);
  const json = JSON.stringify(canonical, null, 2);
  return (
    <div className="flex flex-col gap-2">
      <button
        className="self-start rounded border border-slate-700 px-2 py-1 text-xs text-slate-300 hover:border-slate-500"
        onClick={() => setOpen((v) => !v)}
      >
        {open ? `▾ ${t("common.collapse")}` : `▸ ${t("common.expand")}`} {t("ast.title")} · {language}
      </button>
      {open ? (
        <pre className="max-h-96 overflow-auto rounded-md bg-slate-900 p-3 font-mono text-xs text-slate-200">
          {json}
        </pre>
      ) : null}
    </div>
  );
}

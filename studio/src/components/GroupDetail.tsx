// src/components/GroupDetail.tsx
import { STATUS_KEYS, useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

const statusColor = {
  pass: "text-emerald-400",
  fail: "text-rose-400",
  skip: "text-slate-500",
} as const;

export function GroupDetail({ id, languages, status }: ComponentProps<"GroupDetail">) {
  const t = useT();
  return (
    <div className="rounded-md border border-slate-800 bg-slate-900/60 p-3 text-sm">
      <div className="flex items-baseline justify-between">
        <span className="font-mono text-slate-100">{id}</span>
        <span className={`text-xs uppercase ${statusColor[status]}`}>
          {t(STATUS_KEYS[status])}
        </span>
      </div>
      <div className="mt-1 text-xs text-slate-400">
        {t("groupDetail.variants", {
          count: languages.length,
          languages: languages.join(", "),
        })}
      </div>
    </div>
  );
}

// src/components/ExplanationCard.tsx
import { LEVEL_KEYS, useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

const levelColor = {
  beginner: "text-emerald-400",
  intermediate: "text-amber-400",
  advanced: "text-rose-400",
} as const;

export function ExplanationCard({
  topic,
  body,
  level,
  citations,
  provider,
}: ComponentProps<"ExplanationCard">) {
  const t = useT();
  return (
    <div className="flex flex-col gap-2 rounded-md border border-slate-800 bg-slate-900/60 p-4">
      <div className="flex items-center justify-between">
        <span className="font-medium text-slate-100">{topic}</span>
        <span className={`text-xs uppercase ${levelColor[level]}`}>{t(LEVEL_KEYS[level])}</span>
      </div>
      <p className="whitespace-pre-wrap text-sm text-slate-300">{body}</p>
      {(citations && citations.length > 0) || provider ? (
        <div className="text-xs text-slate-500">
          {citations && citations.length > 0 ? (
            <>
              {t("common.sources")} {citations.join(", ")}
            </>
          ) : null}
          {provider ? <span className="ml-2 text-slate-600">{provider}</span> : null}
        </div>
      ) : null}
    </div>
  );
}

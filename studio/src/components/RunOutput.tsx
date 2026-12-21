// src/components/RunOutput.tsx
import { useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

export function RunOutput({
  stdout,
  stderr,
  exitCode,
  durationMs,
}: ComponentProps<"RunOutput">) {
  const t = useT();
  const ok = exitCode === 0;
  return (
    <div className="flex h-full flex-col gap-2">
      <div className="flex items-center gap-3 text-xs text-slate-400">
        <span className="uppercase tracking-wide">{t("run.title")}</span>
        <span className={ok ? "text-emerald-400" : "text-rose-400"}>
          {t("common.exit")} {exitCode}
        </span>
        {durationMs !== undefined ? <span>{durationMs} ms</span> : null}
      </div>
      {stdout ? <pre className="max-h-64 overflow-auto rounded-md bg-slate-900 p-3 font-mono text-sm text-slate-100">{stdout}</pre> : null}
      {stderr ? (
        <pre
          className={
            "max-h-64 overflow-auto rounded-md p-3 font-mono text-sm " +
            (ok ? "bg-amber-950/40 text-amber-300" : "bg-rose-950/40 text-rose-300")
          }
        >
          {stderr}
        </pre>
      ) : null}
      {!stdout && !stderr ? (
        <p className="text-sm text-slate-500">{t("common.noOutput")}</p>
      ) : null}
    </div>
  );
}

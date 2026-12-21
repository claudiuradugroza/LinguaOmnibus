// src/components/BackendEquivalence.tsx
import { useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

export function BackendEquivalence({ pairs }: ComponentProps<"BackendEquivalence">) {
  const t = useT();
  return (
    <div className="flex flex-col gap-2">
      <div className="text-xs uppercase tracking-wide text-slate-400">
        {t("backend.title")}
      </div>
      <table className="w-full text-left text-sm">
        <thead className="text-xs text-slate-500">
          <tr>
            <th className="py-1 pr-3">{t("backend.pair")}</th>
            <th className="py-1 pr-3">{t("backend.agreed")}</th>
            <th className="py-1 pr-3">{t("backend.skipped")}</th>
            <th className="py-1">{t("backend.disagreed")}</th>
          </tr>
        </thead>
        <tbody>
          {pairs.map((p, i) => (
            <tr key={`${p.source}-${p.target}-${i}`} className="border-t border-slate-800">
              <td className="py-1 pr-3 font-mono">
                {p.source} ↔ {p.target}
              </td>
              <td className="py-1 pr-3 text-emerald-400">{p.agreed}</td>
              <td className="py-1 pr-3 text-slate-500">{p.skipped}</td>
              <td className={`py-1 ${p.disagreed > 0 ? "text-rose-400" : "text-slate-500"}`}>
                {p.disagreed}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

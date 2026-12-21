// src/components/ParityMatrix.tsx
import { STATUS_KEYS, useT } from "@/lib/i18n";
import type { ComponentProps } from "./registry-types";

const statusColor = {
  pass: "text-emerald-400",
  fail: "text-rose-400",
  skip: "text-slate-500",
} as const;

export function ParityMatrix({
  title = "",
  groups,
  filter,
  onSelectGroup,
}: ComponentProps<"ParityMatrix"> & { onSelectGroup?: (id: string) => void }) {
  const t = useT();
  const visible = filter
    ? groups.filter((g) => g.id.includes(filter))
    : groups;
  return (
    <div className="flex flex-col gap-2 overflow-auto">
      <div className="text-xs uppercase tracking-wide text-slate-400">
        {title || t("parity.title")} · {t("common.groups", { count: groups.length })}
      </div>
      <table className="w-full text-left text-sm">
        <thead className="text-xs text-slate-500">
          <tr>
            <th className="py-1 pr-3">{t("parity.group")}</th>
            <th className="py-1 pr-3">{t("parity.languages")}</th>
            <th className="py-1">{t("parity.status")}</th>
          </tr>
        </thead>
        <tbody>
          {visible.map((g) => (
            <tr
              key={g.id}
              className={
                "border-t border-slate-800" +
                (onSelectGroup ? " cursor-pointer hover:bg-slate-900" : "")
              }
              onClick={() => onSelectGroup?.(g.id)}
            >
              <td className="py-1 pr-3 font-mono">{g.id}</td>
              <td className="py-1 pr-3 text-slate-400">{g.languages.join(", ")}</td>
              <td className={`py-1 font-mono ${statusColor[g.status]}`}>
                {t(STATUS_KEYS[g.status])}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {visible.length === 0 ? (
        <p className="text-sm text-slate-500">{t("common.noGroups")}</p>
      ) : null}
    </div>
  );
}

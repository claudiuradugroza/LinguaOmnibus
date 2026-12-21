// src/components/ParityMatrix.tsx
import type { ComponentProps } from "./registry-types";

const statusColor = {
  pass: "text-emerald-400",
  fail: "text-rose-400",
  skip: "text-slate-500",
} as const;

export function ParityMatrix({ groups, filter }: ComponentProps<"ParityMatrix">) {
  const visible = filter
    ? groups.filter((g) => g.id.includes(filter))
    : groups;
  return (
    <div className="flex flex-col gap-2 overflow-auto">
      <div className="text-xs uppercase tracking-wide text-slate-400">
        Parity matrix · {groups.length} groups
      </div>
      <table className="w-full text-left text-sm">
        <thead className="text-xs text-slate-500">
          <tr>
            <th className="py-1 pr-3">Group</th>
            <th className="py-1 pr-3">Languages</th>
            <th className="py-1">Status</th>
          </tr>
        </thead>
        <tbody>
          {visible.map((g) => (
            <tr key={g.id} className="border-t border-slate-800">
              <td className="py-1 pr-3 font-mono">{g.id}</td>
              <td className="py-1 pr-3 text-slate-400">{g.languages.join(", ")}</td>
              <td className={`py-1 font-mono ${statusColor[g.status]}`}>{g.status}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {visible.length === 0 ? (
        <p className="text-sm text-slate-500">No groups match the filter.</p>
      ) : null}
    </div>
  );
}

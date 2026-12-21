// src/components/TestStatus.tsx
import type { ComponentProps } from "./registry-types";

export function TestStatus({ total, passed, failed, byCategory }: ComponentProps<"TestStatus">) {
  const pct = total > 0 ? Math.round((passed / total) * 100) : 0;
  return (
    <div className="flex flex-col gap-3">
      <div className="text-xs uppercase tracking-wide text-slate-400">Test status</div>
      <div className="flex items-baseline gap-3">
        <span className="text-2xl font-semibold text-slate-100">
          {passed}/{total}
        </span>
        <span className={failed > 0 ? "text-rose-400" : "text-emerald-400"}>
          {failed > 0 ? `${failed} failed` : "all passing"}
        </span>
        <span className="text-slate-500">{pct}%</span>
      </div>
      <div className="h-2 w-full overflow-hidden rounded bg-slate-800">
        <div
          className={failed > 0 ? "h-full bg-rose-500" : "h-full bg-emerald-500"}
          style={{ width: `${pct}%` }}
        />
      </div>
      <table className="w-full text-left text-sm">
        <tbody>
          {Object.entries(byCategory).map(([name, cat]) => (
            <tr key={name} className="border-t border-slate-800">
              <td className="py-1 pr-3">{name}</td>
              <td className="py-1 font-mono text-slate-400">
                {cat.passed}/{cat.total}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

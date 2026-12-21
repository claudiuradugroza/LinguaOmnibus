// src/app/ModeSwitch.tsx
import type { Mode } from "@/stores/modeStore";
import { useT } from "@/lib/i18n";

const modes: Mode[] = ["playground", "verify"];
const labels = {
  playground: "mode.playground",
  verify: "mode.verify",
} as const;

export function ModeSwitch({
  value,
  onChange,
}: {
  value: Mode;
  onChange: (mode: Mode) => void;
}) {
  const t = useT();
  return (
    <div className="inline-flex rounded border border-slate-700 p-0.5 text-sm">
      {modes.map((mode) => (
        <button
          key={mode}
          onClick={() => onChange(mode)}
          className={
            "rounded px-3 py-1 capitalize transition-colors " +
            (value === mode
              ? "bg-slate-700 text-slate-100"
              : "text-slate-400 hover:text-slate-200")
          }
          aria-pressed={value === mode}
        >
          {t(labels[mode])}
        </button>
      ))}
    </div>
  );
}

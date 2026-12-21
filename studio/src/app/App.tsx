// src/app/App.tsx
import { useModeStore } from "@/stores/modeStore";
import { PlaygroundShell } from "@/modes/playground/PlaygroundShell";
import { VerifyShell } from "@/modes/verify/VerifyShell";
import { ModeSwitch } from "./ModeSwitch";

export function App() {
  const mode = useModeStore((s) => s.mode);
  const setMode = useModeStore((s) => s.setMode);
  return (
    <div className="flex h-screen flex-col">
      <header className="flex items-center justify-between border-b border-slate-800 px-4 py-2">
        <div className="flex items-baseline gap-3">
          <span className="font-semibold text-slate-100">Lingua Omnibus Studio</span>
          <span className="text-xs text-slate-500">spec-0.1 · local only · no telemetry</span>
        </div>
        <ModeSwitch value={mode} onChange={setMode} />
      </header>
      <main className="min-h-0 flex-1 overflow-hidden">
        {mode === "playground" ? <PlaygroundShell /> : <VerifyShell />}
      </main>
    </div>
  );
}

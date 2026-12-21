// src/stores/modeStore.ts
import { create } from "zustand";

export type Mode = "playground" | "verify";

interface ModeState {
  mode: Mode;
  setMode: (mode: Mode) => void;
}

export const useModeStore = create<ModeState>((set) => ({
  mode: "playground",
  setMode: (mode) => set({ mode }),
}));

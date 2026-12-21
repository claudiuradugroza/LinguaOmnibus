// src/stores/preferencesStore.ts
import { create } from "zustand";

export type ExplanationLevel = "beginner" | "intermediate" | "advanced";

interface PreferencesState {
  uiLanguage: string;
  explanationLevel: ExplanationLevel;
  // The LLM-backed ExplanationCard is feature-flagged; Verify mode never
  // uses it regardless of this flag.
  llmEnabled: boolean;
  setUiLanguage: (lang: string) => void;
  setExplanationLevel: (level: ExplanationLevel) => void;
  setLlmEnabled: (enabled: boolean) => void;
}

export const usePreferencesStore = create<PreferencesState>((set) => ({
  uiLanguage: "en",
  explanationLevel: "intermediate",
  llmEnabled: false,
  setUiLanguage: (uiLanguage) => set({ uiLanguage }),
  setExplanationLevel: (explanationLevel) => set({ explanationLevel }),
  setLlmEnabled: (llmEnabled) => set({ llmEnabled }),
}));

// src/stores/preferencesStore.ts
// UI language, explanation level, and the LLM feature flag. Persisted in
// SQLite (localStorage in the browser preview).
import { create } from "zustand";
import { readJson, writeJson } from "@/lib/db";

export type ExplanationLevel = "beginner" | "intermediate" | "advanced";

const PREFERENCES_KEY = "preferences";
const LEVELS: ExplanationLevel[] = ["beginner", "intermediate", "advanced"];

interface StoredPreferences {
  uiLanguage?: string;
  explanationLevel?: ExplanationLevel;
  llmEnabled?: boolean;
}

interface PreferencesState {
  uiLanguage: string;
  explanationLevel: ExplanationLevel;
  // The LLM-backed ExplanationCard is feature-flagged; Verify mode never
  // uses it regardless of this flag.
  llmEnabled: boolean;
  hydrated: boolean;
  hydrate: () => Promise<void>;
  setUiLanguage: (lang: string) => void;
  setExplanationLevel: (level: ExplanationLevel) => void;
  setLlmEnabled: (enabled: boolean) => void;
}

export const usePreferencesStore = create<PreferencesState>((set, get) => {
  const persist = () => {
    const { uiLanguage, explanationLevel, llmEnabled } = get();
    void writeJson(PREFERENCES_KEY, { uiLanguage, explanationLevel, llmEnabled }).catch(
      (error: unknown) => console.error("cannot persist preferences", error),
    );
  };

  return {
    uiLanguage: "en",
    explanationLevel: "intermediate",
    llmEnabled: false,
    hydrated: false,
    hydrate: async () => {
      let stored: StoredPreferences | null = null;
      try {
        stored = await readJson<StoredPreferences>(PREFERENCES_KEY);
        if (stored) {
          set({
            uiLanguage: typeof stored.uiLanguage === "string" ? stored.uiLanguage : "en",
            explanationLevel:
              stored.explanationLevel && LEVELS.includes(stored.explanationLevel)
                ? stored.explanationLevel
                : "intermediate",
            llmEnabled: stored.llmEnabled === true,
          });
        }
      } catch (error) {
        console.error("cannot load preferences", error);
      } finally {
        set({ hydrated: true });
      }
      // First launch: keep the defaults on disk so later launches read them.
      if (!stored) {
        persist();
      }
    },
    setUiLanguage: (uiLanguage) => {
      set({ uiLanguage });
      persist();
    },
    setExplanationLevel: (explanationLevel) => {
      set({ explanationLevel });
      persist();
    },
    setLlmEnabled: (llmEnabled) => {
      set({ llmEnabled });
      persist();
    },
  };
});

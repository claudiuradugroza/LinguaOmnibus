// src/lib/i18n.ts
// Minimal i18n layer: flat JSON dictionaries, a `t()` helper with `{param}`
// interpolation, and a React hook that follows the UI-language preference.
import en from "@/i18n/en.json";
import ro from "@/i18n/ro.json";
import { usePreferencesStore } from "@/stores/preferencesStore";

export type TranslationKey = keyof typeof en;
export type TranslationParams = Record<string, string | number>;

const dictionaries: Record<string, Record<string, string>> = { en, ro };

export const UI_LANGUAGES = [
  { code: "en", name: "English" },
  { code: "ro", name: "Română" },
] as const;

export const STATUS_KEYS = {
  pass: "status.pass",
  fail: "status.fail",
  skip: "status.skip",
} as const;

export const LEVEL_KEYS = {
  beginner: "level.beginner",
  intermediate: "level.intermediate",
  advanced: "level.advanced",
} as const;

export function translate(
  language: string,
  key: TranslationKey,
  params?: TranslationParams,
): string {
  const dictionary = dictionaries[language] ?? en;
  let text = dictionary[key] ?? en[key] ?? key;
  if (params) {
    for (const [name, value] of Object.entries(params)) {
      text = text.replaceAll(`{${name}}`, String(value));
    }
  }
  return text;
}

export function useT() {
  const language = usePreferencesStore((s) => s.uiLanguage);
  return (key: TranslationKey, params?: TranslationParams) => translate(language, key, params);
}

export function useUiLanguage(): string {
  return usePreferencesStore((s) => s.uiLanguage);
}

export function localeFor(language: string): string {
  return language === "ro" ? "ro-RO" : "en-US";
}

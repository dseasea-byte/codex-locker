import { useCallback, useEffect, useState } from "react";
import { ZH } from "./i18n.zh.ts";

export type LanguagePreference = "system" | "zh" | "en";
export type ResolvedLanguage = "zh" | "en";

export const LANGUAGE_STORAGE_KEY = "codex-locker-language";
export const LANGUAGE_CHANGED_EVENT = "codex-locker-language-changed";

export function readStoredLanguage(): LanguagePreference {
  if (typeof window === "undefined") return "system";
  try {
    const value = window.localStorage.getItem(LANGUAGE_STORAGE_KEY);
    if (value === "zh" || value === "en" || value === "system") return value;
  } catch {
    // localStorage unavailable
  }
  return "system";
}

function languageFromList(list: readonly string[] | undefined, fallback: string | undefined): ResolvedLanguage {
  const candidates = [...(list ?? []), ...(fallback ? [fallback] : [])];
  for (const candidate of candidates) {
    const lower = String(candidate || "").toLowerCase();
    if (lower.startsWith("zh")) return "zh";
    if (lower.startsWith("en")) return "en";
  }
  return "en";
}
export function systemLanguage(): ResolvedLanguage {
  if (typeof navigator === "undefined") return "en";
  return languageFromList(navigator.languages, navigator.language);
}

export function resolveLanguage(pref: LanguagePreference): ResolvedLanguage {
  return pref === "system" ? systemLanguage() : pref;
}

export function languageDisplayName(lang: ResolvedLanguage): string {
  return lang === "zh" ? "简体中文" : "English";
}

export function applyDocumentLanguage(lang: ResolvedLanguage): void {
  if (typeof document !== "undefined") {
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  }
}

/** Apply the stored language to the document without dispatching an event. */
export function syncLanguageFromStorage(): void {
  applyDocumentLanguage(resolveLanguage(readStoredLanguage()));
}

/** BCP 47 locale tag for Intl formatting that follows the UI language. */
export function currentLocaleTag(): string {
  return resolveLanguage(readStoredLanguage()) === "zh" ? "zh-CN" : "en-US";
}

export function writeStoredLanguage(pref: LanguagePreference): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(LANGUAGE_STORAGE_KEY, pref);
  } catch {
    // ignore storage failures; the in-memory event still updates listeners
  }
  applyDocumentLanguage(resolveLanguage(pref));
  window.dispatchEvent(new CustomEvent(LANGUAGE_CHANGED_EVENT, { detail: pref }));
}

export function translate(lang: ResolvedLanguage, text: string): string {
  if (lang === "en") return text;
  return ZH[text] ?? text;
}

/** Translate a string using the currently stored preference (for non-React helpers). */
export function tNow(text: string): string {
  return translate(resolveLanguage(readStoredLanguage()), text);
}

export function useLanguage(): {
  pref: LanguagePreference;
  lang: ResolvedLanguage;
  setPref: (pref: LanguagePreference) => void;
} {
  const [pref, setPrefState] = useState<LanguagePreference>(() => readStoredLanguage());
  const [lang, setLang] = useState<ResolvedLanguage>(() => resolveLanguage(readStoredLanguage()));

  useEffect(() => {
    const sync = () => {
      const nextPref = readStoredLanguage();
      const nextLang = resolveLanguage(nextPref);
      setPrefState(nextPref);
      setLang(nextLang);
      applyDocumentLanguage(nextLang);
    };
    sync();
    window.addEventListener(LANGUAGE_CHANGED_EVENT, sync);
    window.addEventListener("storage", sync);
    window.addEventListener("languagechange", sync);
    return () => {
      window.removeEventListener(LANGUAGE_CHANGED_EVENT, sync);
      window.removeEventListener("storage", sync);
      window.removeEventListener("languagechange", sync);
    };
  }, []);

  return { pref, lang, setPref: writeStoredLanguage };
}

export function useT(): (text: string) => string {
  const { lang } = useLanguage();
  return useCallback((text: string) => translate(lang, text), [lang]);
}

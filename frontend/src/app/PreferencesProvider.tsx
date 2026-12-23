import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  translate,
  type Language,
  type Theme,
  type TranslationKey,
} from "../lib/i18n";

interface PreferencesContextValue {
  language: Language;
  theme: Theme;
  setLanguage: (language: Language) => void;
  setTheme: (theme: Theme) => void;
  t: (key: TranslationKey) => string;
}

const STORAGE_KEY = "listbridge.preferences";
const PreferencesContext = createContext<PreferencesContextValue | null>(null);

interface StoredPreferences {
  language: Language;
  theme: Theme;
  languageExplicit: boolean;
}

function loadPreferences(): StoredPreferences {
  const defaults: StoredPreferences = {
    language: "en",
    theme: "dark",
    languageExplicit: false,
  };
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<StoredPreferences>;
      const languageExplicit = parsed.languageExplicit === true;
      return {
        // Previous versions persisted Indonesian as an automatic default.
        // Migrate that legacy value to English until the user chooses a language.
        language:
          languageExplicit && parsed.language === "id"
            ? "id"
            : defaults.language,
        theme: parsed.theme === "light" ? "light" : "dark",
        languageExplicit,
      };
    }
  } catch {
    return defaults;
  }
  return defaults;
}

export function PreferencesProvider({ children }: { children: ReactNode }) {
  const [preferences, setPreferences] =
    useState<StoredPreferences>(loadPreferences);

  useEffect(() => {
    document.documentElement.dataset.theme = preferences.theme;
    document.documentElement.lang = preferences.language;
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(preferences));
    } catch {
      void 0;
    }
  }, [preferences]);

  const value = useMemo<PreferencesContextValue>(
    () => ({
      language: preferences.language,
      theme: preferences.theme,
      setLanguage: (language) =>
        setPreferences((current) => ({
          ...current,
          language,
          languageExplicit: true,
        })),
      setTheme: (theme) => setPreferences((current) => ({ ...current, theme })),
      t: (key) => translate(preferences.language, key),
    }),
    [preferences],
  );

  return (
    <PreferencesContext.Provider value={value}>
      {children}
    </PreferencesContext.Provider>
  );
}

export function usePreferences(): PreferencesContextValue {
  const value = useContext(PreferencesContext);
  if (!value) {
    throw new Error("usePreferences must be used inside PreferencesProvider");
  }
  return value;
}

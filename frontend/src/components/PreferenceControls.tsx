import { usePreferences } from "../app/PreferencesProvider";

export function PreferenceControls() {
  const { language, theme, setLanguage, setTheme, t } = usePreferences();
  return (
    <div className="flex flex-wrap items-center gap-2">
      <label className="flex items-center gap-2 text-xs lb-muted">
        <span>{t("language")}</span>
        <select
          aria-label={t("language")}
          value={language}
          onChange={(event) =>
            setLanguage(event.target.value === "en" ? "en" : "id")
          }
          className="lb-input mt-0 w-auto py-1 text-xs"
        >
          <option value="id">Bahasa Indonesia</option>
          <option value="en">English</option>
        </select>
      </label>
      <button
        type="button"
        className="lb-btn py-1 text-xs"
        onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
      >
        {theme === "dark" ? t("light") : t("dark")}
      </button>
    </div>
  );
}

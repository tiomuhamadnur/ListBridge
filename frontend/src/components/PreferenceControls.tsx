import { usePreferences } from "../app/PreferencesProvider";
import { Icon } from "./Icon";
import { LanguageToggle } from "./LanguageToggle";

export function PreferenceControls() {
  const { theme, setTheme, t } = usePreferences();
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div className="flex items-center gap-2 text-xs lb-muted">
        <Icon name="globe" className="size-4" />
        <span className="sr-only">{t("language")}</span>
        <LanguageToggle />
      </div>
      <button
        type="button"
        className="lb-btn py-2 text-xs"
        onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
      >
        <Icon name={theme === "dark" ? "sun" : "moon"} className="size-4" />
        {theme === "dark" ? t("light") : t("dark")}
      </button>
    </div>
  );
}

import { usePreferences } from "../app/PreferencesProvider";

const OPTIONS = [
  { value: "en", label: "EN", flag: "\u{1F1EC}\u{1F1E7}" },
  { value: "id", label: "ID", flag: "\u{1F1EE}\u{1F1E9}" },
] as const;

export function LanguageToggle() {
  const { language, setLanguage, t } = usePreferences();
  return (
    <div className="lb-lang-toggle" role="group" aria-label={t("language")}>
      {OPTIONS.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={language === option.value}
          onClick={() => setLanguage(option.value)}
          className={`lb-lang-option ${language === option.value ? "lb-lang-option-active" : ""}`}
        >
          <span aria-hidden="true">{option.flag}</span>
          <span>{option.label}</span>
        </button>
      ))}
    </div>
  );
}

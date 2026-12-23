import { usePreferences } from "../app/PreferencesProvider";
import { Icon } from "./Icon";

export function AppFooter() {
  const { t } = usePreferences();

  return (
    <footer className="lb-footer">
      <span>{t("developedBy")}</span>
      <a
        href="https://www.linkedin.com/in/tiomuhamadnur/"
        target="_blank"
        rel="noreferrer"
        className="lb-footer-link"
      >
        Tio Muhamad Nur
        <Icon name="external" className="ml-1 inline size-3" />
      </a>
      <span aria-label="copyright">©</span>
      <span>{new Date().getFullYear()}</span>
    </footer>
  );
}

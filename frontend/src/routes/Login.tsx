import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { AppFooter } from "../components/AppFooter";
import { Icon } from "../components/Icon";
import { PreferenceControls } from "../components/PreferenceControls";

export function Login() {
  const { login } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const navigate = useNavigate();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const [submitting, setSubmitting] = useState(false);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError("");
    setSubmitting(true);
    try {
      await login(email, password);
      setPassword("");
      notify(t("welcomeBack"), "success");
      navigate("/", { replace: true });
    } catch {
      setPassword("");
      setError(t("signInFailed"));
      notify(t("signInFailed"), "error");
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="lb-page lb-login-shell flex min-h-screen flex-col">
      <main className="flex flex-1 items-center justify-center px-4 py-8 sm:px-6 lg:py-12">
        <div className="mx-auto grid w-full max-w-5xl items-stretch gap-6 lg:grid-cols-[1.05fr_0.95fr]">
          <section className="lb-login-panel relative hidden overflow-hidden rounded-[2rem] p-8 lg:flex lg:flex-col lg:justify-between lg:p-12">
            <div className="absolute -right-20 -top-20 size-72 rounded-full border border-[var(--lb-accent)]/20" />
            <div className="absolute -bottom-28 -left-16 size-80 rounded-full border border-[var(--lb-accent)]/15" />
            <div className="relative">
              <span className="lb-brand-mark size-14 rounded-2xl">
                <Icon name="database" className="size-7" />
              </span>
              <p className="mt-8 text-sm font-bold uppercase tracking-[0.22em] text-[var(--lb-accent)]">
                {t("appName")}
              </p>
              <h1 className="mt-4 max-w-lg text-4xl font-bold leading-tight tracking-tight xl:text-5xl">
                {t("loginWelcome")}
              </h1>
              <p className="mt-5 max-w-md text-base leading-7 lb-muted">
                {t("loginDescription")}
              </p>
            </div>
            <div className="relative grid gap-3 sm:grid-cols-2">
              <div className="rounded-2xl border border-[var(--lb-border)] bg-[var(--lb-surface)]/75 p-4 backdrop-blur">
                <Icon
                  name="connections"
                  className="size-5 text-[var(--lb-accent)]"
                />
                <p className="mt-3 text-sm font-semibold">{t("connections")}</p>
                <p className="mt-1 text-xs lb-muted">
                  {t("connectionSubtitle")}
                </p>
              </div>
              <div className="rounded-2xl border border-[var(--lb-border)] bg-[var(--lb-surface)]/75 p-4 backdrop-blur">
                <Icon name="sync" className="size-5 text-[var(--lb-accent)]" />
                <p className="mt-3 text-sm font-semibold">{t("schedule")}</p>
                <p className="mt-1 text-xs lb-muted">
                  {t("loginSecurityNote")}
                </p>
              </div>
            </div>
          </section>

          <section className="lb-card mx-auto flex w-full max-w-xl flex-col justify-center p-6 shadow-2xl sm:p-9 lg:max-w-none lg:rounded-[2rem] lg:p-10">
            <div className="flex items-start justify-between gap-4">
              <div className="flex items-center gap-3 lg:block">
                <span className="lb-brand-mark size-11 rounded-xl lg:hidden">
                  <Icon name="database" className="size-5" />
                </span>
                <div>
                  <p className="text-xs font-bold uppercase tracking-[0.2em] text-[var(--lb-accent)]">
                    {t("appName")}
                  </p>
                  <h2 className="mt-1 text-2xl font-bold tracking-tight sm:text-3xl">
                    {t("login")}
                  </h2>
                </div>
              </div>
              <div className="shrink-0">
                <PreferenceControls />
              </div>
            </div>
            <p className="mt-4 text-sm lb-muted">{t("tagline")}</p>

            <form onSubmit={handleSubmit} className="mt-8 space-y-5">
              <label className="lb-label" htmlFor="email">
                {t("email")}
                <input
                  id="email"
                  type="email"
                  autoComplete="username"
                  autoCapitalize="none"
                  spellCheck={false}
                  required
                  disabled={submitting}
                  value={email}
                  onChange={(event) => setEmail(event.target.value)}
                  className="lb-input mt-2 py-3"
                  aria-invalid={Boolean(error)}
                  aria-describedby={error ? "login-error" : undefined}
                />
              </label>
              <label className="lb-label" htmlFor="password">
                {t("password")}
                <input
                  id="password"
                  type="password"
                  autoComplete="current-password"
                  required
                  disabled={submitting}
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                  className="lb-input mt-2 py-3"
                  aria-invalid={Boolean(error)}
                  aria-describedby={error ? "login-error" : undefined}
                />
              </label>
              {error ? (
                <p id="login-error" className="lb-alert-error" role="alert">
                  {error}
                </p>
              ) : null}
              <button
                type="submit"
                disabled={submitting || !email.trim() || !password}
                className="lb-btn lb-btn-primary w-full !min-h-12"
              >
                {submitting ? (
                  <>
                    <span className="lb-spinner" aria-hidden="true" />
                    {t("loading")}
                  </>
                ) : (
                  <>
                    {t("signIn")}
                    <Icon name="arrowRight" className="size-4" />
                  </>
                )}
              </button>
            </form>

            <p className="mt-6 flex items-start gap-2 text-xs leading-5 lb-muted">
              <Icon
                name="shield"
                className="mt-0.5 size-4 shrink-0 text-[var(--lb-accent)]"
              />
              {t("loginSecurityNote")}
            </p>
          </section>
        </div>
      </main>
      <AppFooter />
    </div>
  );
}

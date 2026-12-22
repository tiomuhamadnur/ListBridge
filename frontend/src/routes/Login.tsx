import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { PreferenceControls } from "../components/PreferenceControls";

export function Login() {
  const { login } = useAuth();
  const { t } = usePreferences();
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
      navigate("/", { replace: true });
    } catch {
      setPassword("");
      setError(t("signInFailed"));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <main className="lb-page flex items-center justify-center p-4 sm:p-6">
      <form
        onSubmit={handleSubmit}
        className="lb-card w-full max-w-md p-6 shadow-xl sm:p-8"
      >
        <div className="flex items-start justify-between gap-3">
          <div>
            <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
              {t("appName")}
            </p>
            <h1 className="mt-2 text-2xl font-bold">{t("login")}</h1>
            <p className="mt-1 text-xs lb-muted">{t("tagline")}</p>
          </div>
        </div>
        <div className="mt-5">
          <PreferenceControls />
        </div>
        <label className="lb-label mt-6" htmlFor="email">
          {t("email")}
        </label>
        <input
          id="email"
          type="email"
          autoComplete="username"
          required
          value={email}
          onChange={(event) => setEmail(event.target.value)}
          className="lb-input"
        />
        <label className="lb-label mt-4" htmlFor="password">
          {t("password")}
        </label>
        <input
          id="password"
          type="password"
          autoComplete="current-password"
          required
          value={password}
          onChange={(event) => setPassword(event.target.value)}
          className="lb-input"
        />
        {error ? <p className="lb-alert-error mt-4">{error}</p> : null}
        <button
          type="submit"
          disabled={submitting}
          className="lb-btn lb-btn-primary mt-6 w-full"
        >
          {submitting ? t("loading") : t("signIn")}
        </button>
      </form>
    </main>
  );
}

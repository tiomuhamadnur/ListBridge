import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import {
  createConnection,
  previewConnectionSample,
  testConnection,
  type ConnectionPreviewResult,
  type ConnectionTestResult,
} from "../lib/api";
import { parseSharePointListUrl } from "../lib/sharepoint";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function entityLabel(entity: {
  id: string;
  name?: string;
  displayName?: string;
}): string {
  return entity.displayName ?? entity.name ?? entity.id;
}

type Step = 1 | 2 | 3;

export function AddListWizard() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const permissions = user?.permissions ?? [];
  const canTest = permissions.includes("connections.test");
  const canCreate = permissions.includes("connections.create");

  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<Step>(1);
  const [urlInput, setUrlInput] = useState("");
  const [siteUrl, setSiteUrl] = useState("");
  const [listName, setListName] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [testResult, setTestResult] = useState<ConnectionTestResult | null>(
    null,
  );
  const [preview, setPreview] = useState<ConnectionPreviewResult | null>(null);
  const [busy, setBusy] = useState<"test" | "preview" | "create" | null>(null);
  const [error, setError] = useState<string | null>(null);

  function reset() {
    setStep(1);
    setUrlInput("");
    setSiteUrl("");
    setListName("");
    setUsername("");
    setPassword("");
    setName("");
    setTestResult(null);
    setPreview(null);
    setBusy(null);
    setError(null);
  }

  function close() {
    setOpen(false);
    reset();
  }

  function applyUrl(value: string) {
    setUrlInput(value);
    const parsed = parseSharePointListUrl(value);
    if (!parsed) {
      return;
    }
    setSiteUrl(parsed.siteUrl);
    if (parsed.listName) {
      setListName(parsed.listName);
      setName((current) => (current.trim() ? current : parsed.listName));
    }
  }

  function ropcInput() {
    return {
      site_url: siteUrl.trim(),
      list_name: listName.trim(),
      username: username.trim(),
      password,
    };
  }

  async function runTest() {
    if (!siteUrl.trim() || !listName.trim() || !username.trim() || !password) {
      setError(t("completeRequiredFields"));
      return;
    }
    setBusy("test");
    setError(null);
    try {
      const result = await testConnection(ropcInput(), csrfToken);
      setTestResult(result);
      setPreview(null);
      setStep(2);
      if (!name.trim()) {
        setName(entityLabel(result.list));
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function runPreview() {
    setBusy("preview");
    setError(null);
    try {
      setPreview(await previewConnectionSample(ropcInput(), csrfToken));
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!name.trim()) {
      setError(t("completeRequiredFields"));
      return;
    }
    setBusy("create");
    setError(null);
    try {
      const result = await createConnection(
        {
          name: name.trim(),
          site_url: siteUrl.trim(),
          list_id: listName.trim(),
          username: username.trim(),
          password,
        },
        csrfToken,
      );
      setPassword("");
      await queryClient.invalidateQueries({ queryKey: ["connections"] });
      setOpen(false);
      reset();
      navigate(`/connections/${result.id}`);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  const parsed = parseSharePointListUrl(urlInput);
  const steps: { step: Step; label: string }[] = [
    { step: 1, label: t("wizardSourceTitle") },
    { step: 2, label: t("wizardVerifyTitle") },
    { step: 3, label: t("wizardSaveTitle") },
  ];

  if (!canCreate || !canTest) {
    return null;
  }

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="lb-btn lb-btn-primary"
      >
        {t("addList")}
      </button>
      {open ? (
        <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-black/60 p-4">
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="add-list-title"
            className="lb-card my-8 w-full max-w-3xl p-5 shadow-2xl"
          >
            <div className="flex items-start justify-between gap-3">
              <h2 id="add-list-title" className="text-lg font-semibold">
                {t("addList")}
              </h2>
              <button
                type="button"
                onClick={close}
                className="lb-btn py-1 text-xs"
                aria-label={t("close")}
              >
                {t("close")}
              </button>
            </div>

            <ol className="mt-4 grid gap-2 sm:grid-cols-3">
              {steps.map((item) => (
                <li
                  key={item.step}
                  className={`rounded-lg border px-3 py-2 text-xs font-semibold ${
                    step === item.step
                      ? "border-[var(--lb-accent)] text-[var(--lb-accent)]"
                      : "border-[var(--lb-border)] lb-muted"
                  }`}
                >
                  {item.label}
                </li>
              ))}
            </ol>

            {error ? <p className="lb-alert-error mt-4">{error}</p> : null}

            {step === 1 ? (
              <div className="mt-5 space-y-4">
                <label className="lb-label">
                  {t("pasteListUrl")}
                  <input
                    value={urlInput}
                    onChange={(event) => applyUrl(event.target.value)}
                    placeholder="https://contoso.sharepoint.com/sites/Ops/Lists/Tickets/AllItems.aspx"
                    className="lb-input"
                  />
                  <span className="mt-1 block text-xs lb-muted">
                    {t("pasteListUrlHelp")}
                  </span>
                </label>
                {parsed ? (
                  <p className="text-xs lb-muted">
                    {t("detected")}: {parsed.siteUrl}
                    {parsed.listName ? ` · ${parsed.listName}` : ""}
                  </p>
                ) : null}
                <div className="grid gap-4 sm:grid-cols-2">
                  <label className="lb-label">
                    {t("siteUrl")}
                    <input
                      required
                      value={siteUrl}
                      onChange={(event) => setSiteUrl(event.target.value)}
                      className="lb-input"
                    />
                  </label>
                  <label className="lb-label">
                    {t("listNameOrId")}
                    <input
                      required
                      value={listName}
                      onChange={(event) => setListName(event.target.value)}
                      className="lb-input"
                    />
                  </label>
                  <label className="lb-label">
                    {t("username")}
                    <input
                      autoComplete="off"
                      value={username}
                      onChange={(event) => setUsername(event.target.value)}
                      className="lb-input"
                    />
                  </label>
                  <label className="lb-label">
                    {t("password")}
                    <input
                      type="password"
                      autoComplete="new-password"
                      value={password}
                      onChange={(event) => setPassword(event.target.value)}
                      className="lb-input"
                    />
                  </label>
                </div>
                <p className="text-xs lb-muted">{t("credentialWarning")}</p>
              </div>
            ) : null}

            {step === 2 ? (
              <div className="mt-5 space-y-4">
                {testResult ? (
                  <div className="lb-card p-4 text-sm">
                    <p className="font-semibold">{t("testSuccess")}</p>
                    <p className="mt-2 lb-muted">
                      {entityLabel(testResult.site)} ·{" "}
                      {entityLabel(testResult.list)} · {testResult.column_count}{" "}
                      {t("columns").toLowerCase()}
                    </p>
                  </div>
                ) : (
                  <p className="text-sm lb-muted">{t("testConnection")}</p>
                )}
                {preview ? (
                  <div className="lb-card p-4">
                    <p className="font-semibold">{t("previewSuccess")}</p>
                    <p className="mt-2 text-sm lb-muted">
                      {preview.columns.length} {t("columns").toLowerCase()} ·{" "}
                      {preview.items.length} {t("items").toLowerCase()}
                    </p>
                    {preview.items.length ? (
                      <ul className="mt-2 list-disc pl-5 text-xs lb-muted">
                        {preview.items.map((item) => (
                          <li key={item.id}>{entityLabel(item)}</li>
                        ))}
                      </ul>
                    ) : (
                      <p className="mt-2 text-xs lb-muted">{t("noItems")}</p>
                    )}
                  </div>
                ) : null}
              </div>
            ) : null}

            {step === 3 ? (
              <form onSubmit={handleCreate} className="mt-5 space-y-4">
                <label className="lb-label">
                  {t("connectionName")}
                  <input
                    required
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    className="lb-input"
                  />
                  <span className="mt-1 block text-xs lb-muted">
                    {t("connectionNameHint")}
                  </span>
                </label>
                <div className="lb-card p-4 text-sm">
                  <p className="font-semibold">{t("reviewConnection")}</p>
                  <dl className="mt-3 space-y-2">
                    <div className="flex justify-between gap-3">
                      <dt className="lb-muted">{t("siteUrl")}</dt>
                      <dd className="break-all text-right">{siteUrl}</dd>
                    </div>
                    <div className="flex justify-between gap-3">
                      <dt className="lb-muted">{t("listNameOrId")}</dt>
                      <dd className="text-right">{listName}</dd>
                    </div>
                    <div className="flex justify-between gap-3">
                      <dt className="lb-muted">{t("columns")}</dt>
                      <dd>{testResult?.column_count ?? "-"}</dd>
                    </div>
                  </dl>
                </div>
                <p className="text-xs lb-muted">{t("credentialWarning")}</p>
                <button
                  type="submit"
                  disabled={busy !== null}
                  className="lb-btn lb-btn-primary"
                >
                  {busy === "create" ? t("loading") : t("createList")}
                </button>
              </form>
            ) : null}

            <div className="mt-6 flex flex-wrap justify-between gap-2">
              <button type="button" onClick={close} className="lb-btn">
                {t("cancel")}
              </button>
              {step === 1 ? (
                <button
                  type="button"
                  onClick={() => void runTest()}
                  disabled={busy !== null}
                  className="lb-btn lb-btn-primary"
                >
                  {busy === "test" ? t("loading") : t("testAndContinue")}
                </button>
              ) : step === 2 ? (
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    onClick={() => setStep(1)}
                    disabled={busy !== null}
                    className="lb-btn"
                  >
                    {t("back")}
                  </button>
                  <button
                    type="button"
                    onClick={() => void runTest()}
                    disabled={busy !== null}
                    className="lb-btn"
                  >
                    {busy === "test" ? t("loading") : t("retest")}
                  </button>
                  <button
                    type="button"
                    onClick={() => void runPreview()}
                    disabled={busy !== null}
                    className="lb-btn"
                  >
                    {busy === "preview" ? t("loading") : t("previewSample")}
                  </button>
                  <button
                    type="button"
                    onClick={() => setStep(3)}
                    disabled={busy !== null || !testResult}
                    className="lb-btn lb-btn-primary"
                  >
                    {t("next")}
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => setStep(2)}
                  disabled={busy !== null}
                  className="lb-btn"
                >
                  {t("back")}
                </button>
              )}
            </div>
          </div>
        </div>
      ) : null}
    </>
  );
}

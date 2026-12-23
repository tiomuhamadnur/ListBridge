import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "./Icon";
import { ColumnMappingEditor } from "./ColumnMappingEditor";
import {
  createConnection,
  previewConnectionSample,
  testConnection,
  type ConnectionPreviewResult,
  type ConnectionTestResult,
} from "../lib/api";
import {
  buildPlanRequest,
  fetchSchema,
  postSchema,
  type ColumnDraft,
  type ColumnMappingRow,
} from "../lib/schema";
import { parseSharePointListUrl } from "../lib/sharepoint";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function entityLabel(entity: {
  id: string;
  name?: string;
  displayName?: string;
  display_name?: string;
}): string {
  return entity.displayName ?? entity.display_name ?? entity.name ?? entity.id;
}

function columnType(column: Record<string, unknown>): string {
  const value = column.column_type ?? column.columnType ?? column.type;
  return typeof value === "string" ? value : "Unknown";
}

function suggestedTargetTable(raw: string): string {
  let value = raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "")
    .slice(0, 48)
    .replace(/_+$/g, "");
  if (!value || /^[0-9]/.test(value)) {
    value = `c_${value}`;
  }
  return value.startsWith("sp_") ? value : `sp_${value}`;
}

function sampleValue(item: Record<string, unknown>, field: string): string {
  const fields = item.fields;
  if (!fields || typeof fields !== "object" || Array.isArray(fields)) {
    return "—";
  }
  const value = (fields as Record<string, unknown>)[field];
  if (value === undefined || value === null || value === "") {
    return "—";
  }
  return typeof value === "string" ? value : JSON.stringify(value);
}

type Step = 1 | 2 | 3;

export function AddListWizard() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const permissions = user?.permissions ?? [];
  const canTest = permissions.includes("connections.test");
  const canCreate = permissions.includes("connections.create");
  const canManageSchema = permissions.includes("schema.manage");

  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<Step>(1);
  const [urlInput, setUrlInput] = useState("");
  const [siteUrl, setSiteUrl] = useState("");
  const [listName, setListName] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState("");
  const [targetTable, setTargetTable] = useState("");
  const [mapping, setMapping] = useState<ColumnMappingRow[]>([]);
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
    setTargetTable("");
    setMapping([]);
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
      setMapping([]);
      setStep(2);
      notify(t("testSuccess"), "success");
      if (!name.trim()) {
        setName(entityLabel(result.list));
      }
    } catch (caught) {
      const message = errorMessage(caught);
      setError(message);
    } finally {
      setBusy(null);
    }
  }

  async function runPreview() {
    setBusy("preview");
    setError(null);
    try {
      const result = await previewConnectionSample(
        { ...ropcInput(), top: 10 },
        csrfToken,
      );
      setPreview(result);
      setMapping(
        result.columns.map((column, display_order) => {
          const graphField = column.name ?? column.id;
          const rawColumnDisplayName =
            column.display_name ?? column.displayName;
          return {
            graph_field_name: graphField,
            display_name:
              typeof rawColumnDisplayName === "string"
                ? rawColumnDisplayName
                : null,
            graph_type: columnType(column),
            target_column_name: "",
            target_type: "",
            is_sensitive: false,
            is_included: !column.hidden,
            display_order,
            action: "new",
            raw_sample: result.items[0]
              ? sampleValue(result.items[0], graphField)
              : null,
          };
        }),
      );
      setTargetTable("");
      notify(t("previewSuccess"), "success");
    } catch (caught) {
      const message = errorMessage(caught);
      setError(message);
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
      if (canManageSchema) {
        try {
          const baseline = await fetchSchema(result.id);
          const completeDrafts: ColumnDraft[] = baseline.columns.map(
            (column) => {
              const draft = mapping.find(
                (item) => item.graph_field_name === column.graph_field_name,
              );
              return {
                graph_field_name: column.graph_field_name,
                target_column_name:
                  draft?.target_column_name.trim() || column.target_column_name,
                target_type: draft?.target_type || column.target_type,
                is_sensitive: draft?.is_sensitive ?? column.is_sensitive,
                is_included: draft?.is_included ?? column.is_included,
                display_order: draft?.display_order ?? column.display_order,
              };
            },
          );
          const request = buildPlanRequest(
            baseline,
            targetTable.trim() ||
              suggestedTargetTable(
                entityLabel(testResult?.list ?? { id: listName }),
              ),
            completeDrafts,
          );
          await postSchema(result.id, "apply", csrfToken, request);
        } catch {
          await queryClient.invalidateQueries({ queryKey: ["connections"] });
          setOpen(false);
          reset();
          notify(t("mappingFailedAfterCreate"), "error");
          navigate(`/schema?connection_id=${result.id}`);
          return;
        }
      }
      await queryClient.invalidateQueries({ queryKey: ["connections"] });
      setOpen(false);
      reset();
      notify(
        canManageSchema ? t("listAndMappingSaved") : t("connectionCreated"),
        "success",
      );
      navigate(`/connections/${result.id}`);
    } catch (caught) {
      const message = errorMessage(caught);
      setError(message);
    } finally {
      setBusy(null);
    }
  }

  const parsed = parseSharePointListUrl(urlInput);
  const defaultTableName = suggestedTargetTable(
    testResult ? entityLabel(testResult.list) : listName,
  );
  const steps: { step: Step; label: string }[] = [
    { step: 1, label: t("wizardSourceTitle") },
    { step: 2, label: t("wizardVerifyTitle") },
    { step: 3, label: t("mappingStepTitle") },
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
        <Icon name="plus" className="size-4" />
        {t("addList")}
      </button>
      {open ? (
        <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-slate-950/70 p-3 backdrop-blur-sm sm:p-6">
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="add-list-title"
            className="lb-card my-4 w-full max-w-5xl overflow-hidden shadow-2xl sm:my-8"
          >
            <div className="flex items-start justify-between gap-4 border-b border-[var(--lb-border)] px-5 py-5 sm:px-7">
              <div className="flex items-start gap-3">
                <span className="lb-brand-mark size-10 rounded-xl">
                  <Icon name="connections" className="size-5" />
                </span>
                <div>
                  <p className="text-xs font-semibold uppercase tracking-[0.16em] text-[var(--lb-accent)]">
                    {t("appName")}
                  </p>
                  <h2 id="add-list-title" className="mt-1 text-xl font-bold">
                    {t("addList")}
                  </h2>
                </div>
              </div>
              <button
                type="button"
                onClick={close}
                className="lb-btn !min-h-10 !p-2"
                aria-label={t("close")}
                disabled={busy !== null}
              >
                <Icon name="close" className="size-4" />
              </button>
            </div>

            <ol className="grid gap-2 border-b border-[var(--lb-border)] px-5 py-4 sm:grid-cols-3 sm:px-7">
              {steps.map((item) => (
                <li
                  key={item.step}
                  className={`flex items-center gap-2 rounded-xl border px-3 py-2.5 text-xs font-semibold transition-colors ${
                    step === item.step
                      ? "border-[var(--lb-accent)] bg-[var(--lb-accent)]/10 text-[var(--lb-accent)]"
                      : item.step < step
                        ? "border-[var(--lb-ok)]/40 text-[var(--lb-ok)]"
                        : "border-[var(--lb-border)] lb-muted"
                  }`}
                >
                  <span className="grid size-6 shrink-0 place-items-center rounded-full bg-[var(--lb-surface-alt)]">
                    {item.step < step ? (
                      <Icon name="checkCircle" className="size-4" />
                    ) : (
                      item.step
                    )}
                  </span>
                  <span>{item.label.replace(/^\d\.\s*/, "")}</span>
                </li>
              ))}
            </ol>

            <div className="px-5 py-5 sm:px-7 sm:py-6">
              {error ? (
                <p className="lb-alert-error mb-5" role="alert">
                  {error}
                </p>
              ) : null}

              {step === 1 ? (
                <div className="mt-5 space-y-4">
                  <label className="lb-label">
                    {t("pasteListUrl")}
                    <input
                      value={urlInput}
                      onChange={(event) => applyUrl(event.target.value)}
                      placeholder="https://contoso.sharepoint.com/sites/Ops/Lists/Tickets/AllItems.aspx"
                      className="lb-input py-3"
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
                        className="lb-input py-3"
                      />
                    </label>
                    <label className="lb-label">
                      {t("listNameOrId")}
                      <input
                        required
                        value={listName}
                        onChange={(event) => setListName(event.target.value)}
                        className="lb-input py-3"
                      />
                    </label>
                    <label className="lb-label">
                      {t("username")}
                      <input
                        autoComplete="username"
                        value={username}
                        onChange={(event) => setUsername(event.target.value)}
                        className="lb-input py-3"
                      />
                    </label>
                    <label className="lb-label">
                      {t("password")}
                      <input
                        type="password"
                        autoComplete="new-password"
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                        className="lb-input py-3"
                      />
                    </label>
                  </div>
                  <p className="text-xs lb-muted">{t("credentialWarning")}</p>
                </div>
              ) : null}

              {step === 2 ? (
                <div className="mt-5 space-y-4">
                  {testResult ? (
                    <div className="lb-alert-ok flex items-start gap-3">
                      <Icon
                        name="checkCircle"
                        className="mt-0.5 size-5 shrink-0"
                      />
                      <div className="text-sm">
                        <p className="font-semibold">{t("testSuccess")}</p>
                        <p className="mt-2 lb-muted">
                          {entityLabel(testResult.site)} ·{" "}
                          {entityLabel(testResult.list)} ·{" "}
                          {testResult.column_count} {t("columns").toLowerCase()}
                        </p>
                      </div>
                    </div>
                  ) : (
                    <p className="text-sm lb-muted">{t("testConnection")}</p>
                  )}
                  {preview ? (
                    <div className="lb-card p-4 sm:p-5">
                      <div className="flex items-center gap-2">
                        <Icon
                          name="eye"
                          className="size-4 text-[var(--lb-accent)]"
                        />
                        <p className="font-semibold">{t("previewSuccess")}</p>
                      </div>
                      <p className="mt-2 text-sm lb-muted">
                        {preview.columns.length} {t("columns").toLowerCase()} ·{" "}
                        {Math.min(preview.items.length, 10)}{" "}
                        {t("items").toLowerCase()}
                      </p>
                      {preview.columns.length > 0 &&
                      preview.items.length > 0 ? (
                        <div className="mt-4 max-h-80 overflow-auto rounded-xl border border-[var(--lb-border)]">
                          <table className="lb-table min-w-max">
                            <thead className="sticky top-0 z-[1]">
                              <tr>
                                <th className="sticky left-0 z-[2] bg-[var(--lb-surface-alt)]">
                                  #
                                </th>
                                {preview.columns.map((column) => (
                                  <th
                                    key={column.name ?? column.id}
                                    className="min-w-40"
                                  >
                                    {entityLabel(column)}
                                  </th>
                                ))}
                              </tr>
                            </thead>
                            <tbody>
                              {preview.items.slice(0, 10).map((item, index) => (
                                <tr key={item.id}>
                                  <td className="sticky left-0 bg-[var(--lb-surface)] text-xs lb-muted">
                                    {index + 1}
                                  </td>
                                  {preview.columns.map((column) => {
                                    const field = column.name ?? column.id;
                                    const value = sampleValue(item, field);
                                    return (
                                      <td
                                        key={field}
                                        className="max-w-64 truncate text-xs"
                                        title={value}
                                      >
                                        {value}
                                      </td>
                                    );
                                  })}
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                      ) : (
                        <p className="mt-2 text-xs lb-muted">{t("noItems")}</p>
                      )}
                    </div>
                  ) : null}
                </div>
              ) : null}

              {step === 3 ? (
                <form
                  id="create-list-form"
                  onSubmit={handleCreate}
                  className="space-y-5"
                >
                  <div className="grid gap-4 sm:grid-cols-2">
                    <label className="lb-label">
                      {t("connectionName")}
                      <input
                        required
                        value={name}
                        onChange={(event) => setName(event.target.value)}
                        className="lb-input py-3"
                      />
                      <span className="mt-1 block text-xs lb-muted">
                        {t("connectionNameHint")}
                      </span>
                    </label>
                    <label className="lb-label">
                      {t("targetTable")}
                      <input
                        value={targetTable}
                        onChange={(event) =>
                          setTargetTable(
                            event.target.value
                              .toLowerCase()
                              .replace(/[^a-z0-9_]+/g, "_")
                              .replace(/_+/g, "_")
                              .replace(/^_+|_+$/g, ""),
                          )
                        }
                        placeholder={defaultTableName}
                        pattern="[a-z_][a-z0-9_]{0,62}"
                        className="lb-input py-3 font-mono"
                        disabled={!canManageSchema}
                      />
                      <span className="mt-1 block text-xs lb-muted">
                        {t("automatic")}: {defaultTableName}
                      </span>
                    </label>
                  </div>
                  <div className="rounded-2xl border border-[var(--lb-border)] bg-[var(--lb-surface-alt)]/40 p-4 sm:p-5">
                    <div className="flex items-start gap-3">
                      <span className="lb-brand-mark size-9 rounded-xl">
                        <Icon name="schema" className="size-4" />
                      </span>
                      <div>
                        <h3 className="font-semibold">{t("schema")}</h3>
                        <p className="mt-1 text-xs leading-5 lb-muted">
                          {t("mappingStepHelp")}
                        </p>
                      </div>
                    </div>
                    {!canManageSchema ? (
                      <p className="lb-alert-warn mt-4">
                        {t("permissionsRequired")}
                      </p>
                    ) : mapping.length ? (
                      <>
                        <p className="mt-4 text-xs lb-muted">
                          {t("mappingWillApply")}
                        </p>
                        <ColumnMappingEditor
                          rows={mapping}
                          onChange={setMapping}
                          disabled={busy !== null}
                        />
                      </>
                    ) : (
                      <p className="mt-4 text-sm lb-muted">
                        {t("previewSample")}
                      </p>
                    )}
                  </div>
                  <p className="text-xs lb-muted">{t("credentialWarning")}</p>
                </form>
              ) : null}

              <div className="lb-wizard-footer flex flex-wrap items-center justify-between gap-3">
                {step === 1 ? (
                  <button
                    type="button"
                    onClick={close}
                    className="lb-btn"
                    disabled={busy !== null}
                  >
                    <Icon name="close" className="size-4" />
                    {t("cancel")}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() =>
                      setStep((current) => (current === 3 ? 2 : 1))
                    }
                    disabled={busy !== null}
                    className="lb-btn"
                  >
                    <Icon name="arrowRight" className="size-4 rotate-180" />
                    {t("back")}
                  </button>
                )}
                <div className="flex flex-wrap justify-end gap-2">
                  {step === 1 ? (
                    <button
                      type="button"
                      onClick={() => void runTest()}
                      disabled={
                        busy !== null ||
                        !siteUrl.trim() ||
                        !listName.trim() ||
                        !username.trim() ||
                        !password
                      }
                      className="lb-btn lb-btn-primary"
                    >
                      <Icon
                        name="sync"
                        className={`size-4 ${busy === "test" ? "animate-spin" : ""}`}
                      />
                      {busy === "test" ? t("loading") : t("testAndContinue")}
                    </button>
                  ) : step === 2 ? (
                    <>
                      <button
                        type="button"
                        onClick={() => void runTest()}
                        disabled={busy !== null}
                        className="lb-btn"
                      >
                        <Icon
                          name="sync"
                          className={`size-4 ${busy === "test" ? "animate-spin" : ""}`}
                        />
                        {busy === "test" ? t("loading") : t("retest")}
                      </button>
                      <button
                        type="button"
                        onClick={() => void runPreview()}
                        disabled={busy !== null}
                        className="lb-btn"
                      >
                        <Icon name="eye" className="size-4" />
                        {busy === "preview" ? t("loading") : t("previewSample")}
                      </button>
                      <button
                        type="button"
                        onClick={() => setStep(3)}
                        disabled={busy !== null || !testResult || !preview}
                        className="lb-btn lb-btn-primary"
                      >
                        {t("next")}
                        <Icon name="arrowRight" className="size-4" />
                      </button>
                    </>
                  ) : (
                    <>
                      <button
                        type="button"
                        onClick={close}
                        className="lb-btn"
                        disabled={busy !== null}
                      >
                        <Icon name="close" className="size-4" />
                        {t("cancel")}
                      </button>
                      <button
                        type="submit"
                        form="create-list-form"
                        disabled={busy !== null || !name.trim()}
                        className="lb-btn lb-btn-primary"
                      >
                        {busy === "create" ? (
                          <span className="lb-spinner" />
                        ) : (
                          <Icon name="save" className="size-4" />
                        )}
                        {busy === "create" ? t("loading") : t("createList")}
                      </button>
                    </>
                  )}
                </div>
              </div>
            </div>
          </div>
        </div>
      ) : null}
    </>
  );
}

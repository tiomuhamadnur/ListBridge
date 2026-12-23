import { useCallback, useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { ColumnMappingEditor } from "../components/ColumnMappingEditor";
import { Icon } from "../components/Icon";
import { fetchSavedPreview } from "../lib/api";
import {
  buildPlanRequest,
  fetchConnections,
  fetchSchema,
  postSchema,
  type ColumnMappingRow,
  type SchemaPlan,
} from "../lib/schema";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function draftsFromPlan(plan: SchemaPlan): ColumnMappingRow[] {
  return plan.columns.map((column) => ({
    graph_field_name: column.graph_field_name,
    display_name: column.display_name,
    graph_type: column.graph_type,
    action: column.action,
    target_column_name: column.target_column_name,
    target_type: column.target_type,
    is_sensitive: column.is_sensitive,
    is_included: column.is_included,
    display_order: column.display_order,
  }));
}

export function Schema() {
  const { user, csrfToken } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const [searchParams] = useSearchParams();
  const requestedConnectionId = searchParams.get("connection_id") ?? "";
  const [connectionId, setConnectionId] = useState("");
  const canManage = user?.permissions.includes("schema.manage") ?? false;
  const canTest = user?.permissions.includes("connections.test") ?? false;
  const connectionsQuery = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canManage,
    retry: false,
  });
  const previewQuery = useQuery({
    queryKey: ["connection-preview", connectionId],
    queryFn: () => fetchSavedPreview(connectionId),
    enabled: Boolean(connectionId) && canTest,
    retry: false,
  });

  const [baseline, setBaseline] = useState<SchemaPlan | null>(null);
  const [plan, setPlan] = useState<SchemaPlan | null>(null);
  const [targetTable, setTargetTable] = useState("");
  const [drafts, setDrafts] = useState<ColumnMappingRow[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (requestedConnectionId) {
      setConnectionId(requestedConnectionId);
    } else if (!connectionId && connectionsQuery.data?.length) {
      setConnectionId(connectionsQuery.data[0].id);
    }
  }, [connectionId, connectionsQuery.data, requestedConnectionId]);

  const loadSequence = useRef(0);
  const loadBaseline = useCallback(async (id: string) => {
    const sequence = ++loadSequence.current;
    setBusy(true);
    setError(null);
    setNotice(null);
    setBaseline(null);
    setPlan(null);
    setTargetTable("");
    setDrafts([]);
    try {
      const result = await fetchSchema(id);
      if (sequence !== loadSequence.current) {
        return;
      }
      setBaseline(result);
      setPlan(result);
      setTargetTable(result.target_table);
      setDrafts(draftsFromPlan(result));
    } catch (caught) {
      if (sequence !== loadSequence.current) {
        return;
      }
      setBaseline(null);
      setPlan(null);
      setTargetTable("");
      setDrafts([]);
      setError(errorMessage(caught));
    } finally {
      if (sequence === loadSequence.current) {
        setBusy(false);
      }
    }
  }, []);

  useEffect(() => {
    if (connectionId) {
      void loadBaseline(connectionId);
    }
  }, [connectionId, loadBaseline]);

  useEffect(() => {
    const rawFields = previewQuery.data?.items[0]?.fields;
    if (
      !rawFields ||
      typeof rawFields !== "object" ||
      Array.isArray(rawFields)
    ) {
      return;
    }
    setDrafts((current) =>
      current.map((draft) => ({
        ...draft,
        raw_sample: (rawFields as Record<string, unknown>)[
          draft.graph_field_name
        ],
      })),
    );
  }, [baseline, previewQuery.data]);

  async function run(operation: "preview" | "apply") {
    if (!baseline || !connectionId) {
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const request = buildPlanRequest(baseline, targetTable, drafts);
      const result = await postSchema(
        connectionId,
        operation,
        csrfToken,
        request,
      );
      setPlan(result);
      if (operation === "apply") {
        setBaseline(result);
        setTargetTable(result.target_table);
        setDrafts(draftsFromPlan(result));
        setNotice(t("settingsSaved"));
        notify(t("listMappingSaved"), "success");
      } else {
        setNotice(t("previewSuccess"));
        notify(t("previewSuccess"), "success");
      }
    } catch (caught) {
      const message = errorMessage(caught);
      setError(message);
      notify(message, "error");
    } finally {
      setBusy(false);
    }
  }

  const connections = connectionsQuery.data ?? [];

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
          {t("appName")}
        </p>
        <div className="mt-2 flex items-center gap-3">
          <span className="lb-page-heading-icon">
            <Icon name="schema" className="size-5" />
          </span>
          <h1 className="text-2xl font-bold tracking-tight">{t("schema")}</h1>
        </div>
      </div>

      <section className="lb-card p-5 sm:p-8">
        {!canManage ? (
          <p className="lb-alert-warn">{t("permissionsRequired")}</p>
        ) : (
          <>
            <div className="grid gap-4 sm:grid-cols-2">
              <label className="lb-label">
                {t("connections")}
                <select
                  value={connectionId}
                  onChange={(event) => setConnectionId(event.target.value)}
                  disabled={busy}
                  className="lb-input"
                >
                  <option value="">{t("connections")}…</option>
                  {connections.map((connection) => (
                    <option key={connection.id} value={connection.id}>
                      {connection.name} ({connection.list_id})
                    </option>
                  ))}
                </select>
              </label>
              <label className="lb-label">
                {t("targetTable")}
                <input
                  value={targetTable}
                  onChange={(event) => setTargetTable(event.target.value)}
                  disabled={!baseline || busy}
                  className="lb-input font-mono"
                />
              </label>
            </div>

            {connectionsQuery.isError ? (
              <p className="lb-alert-error mt-6">
                {errorMessage(connectionsQuery.error)}
              </p>
            ) : null}
            {previewQuery.isError && canTest ? (
              <p className="lb-alert-warn mt-4">
                {t("sampleUnavailable")}: {errorMessage(previewQuery.error)}
              </p>
            ) : null}
            {error ? <p className="lb-alert-error mt-6">{error}</p> : null}
            {notice ? <p className="lb-alert-ok mt-6">{notice}</p> : null}

            {plan ? (
              <>
                <div className="mt-6 flex flex-wrap gap-3 text-xs lb-muted">
                  <span className="lb-badge">version {plan.version}</span>
                  <span className="lb-badge">
                    {plan.target_schema}.{plan.target_table}
                  </span>
                  <span className="lb-badge">
                    {t("columns")}: {plan.metadata_column_count}
                  </span>
                  <span className="lb-badge">
                    {plan.metadata_complete ? t("active") : t("inactive")}
                  </span>
                </div>

                <ColumnMappingEditor
                  rows={drafts}
                  onChange={setDrafts}
                  disabled={busy}
                />

                {plan.warnings.length ? (
                  <ul
                    className="mt-4 list-disc pl-6 text-xs"
                    style={{ color: "var(--lb-warn)" }}
                  >
                    {plan.warnings.map((warning) => (
                      <li key={warning}>{warning}</li>
                    ))}
                  </ul>
                ) : null}

                <div className="lb-card mt-6 p-4">
                  <h2 className="text-sm font-semibold">
                    DDL ({plan.ddl.length})
                  </h2>
                  {plan.ddl.length ? (
                    <ul className="mt-3 space-y-2 font-mono text-xs">
                      {plan.ddl.map((step, index) => (
                        <li key={`${step.operation}-${index}`}>
                          <span className="lb-link">{step.operation}</span>{" "}
                          {step.sql}
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="mt-3 text-xs lb-muted">-</p>
                  )}
                </div>

                <div className="mt-6 flex flex-wrap gap-3">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void run("preview")}
                    className="lb-btn"
                  >
                    <Icon name="eye" className="size-4" />
                    {t("previewMapping")}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void run("apply")}
                    className="lb-btn lb-btn-primary"
                  >
                    <Icon name="save" className="size-4" />
                    {t("applySchema")}
                  </button>
                </div>
              </>
            ) : (
              <p className="mt-6 text-sm lb-muted">
                {busy ? t("loading") : t("noConnections")}
              </p>
            )}
          </>
        )}
      </section>
    </div>
  );
}

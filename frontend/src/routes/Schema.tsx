import { useCallback, useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import {
  ALLOWED_TARGET_TYPES,
  buildPlanRequest,
  fetchConnections,
  fetchSchema,
  postSchema,
  type ColumnDraft,
  type SchemaPlan,
} from "../lib/schema";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function draftsFromPlan(plan: SchemaPlan): ColumnDraft[] {
  return plan.columns.map((column) => ({
    graph_field_name: column.graph_field_name,
    target_column_name: column.target_column_name,
    target_type: column.target_type,
    is_sensitive: column.is_sensitive,
  }));
}

function updateDraft(
  drafts: ColumnDraft[],
  field: string,
  patch: Partial<ColumnDraft>,
): ColumnDraft[] {
  return drafts.map((draft) =>
    draft.graph_field_name === field ? { ...draft, ...patch } : draft,
  );
}

export function Schema() {
  const { user, csrfToken } = useAuth();
  const { t } = usePreferences();
  const [searchParams] = useSearchParams();
  const requestedConnectionId = searchParams.get("connection_id") ?? "";
  const canManage = user?.permissions.includes("schema.manage") ?? false;
  const connectionsQuery = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canManage,
    retry: false,
  });

  const [connectionId, setConnectionId] = useState("");
  const [baseline, setBaseline] = useState<SchemaPlan | null>(null);
  const [plan, setPlan] = useState<SchemaPlan | null>(null);
  const [targetTable, setTargetTable] = useState("");
  const [drafts, setDrafts] = useState<ColumnDraft[]>([]);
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

  const loadBaseline = useCallback(async (id: string) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await fetchSchema(id);
      setBaseline(result);
      setPlan(result);
      setTargetTable(result.target_table);
      setDrafts(draftsFromPlan(result));
    } catch (caught) {
      setBaseline(null);
      setPlan(null);
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    if (connectionId) {
      void loadBaseline(connectionId);
    }
  }, [connectionId, loadBaseline]);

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
      } else {
        setNotice(t("previewSuccess"));
      }
    } catch (caught) {
      setError(errorMessage(caught));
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
        <h1 className="mt-2 text-2xl font-bold">{t("schema")}</h1>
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

                <div className="mt-6 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
                  <table className="lb-table">
                    <thead>
                      <tr>
                        <th>Graph field</th>
                        <th>Tipe Graph</th>
                        <th>Aksi</th>
                        <th>Target column</th>
                        <th>Target type</th>
                        <th>Sensitif</th>
                      </tr>
                    </thead>
                    <tbody>
                      {drafts.map((draft) => {
                        const column = plan.columns.find(
                          (item) =>
                            item.graph_field_name === draft.graph_field_name,
                        );
                        return (
                          <tr key={draft.graph_field_name}>
                            <td className="font-mono text-xs">
                              {draft.graph_field_name}
                            </td>
                            <td className="lb-muted">
                              {column?.graph_type ?? ""}
                            </td>
                            <td className="text-xs lb-link">
                              {column?.action ?? ""}
                            </td>
                            <td>
                              <input
                                value={draft.target_column_name}
                                disabled={busy}
                                onChange={(event) =>
                                  setDrafts(
                                    updateDraft(
                                      drafts,
                                      draft.graph_field_name,
                                      {
                                        target_column_name: event.target.value,
                                      },
                                    ),
                                  )
                                }
                                className="lb-input mt-0 py-1 font-mono text-xs"
                              />
                            </td>
                            <td>
                              <select
                                value={draft.target_type}
                                disabled={busy}
                                onChange={(event) =>
                                  setDrafts(
                                    updateDraft(
                                      drafts,
                                      draft.graph_field_name,
                                      {
                                        target_type: event.target.value,
                                      },
                                    ),
                                  )
                                }
                                className="lb-input mt-0 py-1 font-mono text-xs"
                              >
                                {ALLOWED_TARGET_TYPES.map((type) => (
                                  <option key={type} value={type}>
                                    {type}
                                  </option>
                                ))}
                              </select>
                            </td>
                            <td className="text-center">
                              <input
                                type="checkbox"
                                checked={draft.is_sensitive}
                                disabled={busy}
                                onChange={(event) =>
                                  setDrafts(
                                    updateDraft(
                                      drafts,
                                      draft.graph_field_name,
                                      {
                                        is_sensitive: event.target.checked,
                                      },
                                    ),
                                  )
                                }
                                className="accent-[var(--lb-accent)]"
                              />
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>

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
                    {t("previewMapping")}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void run("apply")}
                    className="lb-btn lb-btn-primary"
                  >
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

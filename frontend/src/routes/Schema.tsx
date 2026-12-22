import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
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
  const { user, csrfToken, logout } = useAuth();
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
    if (!connectionId && connectionsQuery.data?.length) {
      setConnectionId(connectionsQuery.data[0].id);
    }
  }, [connectionId, connectionsQuery.data]);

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
        setNotice("Schema berhasil diterapkan.");
      } else {
        setNotice("Preview diperbarui. Periksa DDL sebelum menerapkan.");
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  const connections = connectionsQuery.data ?? [];

  return (
    <main className="min-h-screen bg-slate-950 p-6 text-slate-100">
      <section className="mx-auto w-full max-w-6xl rounded-2xl border border-slate-700 bg-slate-900 p-8 shadow-xl">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <p className="text-xs font-semibold uppercase tracking-widest text-sky-400">
              ListBridge
            </p>
            <h1 className="mt-2 text-2xl font-bold">
              Column mapping &amp; schema
            </h1>
          </div>
          <div className="flex items-center gap-3 text-sm">
            <Link to="/" className="text-sky-400 hover:underline">
              Beranda
            </Link>
            <button
              type="button"
              onClick={() => void logout()}
              className="rounded-lg border border-slate-600 px-4 py-2 text-slate-200"
            >
              Keluar
            </button>
          </div>
        </div>

        {!canManage ? (
          <p className="mt-6 text-sm text-amber-300">
            Permission schema.manage diperlukan untuk melihat atau mengubah
            schema.
          </p>
        ) : (
          <>
            <div className="mt-6 grid gap-4 sm:grid-cols-2">
              <label className="block text-sm">
                <span className="text-slate-300">Koneksi SharePoint</span>
                <select
                  value={connectionId}
                  onChange={(event) => setConnectionId(event.target.value)}
                  className="mt-2 w-full rounded-lg border border-slate-600 bg-slate-800 px-3 py-2 text-slate-100"
                >
                  <option value="">Pilih koneksi…</option>
                  {connections.map((connection) => (
                    <option key={connection.id} value={connection.id}>
                      {connection.name} ({connection.list_id})
                    </option>
                  ))}
                </select>
              </label>
              <label className="block text-sm">
                <span className="text-slate-300">Target table</span>
                <input
                  value={targetTable}
                  onChange={(event) => setTargetTable(event.target.value)}
                  disabled={!baseline || busy}
                  className="mt-2 w-full rounded-lg border border-slate-600 bg-slate-800 px-3 py-2 font-mono text-slate-100 disabled:opacity-50"
                />
              </label>
            </div>

            {connectionsQuery.isError ? (
              <p className="mt-6 text-sm text-rose-300">
                {errorMessage(connectionsQuery.error)}
              </p>
            ) : null}
            {error ? (
              <p className="mt-6 rounded-lg border border-rose-700 bg-rose-950/40 px-4 py-3 text-sm text-rose-200">
                {error}
              </p>
            ) : null}
            {notice ? (
              <p className="mt-6 rounded-lg border border-sky-700 bg-sky-950/40 px-4 py-3 text-sm text-sky-200">
                {notice}
              </p>
            ) : null}

            {plan ? (
              <>
                <div className="mt-6 flex flex-wrap gap-3 text-xs text-slate-300">
                  <span className="rounded-md bg-slate-800 px-3 py-1">
                    version {plan.version}
                  </span>
                  <span className="rounded-md bg-slate-800 px-3 py-1">
                    {plan.target_schema}.{plan.target_table}
                  </span>
                  <span className="rounded-md bg-slate-800 px-3 py-1">
                    metadata {plan.metadata_column_count} kolom
                  </span>
                  <span
                    className={`rounded-md px-3 py-1 ${
                      plan.metadata_complete
                        ? "bg-emerald-900/60 text-emerald-200"
                        : "bg-amber-900/60 text-amber-200"
                    }`}
                  >
                    {plan.metadata_complete
                      ? "metadata lengkap"
                      : "metadata tidak lengkap"}
                  </span>
                </div>

                <div className="mt-6 overflow-x-auto rounded-xl border border-slate-700">
                  <table className="w-full text-left text-sm">
                    <thead className="bg-slate-800 text-xs uppercase text-slate-400">
                      <tr>
                        <th className="px-4 py-3">Graph field</th>
                        <th className="px-4 py-3">Tipe Graph</th>
                        <th className="px-4 py-3">Aksi</th>
                        <th className="px-4 py-3">Target column</th>
                        <th className="px-4 py-3">Target type</th>
                        <th className="px-4 py-3">Sensitif</th>
                      </tr>
                    </thead>
                    <tbody>
                      {drafts.map((draft) => {
                        const column = plan.columns.find(
                          (item) =>
                            item.graph_field_name === draft.graph_field_name,
                        );
                        return (
                          <tr
                            key={draft.graph_field_name}
                            className="border-t border-slate-700"
                          >
                            <td className="px-4 py-3 font-mono text-xs">
                              {draft.graph_field_name}
                            </td>
                            <td className="px-4 py-3 text-slate-400">
                              {column?.graph_type ?? ""}
                            </td>
                            <td className="px-4 py-3 text-xs text-sky-300">
                              {column?.action ?? ""}
                            </td>
                            <td className="px-4 py-3">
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
                                className="w-full rounded-md border border-slate-600 bg-slate-800 px-2 py-1 font-mono text-xs disabled:opacity-50"
                              />
                            </td>
                            <td className="px-4 py-3">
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
                                className="w-full rounded-md border border-slate-600 bg-slate-800 px-2 py-1 font-mono text-xs disabled:opacity-50"
                              >
                                {ALLOWED_TARGET_TYPES.map((type) => (
                                  <option key={type} value={type}>
                                    {type}
                                  </option>
                                ))}
                              </select>
                            </td>
                            <td className="px-4 py-3 text-center">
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
                                className="accent-sky-400"
                              />
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>

                {plan.warnings.length ? (
                  <ul className="mt-4 list-disc pl-6 text-xs text-amber-300">
                    {plan.warnings.map((warning) => (
                      <li key={warning}>{warning}</li>
                    ))}
                  </ul>
                ) : null}

                <div className="mt-6 rounded-xl border border-slate-700 bg-slate-950/60 p-4">
                  <h2 className="text-sm font-semibold text-slate-200">
                    DDL yang akan dijalankan ({plan.ddl.length})
                  </h2>
                  {plan.ddl.length ? (
                    <ul className="mt-3 space-y-2 font-mono text-xs text-slate-300">
                      {plan.ddl.map((step, index) => (
                        <li key={`${step.operation}-${index}`}>
                          <span className="text-sky-400">{step.operation}</span>{" "}
                          {step.sql}
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="mt-3 text-xs text-slate-500">
                      Tidak ada perubahan DDL.
                    </p>
                  )}
                </div>

                <div className="mt-6 flex flex-wrap gap-3">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void run("preview")}
                    className="rounded-lg border border-sky-500 px-4 py-2 text-sm text-sky-300 disabled:opacity-50"
                  >
                    Preview mapping
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void run("apply")}
                    className="rounded-lg bg-sky-600 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
                  >
                    Terapkan schema
                  </button>
                </div>
              </>
            ) : (
              <p className="mt-6 text-sm text-slate-400">
                {busy
                  ? "Memuat metadata schema…"
                  : "Pilih koneksi untuk memuat mapping kolom."}
              </p>
            )}
          </>
        )}
      </section>
    </main>
  );
}

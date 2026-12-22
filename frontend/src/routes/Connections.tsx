import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import {
  createConnection,
  fetchConnections,
  previewConnectionSample,
  testConnection,
  type ConnectionPreviewResult,
  type ConnectionTestResult,
  type RopcInput,
} from "../lib/api";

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

export function Connections() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const permissions = user?.permissions ?? [];
  const canList = permissions.includes("connections.manage");
  const canTest = permissions.includes("connections.test");
  const canCreate = permissions.includes("connections.create");

  const connections = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canList,
  });

  const [name, setName] = useState("");
  const [siteUrl, setSiteUrl] = useState("");
  const [listId, setListId] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [testResult, setTestResult] = useState<ConnectionTestResult | null>(
    null,
  );
  const [preview, setPreview] = useState<ConnectionPreviewResult | null>(null);
  const [busy, setBusy] = useState<"test" | "preview" | "create" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  function ropcInput(): RopcInput {
    return {
      site_url: siteUrl.trim(),
      list_name: listId.trim(),
      username: username.trim(),
      password,
      top: 5,
    };
  }

  async function check(action: "test" | "preview") {
    setBusy(action);
    setError(null);
    setNotice(null);
    try {
      if (action === "test") {
        setTestResult(await testConnection(ropcInput(), csrfToken));
        setNotice(t("testSuccess"));
      } else {
        const result = await previewConnectionSample(ropcInput(), csrfToken);
        setPreview(result);
        setNotice(t("previewSuccess"));
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy("create");
    setError(null);
    setNotice(null);
    try {
      const result = await createConnection(
        {
          name: name.trim(),
          site_url: siteUrl.trim(),
          list_id: listId.trim(),
          ...(username.trim() ? { username: username.trim() } : {}),
          ...(password ? { password } : {}),
        },
        csrfToken,
      );
      setPassword("");
      await queryClient.invalidateQueries({ queryKey: ["connections"] });
      navigate(`/connections/${result.id}`);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
          {t("appName")}
        </p>
        <h1 className="mt-2 text-2xl font-bold">{t("connections")}</h1>
      </div>

      {error ? <p className="lb-alert-error">{error}</p> : null}
      {notice ? <p className="lb-alert-ok">{notice}</p> : null}

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("addList")}</h2>
        {!canCreate ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : (
          <form onSubmit={handleCreate} className="mt-4 space-y-4">
            <div className="grid gap-4 sm:grid-cols-2">
              <label className="lb-label">
                {t("connectionName")}
                <input
                  required
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  className="lb-input"
                />
              </label>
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
                  value={listId}
                  onChange={(event) => setListId(event.target.value)}
                  className="lb-input"
                />
              </label>
              <label className="lb-label">
                {t("username")} ({t("optional")})
                <input
                  autoComplete="off"
                  value={username}
                  onChange={(event) => setUsername(event.target.value)}
                  className="lb-input"
                />
              </label>
              <label className="lb-label">
                {t("password")} ({t("optional")})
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
            <div className="flex flex-wrap gap-3">
              {canTest ? (
                <>
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => void check("test")}
                    className="lb-btn"
                  >
                    {t("testConnection")}
                  </button>
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => void check("preview")}
                    className="lb-btn"
                  >
                    {t("previewSample")}
                  </button>
                </>
              ) : null}
              <button
                type="submit"
                disabled={busy !== null}
                className="lb-btn lb-btn-primary"
              >
                {busy === "create" ? t("loading") : t("createConnection")}
              </button>
            </div>
          </form>
        )}

        {testResult ? (
          <div className="lb-card mt-5 p-4 text-sm">
            <p className="font-semibold">{t("testSuccess")}</p>
            <p className="mt-2 lb-muted">
              {entityLabel(testResult.site)} · {entityLabel(testResult.list)} ·{" "}
              {testResult.column_count} {t("columns").toLowerCase()}
            </p>
          </div>
        ) : null}

        {preview ? (
          <div className="lb-card mt-5 p-4">
            <p className="font-semibold">{t("previewSuccess")}</p>
            <p className="mt-2 text-sm lb-muted">
              {entityLabel(preview.site)} · {entityLabel(preview.list)}
            </p>
            <h3 className="mt-4 text-sm font-semibold">{t("columns")}</h3>
            <p className="mt-1 text-xs lb-muted">
              {preview.columns.map(entityLabel).join(", ")}
            </p>
            <h3 className="mt-4 text-sm font-semibold">{t("items")}</h3>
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
      </section>

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("connections")}</h2>
        {!canList ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : connections.data?.length ? (
          <div className="mt-4 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
            <table className="lb-table">
              <thead>
                <tr>
                  <th>{t("connectionName")}</th>
                  <th>{t("siteUrl")}</th>
                  <th>{t("listNameOrId")}</th>
                  <th>{t("runStatus")}</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {connections.data.map((connection) => (
                  <tr key={connection.id}>
                    <td className="font-semibold">{connection.name}</td>
                    <td className="text-xs lb-muted">{connection.site_url}</td>
                    <td className="font-mono text-xs">{connection.list_id}</td>
                    <td>
                      <span className="lb-badge">
                        {connection.is_enabled ? t("active") : t("inactive")}
                      </span>
                    </td>
                    <td>
                      <Link
                        to={`/connections/${connection.id}`}
                        className="lb-link text-sm hover:underline"
                      >
                        {t("openDetail")}
                      </Link>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <p className="mt-4 text-sm lb-muted">
            {connections.isPending ? t("loading") : t("noConnections")}
          </p>
        )}
      </section>
    </div>
  );
}

import { useEffect, useState, type FormEvent } from "react";
import { Link, useParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { DeleteConnectionDialog } from "../components/DeleteConnectionDialog";
import { Icon } from "../components/Icon";
import {
  ApiError,
  fetchConnections,
  fetchSavedPreview,
  fetchSchedule,
  fetchSyncJobs,
  fetchSyncRuns,
  fetchSyncState,
  runSync,
  updateConnection,
  updateSchedule,
  type ConnectionPreviewResult,
  type SyncMode,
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

export function ConnectionDetail() {
  const { id = "" } = useParams();
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const queryClient = useQueryClient();
  const permissions = user?.permissions ?? [];
  const canReadLogs = permissions.includes("logs.read");
  const canRunSync = permissions.includes("sync.run");
  const canPause = permissions.includes("sync.pause");
  const canReadConnections = permissions.includes("connections.read");
  const canTestConnections = permissions.includes("connections.test");
  const canEditConnection = permissions.includes("connections.update");

  const connections = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canReadConnections,
  });
  const connection = connections.data?.find((item) => item.id === id);
  const state = useQuery({
    queryKey: ["sync-state", id],
    queryFn: () => fetchSyncState(id),
    enabled: Boolean(id) && canReadLogs,
  });
  const runs = useQuery({
    queryKey: ["sync-runs", id],
    queryFn: () => fetchSyncRuns(id),
    enabled: Boolean(id) && canReadLogs,
  });
  const jobs = useQuery({
    queryKey: ["sync-jobs", id],
    queryFn: () => fetchSyncJobs(id),
    enabled: Boolean(id) && canReadLogs,
  });
  const schedule = useQuery({
    queryKey: ["sync-schedule", id],
    queryFn: () => fetchSchedule(id),
    enabled: Boolean(id) && canReadLogs,
  });
  const stateMissing =
    state.data === null ||
    (state.error instanceof ApiError &&
      state.error.code === "sync_state_not_found");
  const scheduleMissing =
    schedule.data === null ||
    (schedule.error instanceof ApiError &&
      schedule.error.code === "sync_schedule_not_found");

  const [intervalSeconds, setIntervalSeconds] = useState("");
  const [jobType, setJobType] = useState<SyncMode>("full");
  const [isPaused, setIsPaused] = useState(false);
  const [preview, setPreview] = useState<ConnectionPreviewResult | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [editName, setEditName] = useState("");
  const [editUsername, setEditUsername] = useState("");
  const [editPassword, setEditPassword] = useState("");
  const [editError, setEditError] = useState<string | null>(null);

  useEffect(() => {
    if (connection && !editing) {
      setEditName(connection.name);
    }
  }, [connection, editing]);

  useEffect(() => {
    if (schedule.data) {
      setIntervalSeconds(String(schedule.data.interval_seconds));
      setJobType(schedule.data.job_type as SyncMode);
      setIsPaused(schedule.data.is_paused);
    }
  }, [schedule.data]);

  useEffect(() => {
    if (scheduleMissing) {
      setIntervalSeconds("3600");
      setJobType("incremental");
      setIsPaused(true);
    }
  }, [scheduleMissing]);

  async function trigger(mode: SyncMode) {
    setBusy(mode);
    setError(null);
    setNotice(null);
    try {
      await runSync(id, mode, csrfToken);
      setNotice(t("syncStarted"));
      notify(t("syncStarted"), "success");
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["sync-runs", id] }),
        queryClient.invalidateQueries({ queryKey: ["sync-state", id] }),
        queryClient.invalidateQueries({ queryKey: ["sync-jobs", id] }),
      ]);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function saveSchedule(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy("schedule");
    setError(null);
    setNotice(null);
    try {
      const updated = await updateSchedule(
        id,
        {
          interval_seconds: Number(intervalSeconds),
          is_paused: isPaused,
          job_type: jobType,
        },
        csrfToken,
      );
      setIntervalSeconds(String(updated.interval_seconds));
      setJobType(updated.job_type as SyncMode);
      setIsPaused(updated.is_paused);
      setNotice(t("scheduleUpdated"));
      notify(t("scheduleUpdated"), "success");
      await queryClient.invalidateQueries({ queryKey: ["sync-schedule", id] });
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function loadPreview() {
    setBusy("preview");
    setError(null);
    setNotice(null);
    try {
      setPreview(await fetchSavedPreview(id));
      setNotice(t("previewSuccess"));
      notify(t("previewSuccess"), "success");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function saveConnection(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy("edit");
    setEditError(null);
    setError(null);
    setNotice(null);
    try {
      await updateConnection(
        id,
        {
          name: editName.trim(),
          username: editUsername.trim() || undefined,
          password: editPassword || undefined,
        },
        csrfToken,
      );
      setEditUsername("");
      setEditPassword("");
      setEditing(false);
      setNotice(t("connectionUpdated"));
      notify(t("connectionUpdated"), "success");
      await queryClient.invalidateQueries({ queryKey: ["connections"] });
    } catch (caught) {
      setEditError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
            <Link to="/connections" className="lb-link hover:underline">
              {t("connections")}
            </Link>{" "}
            / {t("connectionDetail")}
          </p>
          <div className="mt-2 flex items-center gap-3">
            <span className="lb-page-heading-icon size-10 rounded-xl">
              <Icon name="connections" className="size-5" />
            </span>
            <h1 className="text-2xl font-bold tracking-tight">
              {connection?.name ?? t("connectionDetail")}
            </h1>
          </div>
        </div>
        <div className="flex flex-wrap gap-2">
          {canReadConnections ? (
            <Link to={`/connections/${id}/data`} className="lb-btn">
              <Icon name="database" className="size-4" />
              {t("viewData")}
            </Link>
          ) : null}
          {permissions.includes("schema.manage") ? (
            <Link
              to={`/schema?connection_id=${encodeURIComponent(id)}`}
              className="lb-btn"
            >
              <Icon name="schema" className="size-4" />
              {t("schema")}
            </Link>
          ) : null}
          {connection ? (
            <DeleteConnectionDialog connection={connection} />
          ) : null}
        </div>
      </div>

      {error ? <p className="lb-alert-error">{error}</p> : null}
      {notice ? <p className="lb-alert-ok">{notice}</p> : null}

      <div className="grid gap-4 lg:grid-cols-2">
        <section className="lb-card p-5">
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <Icon
              name="connections"
              className="size-4 text-[var(--lb-accent)]"
            />
            {t("overview")}
          </h2>
          {connection ? (
            <dl className="mt-4 space-y-2 text-sm">
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("siteUrl")}</dt>
                <dd className="break-all text-right">{connection.site_url}</dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("listNameOrId")}</dt>
                <dd className="font-mono text-xs">{connection.list_id}</dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">tenant_id</dt>
                <dd className="font-mono text-xs">
                  {connection.tenant_id ?? "-"}
                </dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("runStatus")}</dt>
                <dd>
                  <span className="lb-badge">
                    {connection.is_enabled ? t("active") : t("inactive")}
                  </span>
                </dd>
              </div>
            </dl>
          ) : connections.isError ? (
            <p className="lb-alert-error mt-4">
              {t("error")}: {errorMessage(connections.error)}
            </p>
          ) : connections.isPending ? (
            <p className="mt-4 text-sm lb-muted">{t("loading")}</p>
          ) : (
            <p className="mt-4 text-sm lb-muted">{t("noConnections")}</p>
          )}
        </section>

        <section className="lb-card p-5">
          <h2 className="flex items-center gap-2 text-sm font-semibold">
            <Icon name="sync" className="size-4 text-[var(--lb-accent)]" />
            {t("state")}
          </h2>
          {!canReadLogs ? (
            <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
          ) : state.isPending ? (
            <p className="mt-4 text-sm lb-muted">{t("loading")}</p>
          ) : state.data ? (
            <dl className="mt-4 space-y-2 text-sm">
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("runStatus")}</dt>
                <dd>{state.data.status}</dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("cursorPresent")}</dt>
                <dd>
                  {state.data.has_cursor ? t("cursorPresent") : t("noCursor")}
                </dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("deltaSupported")}</dt>
                <dd>
                  {state.data.delta_supported === null
                    ? "-"
                    : state.data.delta_supported
                      ? t("active")
                      : t("inactive")}
                </dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="lb-muted">{t("consecutiveFailures")}</dt>
                <dd>{state.data.consecutive_failures}</dd>
              </div>
            </dl>
          ) : stateMissing ? (
            <p className="mt-4 text-sm lb-muted">{t("stateEmpty")}</p>
          ) : (
            <p className="mt-4 text-sm lb-muted">
              {t("error")}: {errorMessage(state.error)}
            </p>
          )}
        </section>
      </div>

      {canEditConnection && connection ? (
        <section className="lb-card p-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 className="flex items-center gap-2 text-sm font-semibold">
              <Icon
                name="connections"
                className="size-4 text-[var(--lb-accent)]"
              />
              {t("editConnection")}
            </h2>
            {!editing ? (
              <button
                type="button"
                onClick={() => {
                  setEditError(null);
                  setEditUsername("");
                  setEditPassword("");
                  setEditing(true);
                }}
                className="lb-btn py-1 text-xs"
              >
                {t("edit")}
              </button>
            ) : null}
          </div>
          {editing ? (
            <form onSubmit={saveConnection} className="mt-4 space-y-4">
              {editError ? <p className="lb-alert-error">{editError}</p> : null}
              <div className="grid gap-4 sm:grid-cols-2">
                <label className="lb-label">
                  {t("connectionName")}
                  <input
                    required
                    value={editName}
                    onChange={(event) => setEditName(event.target.value)}
                    className="lb-input"
                  />
                </label>
                <label className="lb-label">
                  {t("siteUrl")}
                  <input
                    value={connection.site_url}
                    readOnly
                    disabled
                    className="lb-input font-mono text-xs"
                  />
                </label>
                <label className="lb-label">
                  {t("listNameOrId")}
                  <input
                    value={connection.list_id}
                    readOnly
                    disabled
                    className="lb-input font-mono text-xs"
                  />
                </label>
                <label className="lb-label">
                  {t("username")}
                  <input
                    autoComplete="username"
                    value={editUsername}
                    onChange={(event) => setEditUsername(event.target.value)}
                    placeholder={t("leaveBlankToKeep")}
                    className="lb-input"
                  />
                </label>
                <label className="lb-label">
                  {t("password")}
                  <input
                    type="password"
                    autoComplete="new-password"
                    value={editPassword}
                    onChange={(event) => setEditPassword(event.target.value)}
                    placeholder={t("leaveBlankToKeep")}
                    className="lb-input"
                  />
                </label>
              </div>
              <p className="text-xs lb-muted">{t("credentialUpdateHint")}</p>
              <div className="flex flex-wrap gap-3">
                <button
                  type="submit"
                  disabled={busy !== null}
                  className="lb-btn lb-btn-primary"
                >
                  <Icon name="save" className="size-4" />
                  {t("save")}
                </button>
                <button
                  type="button"
                  disabled={busy !== null}
                  onClick={() => {
                    setEditing(false);
                    setEditError(null);
                    setEditUsername("");
                    setEditPassword("");
                  }}
                  className="lb-btn"
                >
                  {t("cancel")}
                </button>
              </div>
            </form>
          ) : (
            <p className="mt-3 text-xs lb-muted">{t("connectionEditHint")}</p>
          )}
        </section>
      ) : null}

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-sm font-semibold">
          <Icon name="sync" className="size-4 text-[var(--lb-accent)]" />
          {t("syncNow")}
        </h2>
        {!canRunSync ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : (
          <div className="mt-4 flex flex-wrap gap-3">
            {(["full", "incremental", "reconcile"] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                disabled={busy !== null}
                onClick={() => void trigger(mode)}
                className="lb-btn lb-btn-primary"
              >
                <Icon
                  name={
                    mode === "full"
                      ? "database"
                      : mode === "incremental"
                        ? "sync"
                        : "checkCircle"
                  }
                  className="size-4"
                />
                {busy === mode
                  ? t("loading")
                  : mode === "full"
                    ? t("fullSync")
                    : mode === "incremental"
                      ? t("incrementalSync")
                      : t("reconcile")}
              </button>
            ))}
          </div>
        )}
      </section>

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-sm font-semibold">
          <Icon name="clock" className="size-4 text-[var(--lb-accent)]" />
          {t("schedule")}
        </h2>
        {!canReadLogs ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : schedule.isPending ? (
          <p className="mt-4 text-sm lb-muted">{t("loading")}</p>
        ) : schedule.data || scheduleMissing ? (
          <form onSubmit={saveSchedule} className="mt-4 space-y-4">
            {scheduleMissing ? (
              <p className="text-xs lb-muted">
                {t("scheduleEmpty")} {t("scheduleEmptyHint")}
              </p>
            ) : null}
            <div className="grid gap-4 sm:grid-cols-3">
              <label className="lb-label">
                {t("intervalSeconds")}
                <input
                  type="number"
                  min={60}
                  required
                  disabled={!canPause || busy !== null}
                  value={intervalSeconds}
                  onChange={(event) => setIntervalSeconds(event.target.value)}
                  className="lb-input"
                />
              </label>
              <label className="lb-label">
                {t("jobType")}
                <select
                  disabled={!canPause || busy !== null}
                  value={jobType}
                  onChange={(event) =>
                    setJobType(event.target.value as SyncMode)
                  }
                  className="lb-input"
                >
                  <option value="full">{t("fullSync")}</option>
                  <option value="incremental">{t("incrementalSync")}</option>
                  <option value="reconcile">{t("reconcile")}</option>
                </select>
              </label>
              <label className="flex items-end gap-2 pb-2 text-sm">
                <input
                  type="checkbox"
                  disabled={!canPause || busy !== null}
                  checked={isPaused}
                  onChange={(event) => setIsPaused(event.target.checked)}
                  className="accent-[var(--lb-accent)]"
                />
                <span>{t("paused")}</span>
              </label>
            </div>
            {canPause ? (
              <button type="submit" disabled={busy !== null} className="lb-btn">
                {t("updateSchedule")}
              </button>
            ) : (
              <p className="text-xs lb-muted">{t("permissionsRequired")}</p>
            )}
          </form>
        ) : (
          <p className="mt-4 text-sm lb-muted">
            {t("error")}: {errorMessage(schedule.error)}
          </p>
        )}
      </section>

      {canTestConnections ? (
        <section className="lb-card p-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 className="text-sm font-semibold">{t("savedPreview")}</h2>
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void loadPreview()}
              className="lb-btn py-1 text-xs"
            >
              {t("loadSavedPreview")}
            </button>
          </div>
          {preview ? (
            <div className="mt-4 text-sm">
              <p className="lb-muted">
                {entityLabel(preview.site)} · {entityLabel(preview.list)}
              </p>
              <p className="mt-2 text-xs lb-muted">
                {t("columns")}: {preview.columns.map(entityLabel).join(", ")}
              </p>
              <p className="mt-2 text-xs lb-muted">
                {t("items")}:{" "}
                {preview.items.map(entityLabel).join(", ") || t("noItems")}
              </p>
            </div>
          ) : null}
        </section>
      ) : null}

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-sm font-semibold">
          <Icon name="clock" className="size-4 text-[var(--lb-accent)]" />
          {t("history")}
        </h2>
        {!canReadLogs ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : runs.data?.length ? (
          <div className="mt-4 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
            <table className="lb-table">
              <thead>
                <tr>
                  <th>{t("startedAt")}</th>
                  <th>{t("runStatus")}</th>
                  <th>{t("jobType")}</th>
                  <th>{t("trigger")}</th>
                  <th>{t("itemsRead")}</th>
                  <th>{t("itemsWritten")}</th>
                  <th>{t("errors")}</th>
                </tr>
              </thead>
              <tbody>
                {runs.data.map((run) => (
                  <tr key={run.id}>
                    <td className="text-xs">{run.started_at}</td>
                    <td>
                      <span className="lb-badge">{run.status}</span>
                    </td>
                    <td className="text-xs">{run.run_type}</td>
                    <td className="text-xs lb-muted">{run.trigger ?? "-"}</td>
                    <td className="text-xs">{run.items_read}</td>
                    <td className="text-xs">{run.items_written}</td>
                    <td className="text-xs">
                      {run.error_code ?? run.errors.length}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <p className="mt-4 text-sm lb-muted">
            {runs.isPending
              ? t("loading")
              : runs.isError
                ? `${t("error")}: ${errorMessage(runs.error)}`
                : t("noRuns")}
          </p>
        )}
      </section>

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-sm font-semibold">
          <Icon name="server" className="size-4 text-[var(--lb-accent)]" />
          {t("jobs")}
        </h2>
        {!canReadLogs ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : jobs.data?.length ? (
          <div className="mt-4 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
            <table className="lb-table">
              <thead>
                <tr>
                  <th>{t("jobType")}</th>
                  <th>{t("runStatus")}</th>
                  <th>{t("attempts")}</th>
                  <th>{t("runAfter")}</th>
                  <th>{t("errors")}</th>
                </tr>
              </thead>
              <tbody>
                {jobs.data.map((job) => (
                  <tr key={job.id}>
                    <td className="text-xs">{job.job_type}</td>
                    <td>
                      <span className="lb-badge">{job.status}</span>
                    </td>
                    <td className="text-xs">
                      {job.attempts}/{job.max_attempts}
                    </td>
                    <td className="text-xs">{job.run_after}</td>
                    <td className="text-xs lb-muted">
                      {job.last_error_code ?? "-"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <p className="mt-4 text-sm lb-muted">
            {jobs.isPending
              ? t("loading")
              : jobs.isError
                ? `${t("error")}: ${errorMessage(jobs.error)}`
                : t("noJobs")}
          </p>
        )}
      </section>
    </div>
  );
}

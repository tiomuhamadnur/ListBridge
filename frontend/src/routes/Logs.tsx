import { useEffect, useState, type FormEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { Icon } from "../components/Icon";
import {
  fetchLogDetail,
  fetchLogs,
  type LogEntry,
  type LogQueryParams,
} from "../lib/api";

type Scope = "user" | "system" | "security";
type Source = "all" | "audit" | "technical";

interface FilterDraft {
  action: string;
  level: string;
  actor: string;
  target_type: string;
  target_id: string;
  correlation_id: string;
  from: string;
  to: string;
  q: string;
}

const emptyFilters: FilterDraft = {
  action: "",
  level: "",
  actor: "",
  target_type: "",
  target_id: "",
  correlation_id: "",
  from: "",
  to: "",
  q: "",
};

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function toIso(value: string): string | undefined {
  if (!value) {
    return undefined;
  }
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? undefined : parsed.toISOString();
}

function formatDateTime(value: string): string {
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? value : parsed.toLocaleString();
}

export function Logs() {
  const { user } = useAuth();
  const { t } = usePreferences();
  const canRead = user?.permissions.includes("audit.read") ?? false;

  const [scope, setScope] = useState<Scope>("user");
  const [source, setSource] = useState<Source>("all");
  const [draft, setDraft] = useState<FilterDraft>(emptyFilters);
  const [applied, setApplied] = useState<FilterDraft>(emptyFilters);
  const [cursors, setCursors] = useState<(string | null)[]>([null]);
  const [cursorIndex, setCursorIndex] = useState(0);
  const [selected, setSelected] = useState<LogEntry | null>(null);

  const cursor = cursors[cursorIndex] ?? null;
  const params: LogQueryParams = {
    scope,
    source: scope === "system" ? source : "all",
    action: applied.action.trim() || undefined,
    level: applied.level || undefined,
    actor: applied.actor.trim() || undefined,
    target_type: applied.target_type.trim() || undefined,
    target_id: applied.target_id.trim() || undefined,
    correlation_id: applied.correlation_id.trim() || undefined,
    from: toIso(applied.from),
    to: toIso(applied.to),
    q: applied.q.trim() || undefined,
    cursor,
    limit: 50,
  };

  const logs = useQuery({
    queryKey: ["audit-logs", scope, source, applied, cursor],
    queryFn: () => fetchLogs(params),
    enabled: canRead,
  });
  const detail = useQuery({
    queryKey: ["audit-log-detail", selected?.kind, selected?.id],
    queryFn: () => fetchLogDetail(selected?.kind ?? "", selected?.id ?? ""),
    enabled: canRead && Boolean(selected),
  });

  useEffect(() => {
    if (!selected) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setSelected(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selected]);

  function resetPaging() {
    setCursors([null]);
    setCursorIndex(0);
  }

  function changeScope(next: Scope) {
    setScope(next);
    resetPaging();
  }

  function changeSource(next: Source) {
    setSource(next);
    resetPaging();
  }

  function applyFilters(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setApplied(draft);
    resetPaging();
  }

  function resetFilters() {
    setDraft(emptyFilters);
    setApplied(emptyFilters);
    resetPaging();
  }

  function nextPage() {
    const next = logs.data?.next_cursor;
    if (!next) {
      return;
    }
    setCursors((current) => [...current.slice(0, cursorIndex + 1), next]);
    setCursorIndex((current) => current + 1);
  }

  const items = logs.data?.items ?? [];

  if (!canRead) {
    return (
      <section className="lb-card p-5">
        <h1 className="text-lg font-semibold">{t("logs")}</h1>
        <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
      </section>
    );
  }

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
          {t("appName")}
        </p>
        <div className="mt-2 flex items-center gap-3">
          <span className="lb-page-heading-icon">
            <Icon name="clock" className="size-5" />
          </span>
          <h1 className="text-2xl font-bold tracking-tight">{t("logs")}</h1>
        </div>
      </div>

      <section className="lb-card p-5">
        <div className="flex flex-wrap gap-2">
          {(
            [
              ["user", t("logUserTab")],
              ["system", t("logSystemTab")],
              ["security", t("logSecurityTab")],
            ] as const
          ).map(([value, label]) => (
            <button
              key={value}
              type="button"
              onClick={() => changeScope(value)}
              className={`lb-btn py-1.5 text-xs ${
                scope === value ? "lb-btn-primary" : ""
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        {scope === "system" ? (
          <div className="mt-4 flex flex-wrap items-center gap-2">
            <span className="text-xs font-semibold lb-muted">
              {t("logSource")}:
            </span>
            {(
              [
                ["all", t("logSourceAll")],
                ["audit", t("logSourceAudit")],
                ["technical", t("logSourceTechnical")],
              ] as const
            ).map(([value, label]) => (
              <button
                key={value}
                type="button"
                onClick={() => changeSource(value)}
                className={`lb-btn py-1 text-xs ${
                  source === value ? "lb-btn-primary" : ""
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        ) : null}

        <form
          onSubmit={applyFilters}
          className="mt-5 grid gap-3 sm:grid-cols-2 lg:grid-cols-4"
        >
          <label className="lb-label">
            {t("logAction")}
            <input
              value={draft.action}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  action: event.target.value,
                }))
              }
              placeholder="connections.updated"
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("logLevel")}
            <select
              value={draft.level}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  level: event.target.value,
                }))
              }
              className="lb-input"
            >
              <option value="">{t("logSourceAll")}</option>
              <option value="trace">trace</option>
              <option value="debug">debug</option>
              <option value="info">info</option>
              <option value="warn">warn</option>
              <option value="error">error</option>
            </select>
          </label>
          <label className="lb-label">
            {t("logActor")}
            <input
              value={draft.actor}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  actor: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("logTargetType")}
            <input
              value={draft.target_type}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  target_type: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("logTargetId")}
            <input
              value={draft.target_id}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  target_id: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("logCorrelation")}
            <input
              value={draft.correlation_id}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  correlation_id: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("logFrom")}
            <input
              type="datetime-local"
              value={draft.from}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  from: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("logTo")}
            <input
              type="datetime-local"
              value={draft.to}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  to: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <label className="lb-label lg:col-span-2">
            {t("logSearch")}
            <input
              value={draft.q}
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  q: event.target.value,
                }))
              }
              className="lb-input"
            />
          </label>
          <div className="flex items-end gap-2 lg:col-span-2">
            <button type="submit" className="lb-btn lb-btn-primary">
              {t("logApply")}
            </button>
            <button type="button" onClick={resetFilters} className="lb-btn">
              {t("logReset")}
            </button>
          </div>
        </form>
      </section>

      <section className="lb-card p-5">
        {logs.isPending ? (
          <p className="text-sm lb-muted">{t("loading")}</p>
        ) : logs.isError ? (
          <p className="lb-alert-error">
            {t("error")}: {errorMessage(logs.error)}
          </p>
        ) : items.length === 0 ? (
          <p className="text-sm lb-muted">{t("logNoEntries")}</p>
        ) : (
          <>
            <div className="overflow-x-auto rounded-xl border border-[var(--lb-border)]">
              <table className="lb-table">
                <thead>
                  <tr>
                    <th>{t("logTime")}</th>
                    <th>{t("logLevel")}</th>
                    <th>{t("logActor")}</th>
                    <th>{t("logAction")}</th>
                    <th>{t("logTarget")}</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {items.map((item) => (
                    <tr key={`${item.kind}-${item.id}`}>
                      <td className="whitespace-nowrap text-xs">
                        {formatDateTime(item.created_at)}
                      </td>
                      <td>
                        <span className="lb-badge">{item.level}</span>
                      </td>
                      <td className="text-xs">{item.actor ?? "-"}</td>
                      <td className="text-xs">
                        <span className="mr-1 lb-badge">
                          {item.kind === "technical"
                            ? t("logTechnical")
                            : t("logAudit")}
                        </span>
                        <span className="font-mono">
                          {item.action ?? item.message ?? "-"}
                        </span>
                      </td>
                      <td className="text-xs lb-muted">
                        {item.kind === "technical"
                          ? [item.source, item.component]
                              .filter(Boolean)
                              .join(" · ") || "-"
                          : [item.target_type, item.target_id]
                              .filter(Boolean)
                              .join(" · ") || "-"}
                      </td>
                      <td>
                        <button
                          type="button"
                          onClick={() => setSelected(item)}
                          className="lb-btn py-1 text-xs"
                        >
                          {t("logDetail")}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="mt-4 flex items-center justify-between gap-3">
              <button
                type="button"
                onClick={() =>
                  setCursorIndex((current) => Math.max(0, current - 1))
                }
                disabled={cursorIndex === 0}
                className="lb-btn py-1 text-xs"
              >
                {t("previous")}
              </button>
              <button
                type="button"
                onClick={nextPage}
                disabled={!logs.data?.next_cursor}
                className="lb-btn py-1 text-xs"
              >
                {t("nextPage")}
              </button>
            </div>
          </>
        )}
      </section>

      {selected ? (
        <div
          className="fixed inset-0 z-50 flex justify-end bg-black/40"
          role="dialog"
          aria-modal="true"
          aria-label={t("logDetailTitle")}
        >
          <div className="h-full w-full max-w-2xl overflow-y-auto bg-[var(--lb-surface)] p-5 shadow-xl">
            <div className="flex items-center justify-between gap-3">
              <h2 className="text-lg font-semibold">{t("logDetailTitle")}</h2>
              <button
                type="button"
                onClick={() => setSelected(null)}
                className="lb-btn py-1 text-xs"
              >
                {t("logClose")}
              </button>
            </div>
            {detail.isPending ? (
              <p className="mt-4 text-sm lb-muted">{t("loading")}</p>
            ) : detail.isError ? (
              <p className="lb-alert-error mt-4">
                {t("error")}: {errorMessage(detail.error)}
              </p>
            ) : detail.data ? (
              <>
                <dl className="mt-4 space-y-2 text-sm">
                  <div className="flex justify-between gap-3">
                    <dt className="lb-muted">{t("logTime")}</dt>
                    <dd>{formatDateTime(detail.data.created_at)}</dd>
                  </div>
                  <div className="flex justify-between gap-3">
                    <dt className="lb-muted">{t("logSource")}</dt>
                    <dd>
                      {detail.data.kind === "technical"
                        ? `${detail.data.source ?? "-"} / ${detail.data.component ?? "-"}`
                        : detail.data.scope}
                    </dd>
                  </div>
                  {detail.data.actor || detail.data.target_id ? (
                    <div className="flex justify-between gap-3">
                      <dt className="lb-muted">{t("logActor")}</dt>
                      <dd>
                        {detail.data.actor ?? detail.data.target_id ?? "-"}
                      </dd>
                    </div>
                  ) : null}
                  <div className="flex justify-between gap-3">
                    <dt className="lb-muted">{t("logCorrelation")}</dt>
                    <dd className="font-mono text-xs">
                      {detail.data.correlation_id ?? "-"}
                    </dd>
                  </div>
                </dl>
                <h3 className="mt-5 text-sm font-semibold">
                  {t("logDetails")}
                </h3>
                <pre className="mt-2 overflow-x-auto rounded-xl border border-[var(--lb-border)] bg-[var(--lb-bg)] p-4 text-xs">
                  {JSON.stringify(
                    detail.data.details ?? detail.data.fields ?? {},
                    null,
                    2,
                  )}
                </pre>
              </>
            ) : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}

import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "./Icon";
import {
  fetchRetention,
  runHousekeeping,
  updateRetention,
  type HousekeepingReport,
  type RetentionSettings as RetentionValues,
} from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

const defaults: RetentionValues = {
  audit_days: 90,
  notification_days: 30,
  sync_days: 30,
  session_days: 30,
  system_log_days: 14,
};

export function RetentionSettings() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const queryClient = useQueryClient();
  const canManage = user?.permissions.includes("settings.manage") ?? false;
  const retention = useQuery({
    queryKey: ["retention"],
    queryFn: fetchRetention,
    enabled: canManage,
  });
  const [values, setValues] = useState<RetentionValues>(defaults);
  const [busy, setBusy] = useState<"save" | "run" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [report, setReport] = useState<HousekeepingReport | null>(null);

  useEffect(() => {
    if (retention.data) {
      setValues(retention.data);
    }
  }, [retention.data]);

  async function save() {
    if (!retention.isSuccess) {
      return;
    }
    setBusy("save");
    setError(null);
    setNotice(null);
    try {
      await updateRetention(values, csrfToken);
      setNotice(t("retentionSaved"));
      notify(t("retentionSaved"), "success");
      await queryClient.invalidateQueries({ queryKey: ["retention"] });
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function run() {
    setBusy("run");
    setError(null);
    setNotice(null);
    try {
      const result = await runHousekeeping(csrfToken);
      setReport(result.report);
      setNotice(
        result.skipped ? t("housekeepingSkipped") : t("housekeepingDone"),
      );
      notify(
        result.skipped ? t("housekeepingSkipped") : t("housekeepingDone"),
        result.skipped ? "info" : "success",
      );
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  if (!canManage) {
    return (
      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("retention")}</h2>
        <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
      </section>
    );
  }

  const fields: { key: keyof RetentionValues; label: string }[] = [
    { key: "audit_days", label: t("auditRetentionDays") },
    { key: "notification_days", label: t("notificationRetentionDays") },
    { key: "sync_days", label: t("syncRetentionDays") },
    { key: "session_days", label: t("sessionRetentionDays") },
    { key: "system_log_days", label: t("systemLogRetentionDays") },
  ];

  return (
    <section className="lb-card p-5">
      <h2 className="text-lg font-semibold">{t("retention")}</h2>
      {error ? <p className="lb-alert-error mt-4">{error}</p> : null}
      {notice ? <p className="lb-alert-ok mt-4">{notice}</p> : null}
      {retention.isError ? (
        <p className="lb-alert-error mt-4">
          {t("error")}: {errorMessage(retention.error)}
        </p>
      ) : null}
      {report ? (
        <p className="mt-3 text-xs lb-muted">
          audit_logs_deleted: {report.audit_logs_deleted} ·
          notification_events_deleted: {report.notification_events_deleted} ·
          sync_runs_deleted: {report.sync_runs_deleted} · sync_jobs_deleted:{" "}
          {report.sync_jobs_deleted} · schema_changes_deleted:{" "}
          {report.schema_changes_deleted} · system_logs_deleted:{" "}
          {report.system_logs_deleted} · stale_runs_failed:{" "}
          {report.stale_runs_failed} · sessions_deleted:{" "}
          {report.sessions_deleted}
        </p>
      ) : null}
      <div className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
        {fields.map((field) => (
          <label key={field.key} className="lb-label">
            {field.label}
            <input
              type="number"
              min={1}
              max={3650}
              disabled={busy !== null || !retention.isSuccess}
              value={values[field.key]}
              onChange={(event) =>
                setValues((current) => ({
                  ...current,
                  [field.key]: Number(event.target.value),
                }))
              }
              className="lb-input"
            />
          </label>
        ))}
      </div>
      <p className="mt-3 text-xs lb-muted">{t("retentionHint")}</p>
      <div className="mt-4 flex flex-wrap gap-2">
        <button
          type="button"
          onClick={() => void save()}
          disabled={busy !== null || !retention.isSuccess}
          className="lb-btn lb-btn-primary"
        >
          <Icon name="save" className="size-4" />
          {busy === "save" ? t("loading") : t("saveRetention")}
        </button>
        <button
          type="button"
          onClick={() => void run()}
          disabled={busy !== null}
          className="lb-btn"
        >
          <Icon name="clock" className="size-4" />
          {busy === "run" ? t("loading") : t("runHousekeeping")}
        </button>
      </div>
    </section>
  );
}

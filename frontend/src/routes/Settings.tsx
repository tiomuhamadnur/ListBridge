import { useEffect, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "../components/Icon";
import { BackupSettings } from "../components/BackupSettings";
import { NotificationChannels } from "../components/NotificationChannels";
import { RetentionSettings } from "../components/RetentionSettings";
import {
  fetchLive,
  fetchMaintenance,
  fetchReady,
  updateMaintenance,
} from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

export function Settings() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const queryClient = useQueryClient();
  const canManageSettings =
    user?.permissions.includes("settings.manage") ?? false;

  const maintenance = useQuery({
    queryKey: ["maintenance"],
    queryFn: fetchMaintenance,
    enabled: canManageSettings,
  });
  const live = useQuery({ queryKey: ["health", "live"], queryFn: fetchLive });
  const ready = useQuery({
    queryKey: ["health", "ready"],
    queryFn: fetchReady,
  });

  const [enabled, setEnabled] = useState(false);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    if (maintenance.data) {
      setEnabled(maintenance.data.enabled);
      setReason(maintenance.data.reason ?? "");
    }
  }, [maintenance.data]);

  async function saveMaintenance(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!maintenance.isSuccess) {
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await updateMaintenance(
        { enabled, reason: reason.trim() || null },
        csrfToken,
      );
      setNotice(t("settingsSaved"));
      notify(t("settingsSaved"), "success");
      await queryClient.invalidateQueries({ queryKey: ["maintenance"] });
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
          {t("appName")}
        </p>
        <div className="mt-2 flex items-center gap-3">
          <span className="lb-page-heading-icon">
            <Icon name="settings" className="size-5" />
          </span>
          <h1 className="text-2xl font-bold tracking-tight">{t("settings")}</h1>
        </div>
      </div>

      {error ? <p className="lb-alert-error">{error}</p> : null}
      {notice ? <p className="lb-alert-ok">{notice}</p> : null}

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-lg font-semibold">
          <Icon name="server" className="size-5 text-[var(--lb-accent)]" />
          {t("health")}
        </h2>
        <dl className="mt-4 space-y-2 text-sm">
          <div className="flex justify-between gap-3">
            <dt className="lb-muted">{t("live")}</dt>
            <dd>{live.isPending ? t("loading") : (live.data ?? t("error"))}</dd>
          </div>
          <div className="flex justify-between gap-3">
            <dt className="lb-muted">{t("ready")}</dt>
            <dd>
              {ready.isPending
                ? t("loading")
                : `${ready.data?.status ?? t("error")} (${ready.data?.database ?? "-"})`}
            </dd>
          </div>
        </dl>
      </section>

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-lg font-semibold">
          <Icon name="shield" className="size-5 text-[var(--lb-accent)]" />
          {t("maintenanceMode")}
        </h2>
        {!canManageSettings ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : maintenance.isPending ? (
          <p className="mt-4 text-sm lb-muted">{t("loading")}</p>
        ) : maintenance.isError ? (
          <p className="mt-4 text-sm lb-alert-error">
            {t("error")}: {errorMessage(maintenance.error)}
          </p>
        ) : (
          <form onSubmit={saveMaintenance} className="mt-4 space-y-4">
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                checked={enabled}
                disabled={busy || !maintenance.isSuccess}
                onChange={(event) => setEnabled(event.target.checked)}
                className="accent-[var(--lb-accent)]"
              />
              <span>{t("enableMaintenance")}</span>
            </label>
            <label className="lb-label">
              {t("maintenanceReasonLabel")}
              <input
                value={reason}
                disabled={busy || !maintenance.isSuccess}
                onChange={(event) => setReason(event.target.value)}
                className="lb-input"
              />
            </label>
            <button
              type="submit"
              disabled={busy || !maintenance.isSuccess}
              className="lb-btn lb-btn-primary"
            >
              <Icon name="save" className="size-4" />
              {t("save")}
            </button>
          </form>
        )}
      </section>

      <NotificationChannels />

      <RetentionSettings />

      <BackupSettings />
    </div>
  );
}

import { useEffect, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { PreferenceControls } from "../components/PreferenceControls";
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
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await updateMaintenance(
        { enabled, reason: reason.trim() || null },
        csrfToken,
      );
      setNotice(t("settingsSaved"));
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
        <h1 className="mt-2 text-2xl font-bold">{t("settings")}</h1>
      </div>

      {error ? <p className="lb-alert-error">{error}</p> : null}
      {notice ? <p className="lb-alert-ok">{notice}</p> : null}

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">
          {t("language")} &amp; {t("theme")}
        </h2>
        <div className="mt-4">
          <PreferenceControls />
        </div>
      </section>

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("health")}</h2>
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
        <h2 className="text-lg font-semibold">{t("maintenanceMode")}</h2>
        {!canManageSettings ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : (
          <form onSubmit={saveMaintenance} className="mt-4 space-y-4">
            <label className="flex items-center gap-2 text-sm">
              <input
                type="checkbox"
                checked={enabled}
                disabled={busy}
                onChange={(event) => setEnabled(event.target.checked)}
                className="accent-[var(--lb-accent)]"
              />
              <span>{t("enableMaintenance")}</span>
            </label>
            <label className="lb-label">
              {t("maintenanceReasonLabel")}
              <input
                value={reason}
                disabled={busy}
                onChange={(event) => setReason(event.target.value)}
                className="lb-input"
              />
            </label>
            <button
              type="submit"
              disabled={busy}
              className="lb-btn lb-btn-primary"
            >
              {t("save")}
            </button>
          </form>
        )}
      </section>

      <NotificationChannels />

      <RetentionSettings />

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("backup")}</h2>
        <p className="mt-4 text-sm lb-muted">{t("backupPhaseNote")}</p>
      </section>
    </div>
  );
}

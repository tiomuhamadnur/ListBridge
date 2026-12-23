import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "./Icon";
import { createBackup, fetchBackups, type BackupSummary } from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function formatSize(bytes: number | null): string {
  if (bytes === null) {
    return "-";
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function BackupSettings() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const queryClient = useQueryClient();
  const canCreate = user?.permissions.includes("backup.create") ?? false;
  const canDownload = user?.permissions.includes("backup.download") ?? false;
  const canList = canCreate || canDownload;

  const backups = useQuery({
    queryKey: ["backups"],
    queryFn: fetchBackups,
    enabled: canList,
    refetchInterval: (query) =>
      query.state.data?.some((item: BackupSummary) => item.status === "running")
        ? 3000
        : false,
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function start() {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await createBackup(csrfToken);
      setNotice(t("backupCreated"));
      notify(t("backupCreated"), "success");
      await queryClient.invalidateQueries({ queryKey: ["backups"] });
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="lb-card p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-semibold">
          <Icon name="database" className="size-5 text-[var(--lb-accent)]" />
          {t("backup")}
        </h2>
        {canCreate ? (
          <button
            type="button"
            onClick={() => void start()}
            disabled={busy}
            className="lb-btn lb-btn-primary"
          >
            <Icon name="database" className="size-4" />
            {busy ? t("backupRunning") : t("createBackup")}
          </button>
        ) : null}
      </div>
      {error ? <p className="lb-alert-error mt-4">{error}</p> : null}
      {notice ? <p className="lb-alert-ok mt-4">{notice}</p> : null}
      <p className="mt-3 text-xs lb-muted">{t("backupKeyNote")}</p>
      <p className="mt-1 text-xs lb-muted">{t("backupRestoreHint")}</p>

      {!canList ? (
        <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
      ) : backups.data?.length ? (
        <div className="mt-4 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
          <table className="lb-table">
            <thead>
              <tr>
                <th>{t("startedAt")}</th>
                <th>{t("backupFileName")}</th>
                <th>{t("backupSize")}</th>
                <th>{t("backupStatus")}</th>
                <th>{t("backupChecksum")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {backups.data.map((backup) => (
                <tr key={backup.id}>
                  <td className="text-xs">{backup.created_at}</td>
                  <td className="font-mono text-xs">{backup.file_name}</td>
                  <td className="text-xs">{formatSize(backup.size_bytes)}</td>
                  <td>
                    <span className="lb-badge">{backup.status}</span>
                  </td>
                  <td
                    className="max-w-48 truncate font-mono text-xs"
                    title={backup.checksum_sha256 ?? ""}
                  >
                    {backup.checksum_sha256 ?? "-"}
                  </td>
                  <td>
                    {canDownload && backup.status === "completed" ? (
                      <a
                        href={`/api/backups/${backup.id}/download`}
                        className="lb-link text-sm hover:underline"
                      >
                        <Icon name="download" className="mr-1 inline size-4" />
                        {t("downloadBackup")}
                      </a>
                    ) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <p className="mt-4 text-sm lb-muted">
          {backups.isPending
            ? t("loading")
            : backups.isError
              ? `${t("error")}: ${errorMessage(backups.error)}`
              : t("noBackups")}
        </p>
      )}
    </section>
  );
}

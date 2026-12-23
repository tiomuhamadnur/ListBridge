import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { AddListWizard } from "../components/AddListWizard";
import { Icon } from "../components/Icon";
import { fetchConnections } from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

export function Connections() {
  const { user } = useAuth();
  const { t } = usePreferences();
  const permissions = user?.permissions ?? [];
  const canList = permissions.includes("connections.read");

  const connections = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canList,
  });

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-4">
          <span className="lb-page-heading-icon">
            <Icon name="connections" className="size-5" />
          </span>
          <div>
            <p className="text-xs font-semibold uppercase tracking-[0.16em] text-[var(--lb-accent)]">
              {t("appName")}
            </p>
            <h1 className="mt-1 text-2xl font-bold tracking-tight sm:text-3xl">
              {t("connections")}
            </h1>
            <p className="mt-1 text-sm lb-muted">{t("connectionSubtitle")}</p>
          </div>
        </div>
        <AddListWizard />
      </div>

      <section className="lb-card overflow-hidden">
        <div className="flex items-center justify-between gap-3 border-b border-[var(--lb-border)] px-5 py-4 sm:px-6">
          <div>
            <h2 className="text-base font-semibold">{t("connectedLists")}</h2>
            <p className="mt-1 text-xs lb-muted">
              {connections.data?.length ?? 0} {t("connections").toLowerCase()}
            </p>
          </div>
          <Icon name="database" className="size-5 lb-muted" />
        </div>
        {!canList ? (
          <p className="p-6 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : connections.isError ? (
          <p className="m-5 lb-alert-error">
            {t("error")}: {errorMessage(connections.error)}
          </p>
        ) : connections.data?.length ? (
          <div className="overflow-x-auto">
            <table className="lb-table">
              <thead>
                <tr>
                  <th>{t("connectionName")}</th>
                  <th>{t("siteUrl")}</th>
                  <th>{t("listNameOrId")}</th>
                  <th>{t("runStatus")}</th>
                </tr>
              </thead>
              <tbody>
                {connections.data.map((connection) => (
                  <tr key={connection.id}>
                    <td>
                      <Link
                        to={`/connections/${connection.id}`}
                        className="lb-connection-link"
                        aria-label={`${connection.name} — ${t("openDetail")}`}
                      >
                        <span>{connection.name}</span>
                        <Icon name="arrowRight" className="size-4" />
                      </Link>
                    </td>
                    <td className="max-w-xs break-all text-xs lb-muted">
                      {connection.site_url}
                    </td>
                    <td className="font-mono text-xs">{connection.list_id}</td>
                    <td>
                      <span
                        className={`lb-badge ${connection.is_enabled ? "lb-badge-ok" : ""}`}
                      >
                        {connection.is_enabled ? t("active") : t("inactive")}
                      </span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="flex flex-col items-center px-6 py-12 text-center">
            <span className="lb-brand-mark size-12 rounded-2xl">
              <Icon
                name={connections.isPending ? "sync" : "connections"}
                className="size-5"
              />
            </span>
            <p className="mt-4 text-sm font-semibold">
              {connections.isPending ? t("loading") : t("noConnections")}
            </p>
            {!connections.isPending ? (
              <p className="mt-1 max-w-md text-sm lb-muted">
                {t("connectionSubtitle")}
              </p>
            ) : null}
          </div>
        )}
      </section>
    </div>
  );
}

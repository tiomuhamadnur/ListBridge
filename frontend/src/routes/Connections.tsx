import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { AddListWizard } from "../components/AddListWizard";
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
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
            {t("appName")}
          </p>
          <h1 className="mt-2 text-2xl font-bold">{t("connections")}</h1>
        </div>
        <AddListWizard />
      </div>

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("connections")}</h2>
        {!canList ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : connections.isError ? (
          <p className="lb-alert-error mt-4">
            {t("error")}: {errorMessage(connections.error)}
          </p>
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
                      <div className="flex flex-wrap gap-3">
                        <Link
                          to={`/connections/${connection.id}`}
                          className="lb-link text-sm hover:underline"
                        >
                          {t("openDetail")}
                        </Link>
                        <Link
                          to={`/connections/${connection.id}/data`}
                          className="lb-link text-sm hover:underline"
                        >
                          {t("viewData")}
                        </Link>
                      </div>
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

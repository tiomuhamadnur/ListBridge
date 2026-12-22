import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import {
  fetchConnections,
  fetchLive,
  fetchMaintenance,
  fetchReady,
} from "../lib/api";

export function Home() {
  const { user } = useAuth();
  const { t } = usePreferences();
  const permissions = user?.permissions ?? [];
  const canReadConnections = permissions.includes("connections.read");
  const canManageSettings = permissions.includes("settings.manage");

  const live = useQuery({ queryKey: ["health", "live"], queryFn: fetchLive });
  const ready = useQuery({
    queryKey: ["health", "ready"],
    queryFn: fetchReady,
  });
  const maintenance = useQuery({
    queryKey: ["maintenance"],
    queryFn: fetchMaintenance,
    enabled: canManageSettings,
  });
  const connections = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canReadConnections,
  });

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
          {t("appName")}
        </p>
        <h1 className="mt-2 text-2xl font-bold">{t("dashboard")}</h1>
        <p className="mt-1 text-sm lb-muted">
          {user?.email} · {permissions.length} {t("permissions").toLowerCase()}
        </p>
      </div>

      {maintenance.data?.enabled ? (
        <div className="lb-alert-warn">
          <strong>{t("maintenanceActive")}</strong>
          {maintenance.data.reason ? ` — ${maintenance.data.reason}` : ""}
        </div>
      ) : null}

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
        <section className="lb-card p-5">
          <h2 className="text-sm font-semibold">{t("health")}</h2>
          <dl className="mt-4 space-y-2 text-sm">
            <div className="flex justify-between gap-2">
              <dt className="lb-muted">{t("live")}</dt>
              <dd>
                {live.isPending ? t("loading") : (live.data ?? t("error"))}
              </dd>
            </div>
            <div className="flex justify-between gap-2">
              <dt className="lb-muted">{t("ready")}</dt>
              <dd>
                {ready.isPending
                  ? t("loading")
                  : (ready.data?.status ?? t("error"))}
              </dd>
            </div>
          </dl>
        </section>

        <section className="lb-card p-5">
          <h2 className="text-sm font-semibold">{t("connections")}</h2>
          <p className="mt-4 text-3xl font-bold">
            {connections.isPending
              ? "…"
              : connections.isError
                ? t("error")
                : (connections.data?.length ?? 0)}
          </p>
          <p className="mt-2 text-xs lb-muted">{t("tagline")}</p>
        </section>

        <section className="lb-card p-5">
          <h2 className="text-sm font-semibold">{t("maintenanceMode")}</h2>
          <p className="mt-4 text-lg font-semibold">
            {canManageSettings
              ? maintenance.isPending
                ? t("loading")
                : maintenance.data?.enabled
                  ? t("active")
                  : t("inactive")
              : t("permissionsRequired")}
          </p>
        </section>
      </div>

      <section className="lb-card p-5">
        <h2 className="text-sm font-semibold">{t("connections")}</h2>
        {canReadConnections ? (
          connections.data?.length ? (
            <ul className="mt-4 grid gap-3 md:grid-cols-2">
              {connections.data.map((connection) => (
                <li
                  key={connection.id}
                  className="rounded-lg border border-[var(--lb-border)] p-4"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-semibold">{connection.name}</span>
                    <span className="lb-badge">
                      {connection.is_enabled ? t("active") : t("inactive")}
                    </span>
                  </div>
                  <p className="mt-1 text-xs lb-muted">
                    {connection.site_url} · {connection.list_id}
                  </p>
                  <Link
                    to={`/connections/${connection.id}`}
                    className="lb-link mt-3 inline-block text-sm hover:underline"
                  >
                    {t("openDetail")}
                  </Link>
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-4 text-sm lb-muted">
              {connections.isPending ? t("loading") : t("noConnections")}
            </p>
          )
        ) : (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        )}
      </section>

      <div className="flex flex-wrap gap-3">
        {permissions.includes("connections.create") ? (
          <Link to="/connections" className="lb-btn lb-btn-primary">
            {t("addList")}
          </Link>
        ) : null}
        {permissions.includes("schema.manage") ? (
          <Link to="/schema" className="lb-btn">
            {t("schema")}
          </Link>
        ) : null}
        {permissions.includes("users.manage") ? (
          <Link to="/admin/users" className="lb-btn">
            {t("users")}
          </Link>
        ) : null}
        <Link to="/settings" className="lb-btn">
          {t("settings")}
        </Link>
      </div>
    </div>
  );
}

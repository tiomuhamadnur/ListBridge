import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { Icon, type IconName } from "../components/Icon";
import {
  fetchConnections,
  fetchLive,
  fetchMaintenance,
  fetchReady,
  fetchVersion,
} from "../lib/api";

function MetricCard({
  icon,
  title,
  value,
  detail,
  to,
  tone = "accent",
}: {
  icon: IconName;
  title: string;
  value: string;
  detail?: string;
  to?: string;
  tone?: "accent" | "success" | "warn";
}) {
  const body = (
    <>
      <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider lb-muted">
        <span
          className={`grid size-8 place-items-center rounded-lg ${
            tone === "success"
              ? "bg-emerald-500/15 text-emerald-500"
              : tone === "warn"
                ? "bg-amber-500/15 text-amber-500"
                : "bg-[color-mix(in_srgb,var(--lb-accent)_16%,transparent)] text-[var(--lb-accent)]"
          }`}
        >
          <Icon name={icon} className="size-4" />
        </span>
        {title}
      </div>
      <p className="lb-metric-value">{value}</p>
      {detail ? <p className="lb-metric-label">{detail}</p> : null}
    </>
  );
  return to ? (
    <Link to={to} className="lb-metric-card block">
      {body}
    </Link>
  ) : (
    <section className="lb-metric-card">{body}</section>
  );
}

export function Home() {
  const { user } = useAuth();
  const { t } = usePreferences();
  const permissions = user?.permissions ?? [];
  const canReadConnections = permissions.includes("connections.read");
  const canManageSettings = permissions.includes("settings.manage");
  const isAdministrator = permissions.some((permission) =>
    ["users.manage", "roles.manage", "settings.manage"].includes(permission),
  );
  const roleLabel = user?.is_superadmin
    ? t("superadmin")
    : isAdministrator
      ? t("administrator")
      : t("operator");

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
  const version = useQuery({ queryKey: ["version"], queryFn: fetchVersion });

  const allConnections = connections.data ?? [];
  const activeConnections = allConnections.filter(
    (connection) => connection.is_enabled,
  ).length;
  const healthy = live.data === "ok" && ready.data?.status === "ready";

  return (
    <div className="space-y-6">
      <div className="lb-card relative overflow-hidden p-5 sm:p-7">
        <div className="absolute -right-16 -top-16 size-56 rounded-full bg-[color-mix(in_srgb,var(--lb-accent)_14%,transparent)]" />
        <div className="relative">
          <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
            {t("appName")}
          </p>
          <div className="mt-2 flex items-center gap-3">
            <span className="lb-page-heading-icon">
              <Icon name="dashboard" className="size-5" />
            </span>
            <h1 className="text-2xl font-bold tracking-tight">
              {t("dashboard")}
            </h1>
          </div>
          <p className="mt-2 text-sm lb-muted">
            {t("welcomeBack")} {user?.email?.split("@")[0]} · v
            {version.data?.current_version ?? "…"}
          </p>
        </div>
      </div>

      {version.data?.update_available ? (
        <div className="lb-alert-warn">
          <strong>{t("updateAvailable")}</strong>:{" "}
          {version.data.current_version} → {version.data.latest_version}
          <p className="mt-1 text-xs">{t("manualUpdateHint")}</p>
          {version.data.release_url ? (
            <a
              href={version.data.release_url}
              target="_blank"
              rel="noreferrer"
              className="lb-link mt-1 inline-block text-xs hover:underline"
            >
              {t("releaseNotes")}
            </a>
          ) : null}
        </div>
      ) : null}

      {maintenance.data?.enabled ? (
        <div className="lb-alert-warn">
          <strong>{t("maintenanceActive")}</strong>
          {maintenance.data.reason ? ` — ${maintenance.data.reason}` : ""}
        </div>
      ) : null}

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        {canReadConnections ? (
          <MetricCard
            icon="connections"
            title={t("connections")}
            value={
              connections.isPending
                ? "…"
                : connections.isError
                  ? t("error")
                  : String(allConnections.length)
            }
            detail={`${activeConnections} ${t("activeConnections").toLowerCase()}`}
            to="/connections"
          />
        ) : null}

        <MetricCard
          icon="server"
          title={t("health")}
          value={
            live.isPending || ready.isPending
              ? "…"
              : healthy
                ? t("active")
                : t("inactive")
          }
          detail={`${t("live")}: ${live.data ?? "-"} · ${t("ready")}: ${ready.data?.status ?? "-"}`}
          tone={healthy ? "success" : "warn"}
        />

        <MetricCard
          icon="shield"
          title={t("yourAccess")}
          value={roleLabel}
          detail={`${permissions.length} ${t("permissions").toLowerCase()}`}
        />

        {canManageSettings ? (
          <MetricCard
            icon="settings"
            title={t("maintenanceMode")}
            value={
              maintenance.isPending
                ? "…"
                : maintenance.data?.enabled
                  ? t("active")
                  : t("inactive")
            }
            detail={t("settings")}
            to="/settings"
            tone={maintenance.data?.enabled ? "warn" : "success"}
          />
        ) : (
          <MetricCard
            icon="server"
            title={t("currentVersion")}
            value={version.data?.current_version ?? "…"}
            detail={
              version.data?.update_available ? t("updateAvailable") : t("live")
            }
          />
        )}
      </div>
    </div>
  );
}

import { useState } from "react";
import { NavLink, Outlet } from "react-router-dom";
import { useAuth } from "./AuthProvider";
import { usePreferences } from "./PreferencesProvider";
import { PreferenceControls } from "../components/PreferenceControls";

export function Layout() {
  const { user, logout } = useAuth();
  const { t } = usePreferences();
  const [menuOpen, setMenuOpen] = useState(false);
  const permissions = user?.permissions ?? [];

  const links = [
    {
      to: "/",
      label: t("dashboard"),
      show: permissions.includes("dashboard.read"),
    },
    {
      to: "/connections",
      label: t("connections"),
      show: permissions.includes("connections.read"),
    },
    {
      to: "/schema",
      label: t("schema"),
      show: permissions.includes("schema.manage"),
    },
    {
      to: "/admin/users",
      label: t("users"),
      show:
        permissions.includes("users.manage") ||
        permissions.includes("roles.manage"),
    },
    { to: "/settings", label: t("settings"), show: true },
  ].filter((link) => link.show);

  return (
    <div className="lb-page flex flex-col lg:flex-row">
      <header className="flex items-center justify-between gap-3 border-b border-[var(--lb-border)] bg-[var(--lb-surface)] px-4 py-3 lg:hidden">
        <div>
          <p className="text-sm font-bold tracking-wide text-[var(--lb-accent)]">
            {t("appName")}
          </p>
          <p className="text-xs lb-muted">{t("tagline")}</p>
        </div>
        <button
          type="button"
          className="lb-btn py-1 text-xs"
          onClick={() => setMenuOpen((open) => !open)}
        >
          {menuOpen ? t("cancel") : t("dashboard")}
        </button>
      </header>

      {menuOpen ? (
        <nav className="border-b border-[var(--lb-border)] bg-[var(--lb-surface)] p-3 lg:hidden">
          {links.map((link) => (
            <NavLink
              key={link.to}
              to={link.to}
              end={link.to === "/"}
              onClick={() => setMenuOpen(false)}
              className={({ isActive }) =>
                `lb-nav-item ${isActive ? "lb-nav-item-active" : ""}`
              }
            >
              {link.label}
            </NavLink>
          ))}
        </nav>
      ) : null}

      <aside className="hidden w-60 shrink-0 border-r border-[var(--lb-border)] bg-[var(--lb-surface)] p-4 lg:block">
        <div className="px-2">
          <p className="text-lg font-bold tracking-wide text-[var(--lb-accent)]">
            {t("appName")}
          </p>
          <p className="mt-1 text-xs lb-muted">{t("tagline")}</p>
        </div>
        <nav className="mt-6 space-y-1">
          {links.map((link) => (
            <NavLink
              key={link.to}
              to={link.to}
              end={link.to === "/"}
              className={({ isActive }) =>
                `lb-nav-item ${isActive ? "lb-nav-item-active" : ""}`
              }
            >
              {link.label}
            </NavLink>
          ))}
        </nav>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--lb-border)] bg-[var(--lb-surface)] px-4 py-3 sm:px-6">
          <div className="hidden sm:block">
            <p className="text-sm font-semibold">{user?.email}</p>
            <p className="text-xs lb-muted">
              {permissions.length} {t("permissions").toLowerCase()}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <PreferenceControls />
            <button
              type="button"
              className="lb-btn py-1 text-xs"
              onClick={() => void logout()}
            >
              {t("logout")}
            </button>
          </div>
        </header>
        <main className="mx-auto w-full max-w-7xl flex-1 p-4 sm:p-6">
          <Outlet />
        </main>
      </div>
    </div>
  );
}

import { useState } from "react";
import { NavLink, Outlet } from "react-router-dom";
import { useAuth } from "./AuthProvider";
import { usePreferences } from "./PreferencesProvider";
import { AppFooter } from "../components/AppFooter";
import { Icon, type IconName } from "../components/Icon";
import { ProfileMenu } from "../components/ProfileMenu";

interface NavigationItem {
  to: string;
  label: string;
  icon: IconName;
  end?: boolean;
}

function NavigationLink({
  item,
  closeMenu,
}: {
  item: NavigationItem;
  closeMenu?: () => void;
}) {
  return (
    <NavLink
      to={item.to}
      end={item.end}
      onClick={closeMenu}
      className={({ isActive }) =>
        `lb-nav-item group ${isActive ? "lb-nav-item-active" : ""}`
      }
    >
      <Icon name={item.icon} className="size-[1.125rem] shrink-0" />
      <span>{item.label}</span>
      <Icon
        name="arrowRight"
        className="ml-auto size-3.5 opacity-0 group-hover:opacity-70"
      />
    </NavLink>
  );
}

export function Layout() {
  const { user } = useAuth();
  const { t } = usePreferences();
  const [menuOpen, setMenuOpen] = useState(false);
  const permissions = user?.permissions ?? [];

  const workspaceLinks: NavigationItem[] = [
    ...(permissions.includes("dashboard.read")
      ? [
          {
            to: "/",
            label: t("dashboard"),
            icon: "dashboard" as const,
            end: true,
          },
        ]
      : []),
    ...(permissions.includes("connections.read")
      ? [
          {
            to: "/connections",
            label: t("connections"),
            icon: "connections" as const,
          },
        ]
      : []),
    ...(permissions.includes("audit.read")
      ? [{ to: "/logs", label: t("logs"), icon: "clock" as const }]
      : []),
  ];
  const adminLinks: NavigationItem[] = [
    ...(permissions.includes("schema.manage")
      ? [{ to: "/schema", label: t("schema"), icon: "schema" as const }]
      : []),
    ...(permissions.includes("users.manage") ||
    permissions.includes("roles.manage")
      ? [{ to: "/admin/users", label: t("users"), icon: "users" as const }]
      : []),
    { to: "/settings", label: t("settings"), icon: "settings" },
  ];

  function navigation(closeMenu?: () => void) {
    return (
      <nav aria-label={t("workspace")}>
        {workspaceLinks.length ? (
          <>
            <p className="lb-sidebar-section !mt-0 !border-t-0 !pt-0">
              {t("workspace")}
            </p>
            <div className="space-y-1">
              {workspaceLinks.map((item) => (
                <NavigationLink
                  key={item.to}
                  item={item}
                  closeMenu={closeMenu}
                />
              ))}
            </div>
          </>
        ) : null}
        <p className="lb-sidebar-section">{t("administration")}</p>
        <div className="space-y-1">
          {adminLinks.map((item) => (
            <NavigationLink key={item.to} item={item} closeMenu={closeMenu} />
          ))}
        </div>
      </nav>
    );
  }

  return (
    <div className="lb-page flex min-h-screen flex-col lg:flex-row">
      <aside className="hidden w-64 shrink-0 border-r border-[var(--lb-border)] bg-[var(--lb-surface)] px-4 py-6 lg:sticky lg:top-0 lg:flex lg:h-screen lg:flex-col">
        <div className="flex items-center gap-3 px-2">
          <span className="lb-brand-mark size-10 rounded-xl">
            <Icon name="database" className="size-5" />
          </span>
          <div>
            <p className="text-base font-bold tracking-tight">{t("appName")}</p>
            <p className="mt-0.5 text-[0.68rem] lb-muted">{t("tagline")}</p>
          </div>
        </div>
        <div className="mt-8 flex-1">{navigation()}</div>
      </aside>

      <div className="flex min-h-screen min-w-0 flex-1 flex-col">
        <header className="lb-topbar flex items-center justify-between gap-3 px-4 py-3 sm:px-6">
          <div className="flex items-center gap-3 lg:hidden">
            <button
              type="button"
              className="lb-btn !min-h-10 !p-2"
              aria-label={menuOpen ? t("closeMenu") : t("menu")}
              aria-expanded={menuOpen}
              onClick={() => setMenuOpen((open) => !open)}
            >
              <Icon name={menuOpen ? "close" : "menu"} className="size-5" />
            </button>
            <div>
              <p className="text-sm font-bold tracking-tight">{t("appName")}</p>
              <p className="text-[0.65rem] lb-muted">{t("tagline")}</p>
            </div>
          </div>
          <div className="hidden flex-1 lg:block">
            <p className="text-xs font-medium lb-muted">{t("tagline")}</p>
          </div>
          <ProfileMenu />
        </header>

        {menuOpen ? (
          <div className="border-b border-[var(--lb-border)] bg-[var(--lb-surface)] px-4 py-4 lg:hidden">
            {navigation(() => setMenuOpen(false))}
          </div>
        ) : null}

        <main className="mx-auto w-full max-w-7xl flex-1 p-4 sm:p-6 lg:p-8">
          <Outlet />
        </main>
        <AppFooter />
      </div>
    </div>
  );
}

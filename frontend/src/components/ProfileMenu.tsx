import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "./Icon";
import { LanguageToggle } from "./LanguageToggle";

export function ProfileMenu() {
  const { user, logout } = useAuth();
  const { theme, setTheme, t } = usePreferences();
  const { notify } = useToast();
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    function onPointerDown(event: PointerEvent) {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setOpen(false);
        triggerRef.current?.focus();
      }
    }
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  async function signOut() {
    try {
      await logout();
      setOpen(false);
      notify(t("signedOut"), "success");
      navigate("/login", { replace: true });
    } catch (error) {
      notify(
        error instanceof Error ? error.message : t("actionFailed"),
        "error",
      );
    }
  }

  const email = user?.email ?? "";
  const name = email.split("@")[0] || email;
  const initials = name.slice(0, 1).toUpperCase() || "U";
  const isAdministrator = user?.permissions.some((permission) =>
    ["users.manage", "roles.manage", "settings.manage"].includes(permission),
  );
  const roleLabel = user?.is_superadmin
    ? t("superadmin")
    : isAdministrator
      ? t("administrator")
      : t("operator");

  return (
    <div ref={rootRef} className="relative">
      <button
        ref={triggerRef}
        type="button"
        className="lb-profile-trigger"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${t("profile")}: ${email}`}
        onClick={() => setOpen((current) => !current)}
      >
        <span className="lb-profile-avatar text-sm font-bold">{initials}</span>
        <span className="hidden max-w-48 truncate text-sm font-semibold sm:block">
          {name}
        </span>
        <Icon name="chevronDown" className="size-4 lb-muted" />
      </button>

      {open ? (
        <div className="lb-profile-popover" aria-label={t("profile")}>
          <div className="flex items-center gap-3 px-3 py-3">
            <span className="lb-profile-avatar size-10 text-base font-bold">
              {initials}
            </span>
            <div className="min-w-0 space-y-0.5">
              <p className="truncate text-sm font-semibold">{name}</p>
              <p className="truncate text-xs lb-muted">{email}</p>
              <p className="text-xs font-semibold text-[var(--lb-accent)]">
                {roleLabel}
              </p>
            </div>
          </div>

          <div className="my-1 border-t border-[var(--lb-border)]" />

          <div className="flex items-center justify-between gap-2 px-3 py-2">
            <p className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider lb-muted">
              <Icon name="globe" className="size-4" />
              {t("language")}
            </p>
            <LanguageToggle />
          </div>

          <button
            type="button"
            className="lb-profile-action"
            onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
          >
            <Icon name={theme === "dark" ? "sun" : "moon"} className="size-4" />
            <span className="flex-1 text-sm">
              {t("theme")}: {theme === "dark" ? t("light") : t("dark")}
            </span>
          </button>

          <div className="my-1 border-t border-[var(--lb-border)]" />
          <button
            type="button"
            className="lb-profile-action text-[var(--lb-danger)]"
            onClick={() => void signOut()}
          >
            <Icon name="logout" className="size-4" />
            <span className="text-sm">{t("logout")}</span>
          </button>
        </div>
      ) : null}
    </div>
  );
}

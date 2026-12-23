import { useEffect, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "../components/Icon";
import {
  assignRole,
  createRole,
  createUser,
  fetchPermissions,
  fetchRolePermissions,
  fetchRoles,
  fetchUserRoleIds,
  fetchUsers,
  removeRole,
  updateRolePermissions,
  updateUserActive,
} from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

export function Users() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const queryClient = useQueryClient();
  const permissions = user?.permissions ?? [];
  const canManageUsers = permissions.includes("users.manage");
  const canManageRoles = permissions.includes("roles.manage");

  const usersQuery = useQuery({
    queryKey: ["admin", "users"],
    queryFn: fetchUsers,
    enabled: canManageUsers,
  });
  const rolesQuery = useQuery({
    queryKey: ["admin", "roles"],
    queryFn: fetchRoles,
    enabled: canManageUsers || canManageRoles,
  });
  const allPermissionsQuery = useQuery({
    queryKey: ["admin", "permissions"],
    queryFn: fetchPermissions,
    enabled: canManageRoles,
  });

  const [selectedUserId, setSelectedUserId] = useState("");
  const [roleToAssign, setRoleToAssign] = useState("");
  const [assignedRoleIds, setAssignedRoleIds] = useState<string[]>([]);
  const [newEmail, setNewEmail] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [selectedRoleId, setSelectedRoleId] = useState("");
  const [selectedPermissions, setSelectedPermissions] = useState<string[]>([]);
  const [permissionsRoleId, setPermissionsRoleId] = useState("");
  const [newRoleName, setNewRoleName] = useState("");
  const [newRoleDescription, setNewRoleDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const userRolesQuery = useQuery({
    queryKey: ["admin", "user-roles", selectedUserId],
    queryFn: () => fetchUserRoleIds(selectedUserId),
    enabled: Boolean(selectedUserId) && canManageUsers,
  });
  const rolePermissionsQuery = useQuery({
    queryKey: ["admin", "role-permissions", selectedRoleId],
    queryFn: () => fetchRolePermissions(selectedRoleId),
    enabled: Boolean(selectedRoleId) && canManageRoles,
  });

  const rolePermissionsReady =
    Boolean(selectedRoleId) &&
    canManageRoles &&
    rolePermissionsQuery.isSuccess &&
    permissionsRoleId === selectedRoleId;
  useEffect(() => {
    setAssignedRoleIds(userRolesQuery.data?.role_ids ?? []);
  }, [userRolesQuery.data]);

  useEffect(() => {
    setSelectedPermissions(rolePermissionsQuery.data?.permissions ?? []);
    setPermissionsRoleId(rolePermissionsQuery.data ? selectedRoleId : "");
  }, [rolePermissionsQuery.data, selectedRoleId]);

  async function run(action: () => Promise<void>, successMessage?: string) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await action();
      if (successMessage) {
        setNotice(successMessage);
        notify(successMessage, "success");
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  async function handleCreateUser(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await run(async () => {
      await createUser(
        { email: newEmail.trim(), password: newPassword },
        csrfToken,
      );
      setNewEmail("");
      setNewPassword("");
      await queryClient.invalidateQueries({ queryKey: ["admin", "users"] });
    }, t("settingsSaved"));
  }

  async function handleCreateRole(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await run(async () => {
      await createRole(
        {
          name: newRoleName.trim(),
          description: newRoleDescription.trim() || undefined,
        },
        csrfToken,
      );
      setNewRoleName("");
      setNewRoleDescription("");
      await queryClient.invalidateQueries({ queryKey: ["admin", "roles"] });
    }, t("settingsSaved"));
  }

  const users = usersQuery.data ?? [];
  const roles = rolesQuery.data ?? [];
  const allPermissions = allPermissionsQuery.data ?? [];
  const selectedRole = roles.find((role) => role.id === selectedRoleId);

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
          {t("appName")}
        </p>
        <div className="mt-2 flex items-center gap-3">
          <span className="lb-page-heading-icon">
            <Icon name="users" className="size-5" />
          </span>
          <h1 className="text-2xl font-bold tracking-tight">
            {t("usersAndRoles")}
          </h1>
        </div>
      </div>

      {error ? <p className="lb-alert-error">{error}</p> : null}
      {notice ? <p className="lb-alert-ok">{notice}</p> : null}

      <section className="lb-card p-5">
        <h2 className="text-lg font-semibold">{t("users")}</h2>
        {!canManageUsers ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : (
          <>
            <form
              onSubmit={handleCreateUser}
              className="mt-4 grid gap-3 sm:grid-cols-3"
            >
              <label className="lb-label">
                {t("email")}
                <input
                  type="email"
                  required
                  value={newEmail}
                  onChange={(event) => setNewEmail(event.target.value)}
                  className="lb-input"
                />
              </label>
              <label className="lb-label">
                {t("password")}
                <input
                  type="password"
                  autoComplete="new-password"
                  required
                  value={newPassword}
                  onChange={(event) => setNewPassword(event.target.value)}
                  className="lb-input"
                />
              </label>
              <div className="flex items-end">
                <button
                  type="submit"
                  disabled={busy}
                  className="lb-btn lb-btn-primary w-full"
                >
                  <Icon name="plus" className="size-4" />
                  {t("createUser")}
                </button>
              </div>
            </form>

            <div className="mt-6 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
              <table className="lb-table">
                <thead>
                  <tr>
                    <th>{t("email")}</th>
                    <th>{t("runStatus")}</th>
                    <th>{t("roles")}</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {users.map((entry) => (
                    <tr key={entry.id}>
                      <td>{entry.email}</td>
                      <td>
                        <span className="lb-badge">
                          {entry.is_active ? t("active") : t("inactive")}
                        </span>
                      </td>
                      <td>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => setSelectedUserId(entry.id)}
                          className="lb-link text-sm hover:underline"
                        >
                          <Icon name="users" className="mr-1 inline size-3.5" />
                          {t("roles")}
                        </button>
                      </td>
                      <td>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() =>
                            void run(async () => {
                              await updateUserActive(
                                entry.id,
                                !entry.is_active,
                                csrfToken,
                              );
                              await queryClient.invalidateQueries({
                                queryKey: ["admin", "users"],
                              });
                            }, t("settingsSaved"))
                          }
                          className="lb-btn py-1 text-xs"
                        >
                          <Icon name="shield" className="size-3.5" />
                          {entry.is_active ? t("inactive") : t("active")}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </>
        )}
      </section>

      {canManageUsers ? (
        <section className="lb-card p-5">
          <h2 className="flex items-center gap-2 text-lg font-semibold">
            <Icon name="shield" className="size-5 text-[var(--lb-accent)]" />
            {t("roles")}
          </h2>
          {selectedUserId ? (
            <div className="mt-4 space-y-4">
              <p className="text-sm lb-muted">
                {users.find((entry) => entry.id === selectedUserId)?.email}
              </p>
              <div className="flex flex-wrap gap-2">
                {assignedRoleIds.map((roleId) => {
                  const role = roles.find((item) => item.id === roleId);
                  return (
                    <span
                      key={roleId}
                      className="lb-badge flex items-center gap-2"
                    >
                      {role?.name ?? roleId}
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() =>
                          void run(async () => {
                            await removeRole(selectedUserId, roleId, csrfToken);
                            await queryClient.invalidateQueries({
                              queryKey: ["admin", "user-roles", selectedUserId],
                            });
                          }, t("settingsSaved"))
                        }
                        className="lb-link text-xs"
                      >
                        <Icon name="trash" className="mr-1 inline size-3" />
                        {t("removeRole")}
                      </button>
                    </span>
                  );
                })}
              </div>
              <div className="flex flex-wrap items-end gap-3">
                <label className="lb-label w-full sm:w-64">
                  {t("assignRole")}
                  <select
                    value={roleToAssign}
                    onChange={(event) => setRoleToAssign(event.target.value)}
                    className="lb-input"
                  >
                    <option value="">{t("roles")}…</option>
                    {roles
                      .filter((role) => !assignedRoleIds.includes(role.id))
                      .map((role) => (
                        <option key={role.id} value={role.id}>
                          {role.name}
                        </option>
                      ))}
                  </select>
                </label>
                <button
                  type="button"
                  disabled={busy || !roleToAssign}
                  onClick={() =>
                    void run(async () => {
                      await assignRole(selectedUserId, roleToAssign, csrfToken);
                      setRoleToAssign("");
                      await queryClient.invalidateQueries({
                        queryKey: ["admin", "user-roles", selectedUserId],
                      });
                    }, t("settingsSaved"))
                  }
                  className="lb-btn"
                >
                  <Icon name="plus" className="size-4" />
                  {t("assignRole")}
                </button>
              </div>
            </div>
          ) : (
            <p className="mt-4 text-sm lb-muted">{t("users")}</p>
          )}
        </section>
      ) : null}

      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-lg font-semibold">
          <Icon name="shield" className="size-5 text-[var(--lb-accent)]" />
          {t("permissions")}
        </h2>
        {!canManageRoles ? (
          <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
        ) : (
          <>
            <form
              onSubmit={handleCreateRole}
              className="mt-4 grid gap-3 sm:grid-cols-3"
            >
              <label className="lb-label">
                {t("roleName")}
                <input
                  required
                  value={newRoleName}
                  onChange={(event) => setNewRoleName(event.target.value)}
                  className="lb-input"
                />
              </label>
              <label className="lb-label">
                {t("description")}
                <input
                  value={newRoleDescription}
                  onChange={(event) =>
                    setNewRoleDescription(event.target.value)
                  }
                  className="lb-input"
                />
              </label>
              <div className="flex items-end">
                <button
                  type="submit"
                  disabled={busy}
                  className="lb-btn lb-btn-primary w-full"
                >
                  <Icon name="plus" className="size-4" />
                  {t("createRole")}
                </button>
              </div>
            </form>

            <div className="mt-6 grid gap-4 sm:grid-cols-2">
              <label className="lb-label">
                {t("roles")}
                <select
                  value={selectedRoleId}
                  onChange={(event) => setSelectedRoleId(event.target.value)}
                  className="lb-input"
                >
                  <option value="">{t("roles")}…</option>
                  {roles.map((role) => (
                    <option key={role.id} value={role.id}>
                      {role.name}
                      {role.is_system ? ` (${t("systemRole")})` : ""}
                    </option>
                  ))}
                </select>
              </label>
              {selectedRole ? (
                <div className="self-end text-sm lb-muted">
                  {selectedRole.description ?? "-"}
                </div>
              ) : null}
            </div>

            {selectedRoleId ? (
              <div className="mt-5">
                {rolePermissionsQuery.isPending ? (
                  <p className="text-sm lb-muted">{t("loading")}</p>
                ) : rolePermissionsQuery.isError ? (
                  <p className="lb-alert-error">
                    {t("error")}: {errorMessage(rolePermissionsQuery.error)}
                  </p>
                ) : (
                  <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
                    {allPermissions.map((permission) => (
                      <label
                        key={permission.code}
                        className="flex items-start gap-2 text-sm"
                      >
                        <input
                          type="checkbox"
                          disabled={
                            busy ||
                            !rolePermissionsReady ||
                            Boolean(selectedRole?.is_system)
                          }
                          checked={selectedPermissions.includes(
                            permission.code,
                          )}
                          onChange={(event) =>
                            setSelectedPermissions((current) =>
                              event.target.checked
                                ? [...current, permission.code]
                                : current.filter(
                                    (code) => code !== permission.code,
                                  ),
                            )
                          }
                          className="mt-1 accent-[var(--lb-accent)]"
                        />
                        <span>
                          <span className="font-mono text-xs">
                            {permission.code}
                          </span>
                          {permission.description ? (
                            <span className="block text-xs lb-muted">
                              {permission.description}
                            </span>
                          ) : null}
                        </span>
                      </label>
                    ))}
                  </div>
                )}
                {!selectedRole?.is_system ? (
                  <button
                    type="button"
                    disabled={busy || !rolePermissionsReady}
                    onClick={() =>
                      void run(async () => {
                        await updateRolePermissions(
                          selectedRoleId,
                          selectedPermissions,
                          csrfToken,
                        );
                        await queryClient.invalidateQueries({
                          queryKey: [
                            "admin",
                            "role-permissions",
                            selectedRoleId,
                          ],
                        });
                      }, t("settingsSaved"))
                    }
                    className="lb-btn mt-5"
                  >
                    <Icon name="save" className="size-4" />
                    {t("savePermissions")}
                  </button>
                ) : (
                  <p className="mt-4 text-xs lb-muted">{t("systemRole")}</p>
                )}
              </div>
            ) : null}
          </>
        )}
      </section>
    </div>
  );
}

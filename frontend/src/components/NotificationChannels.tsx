import { useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "./Icon";
import {
  createNotificationChannel,
  deleteNotificationChannel,
  fetchNotificationChannels,
  fetchNotificationEvents,
  testNotificationChannel,
  updateNotificationChannel,
  type NotificationChannel,
} from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

function summaryText(channel: NotificationChannel): string {
  if (channel.channel_type === "webhook") {
    const scheme = channel.config_summary.scheme;
    const host = channel.config_summary.host;
    return [scheme, host].filter(Boolean).join("://") || "-";
  }
  if (channel.channel_type === "email") {
    const from = channel.config_summary.from;
    const to = channel.config_summary.to;
    return `${String(from ?? "-")} → ${
      Array.isArray(to) ? to.join(", ") : "-"
    }`;
  }
  return "-";
}

export function NotificationChannels() {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const queryClient = useQueryClient();
  const canManage = user?.permissions.includes("notifications.manage") ?? false;

  const channels = useQuery({
    queryKey: ["notification-channels"],
    queryFn: fetchNotificationChannels,
    enabled: canManage,
    refetchInterval: (query) =>
      query.state.data?.some((channel) => channel.last_test_status === "queued")
        ? 2000
        : false,
  });
  const events = useQuery({
    queryKey: ["notification-events"],
    queryFn: () => fetchNotificationEvents(20),
    enabled: canManage,
    refetchInterval: (query) =>
      query.state.data?.some((event) => event.status === "pending")
        ? 3000
        : false,
  });

  const [showForm, setShowForm] = useState(false);
  const [name, setName] = useState("");
  const [channelType, setChannelType] = useState<"webhook" | "email">(
    "webhook",
  );
  const [webhookUrl, setWebhookUrl] = useState("");
  const [smtpHost, setSmtpHost] = useState("");
  const [smtpPort, setSmtpPort] = useState("587");
  const [smtpTls, setSmtpTls] = useState("starttls");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  function config(): Record<string, unknown> {
    if (channelType === "webhook") {
      return { url: webhookUrl.trim() };
    }
    return {
      smtp_host: smtpHost.trim(),
      smtp_port: Number(smtpPort),
      tls: smtpTls,
      from: from.trim(),
      to: to
        .split(",")
        .map((value) => value.trim())
        .filter(Boolean),
      ...(username.trim() ? { username: username.trim() } : {}),
      ...(password ? { password } : {}),
    };
  }

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy("create");
    setError(null);
    setNotice(null);
    try {
      await createNotificationChannel(
        {
          name: name.trim(),
          channel_type: channelType,
          config: config(),
        },
        csrfToken,
      );
      setPassword("");
      setShowForm(false);
      setNotice(t("channelCreated"));
      notify(t("channelCreated"), "success");
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["notification-channels"] }),
        queryClient.invalidateQueries({ queryKey: ["notification-events"] }),
      ]);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function toggle(channel: NotificationChannel) {
    setBusy(`toggle-${channel.id}`);
    setError(null);
    try {
      await updateNotificationChannel(
        channel.id,
        { is_enabled: !channel.is_enabled },
        csrfToken,
      );
      await queryClient.invalidateQueries({
        queryKey: ["notification-channels"],
      });
      notify(t("actionSucceeded"), "success");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function sendTest(channel: NotificationChannel) {
    setBusy(`test-${channel.id}`);
    setError(null);
    setNotice(null);
    try {
      await testNotificationChannel(channel.id, csrfToken);
      setNotice(t("testQueued"));
      notify(t("testQueued"), "success");
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["notification-channels"] }),
        queryClient.invalidateQueries({ queryKey: ["notification-events"] }),
      ]);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function remove(channel: NotificationChannel) {
    if (pendingDelete !== channel.id) {
      setPendingDelete(channel.id);
      return;
    }
    setBusy(`delete-${channel.id}`);
    setError(null);
    try {
      await deleteNotificationChannel(channel.id, csrfToken);
      setPendingDelete(null);
      notify(t("actionSucceeded"), "success");
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["notification-channels"] }),
        queryClient.invalidateQueries({ queryKey: ["notification-events"] }),
      ]);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  if (!canManage) {
    return (
      <section className="lb-card p-5">
        <h2 className="flex items-center gap-2 text-lg font-semibold">
          <Icon name="users" className="size-5 text-[var(--lb-accent)]" />
          {t("notificationChannels")}
        </h2>
        <p className="mt-4 text-sm lb-muted">{t("permissionsRequired")}</p>
      </section>
    );
  }

  return (
    <section className="lb-card p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-lg font-semibold">
          <Icon name="globe" className="size-5 text-[var(--lb-accent)]" />
          {t("notificationChannels")}
        </h2>
        <button
          type="button"
          onClick={() => setShowForm((current) => !current)}
          className="lb-btn"
        >
          <Icon name={showForm ? "close" : "plus"} className="size-4" />
          {showForm ? t("cancel") : t("addChannel")}
        </button>
      </div>

      {error ? <p className="lb-alert-error mt-4">{error}</p> : null}
      {notice ? <p className="lb-alert-ok mt-4">{notice}</p> : null}

      {showForm ? (
        <form onSubmit={create} className="mt-4 space-y-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <label className="lb-label">
              {t("channelName")}
              <input
                required
                value={name}
                onChange={(event) => setName(event.target.value)}
                className="lb-input"
              />
            </label>
            <label className="lb-label">
              {t("channelType")}
              <select
                value={channelType}
                onChange={(event) =>
                  setChannelType(event.target.value as "webhook" | "email")
                }
                className="lb-input"
              >
                <option value="webhook">{t("webhook")}</option>
                <option value="email">{t("email")}</option>
              </select>
            </label>
            {channelType === "webhook" ? (
              <label className="lb-label sm:col-span-2">
                {t("webhookUrl")}
                <input
                  required
                  value={webhookUrl}
                  onChange={(event) => setWebhookUrl(event.target.value)}
                  placeholder="https://hooks.example.test/listbridge"
                  className="lb-input"
                />
              </label>
            ) : (
              <>
                <label className="lb-label">
                  {t("smtpHost")}
                  <input
                    required
                    value={smtpHost}
                    onChange={(event) => setSmtpHost(event.target.value)}
                    className="lb-input"
                  />
                </label>
                <label className="lb-label">
                  {t("smtpPort")}
                  <input
                    required
                    type="number"
                    min={1}
                    max={65535}
                    value={smtpPort}
                    onChange={(event) => setSmtpPort(event.target.value)}
                    className="lb-input"
                  />
                </label>
                <label className="lb-label">
                  {t("smtpTls")}
                  <select
                    value={smtpTls}
                    onChange={(event) => setSmtpTls(event.target.value)}
                    className="lb-input"
                  >
                    <option value="starttls">{t("smtpTlsStarttls")}</option>
                    <option value="none">{t("smtpTlsNone")}</option>
                  </select>
                </label>
                <label className="lb-label">
                  {t("emailFrom")}
                  <input
                    required
                    type="email"
                    value={from}
                    onChange={(event) => setFrom(event.target.value)}
                    className="lb-input"
                  />
                </label>
                <label className="lb-label sm:col-span-2">
                  {t("emailTo")}
                  <input
                    required
                    value={to}
                    onChange={(event) => setTo(event.target.value)}
                    className="lb-input"
                  />
                  <span className="mt-1 block text-xs lb-muted">
                    {t("emailToHint")}
                  </span>
                </label>
                <label className="lb-label">
                  {t("smtpUsername")}
                  <input
                    autoComplete="off"
                    value={username}
                    onChange={(event) => setUsername(event.target.value)}
                    className="lb-input"
                  />
                </label>
                <label className="lb-label">
                  {t("smtpPassword")}
                  <input
                    type="password"
                    autoComplete="new-password"
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                    className="lb-input"
                  />
                </label>
              </>
            )}
          </div>
          <p className="text-xs lb-muted">{t("secretStoredNote")}</p>
          <button
            type="submit"
            disabled={busy !== null}
            className="lb-btn lb-btn-primary"
          >
            <Icon name="save" className="size-4" />
            {busy === "create" ? t("loading") : t("createChannel")}
          </button>
        </form>
      ) : null}

      <div className="mt-5 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
        <table className="lb-table">
          <thead>
            <tr>
              <th>{t("channelName")}</th>
              <th>{t("channelType")}</th>
              <th>{t("eventStatus")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {channels.data?.length ? (
              channels.data.map((channel) => (
                <tr key={channel.id}>
                  <td>
                    <p className="font-semibold">{channel.name}</p>
                    <p className="text-xs lb-muted">{summaryText(channel)}</p>
                  </td>
                  <td className="text-xs">{channel.channel_type}</td>
                  <td>
                    <span className="lb-badge">
                      {channel.is_enabled ? t("active") : t("inactive")}
                    </span>
                    {channel.last_test_status ? (
                      <p className="mt-1 text-xs lb-muted">
                        {channel.last_test_status}
                      </p>
                    ) : null}
                  </td>
                  <td>
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        onClick={() => void sendTest(channel)}
                        disabled={busy !== null}
                        className="lb-btn py-1 text-xs"
                      >
                        <Icon name="sync" className="size-3.5" />
                        {t("testNotification")}
                      </button>
                      <button
                        type="button"
                        onClick={() => void toggle(channel)}
                        disabled={busy !== null}
                        className="lb-btn py-1 text-xs"
                      >
                        <Icon name="settings" className="size-3.5" />
                        {channel.is_enabled ? t("inactive") : t("active")}
                      </button>
                      <button
                        type="button"
                        onClick={() => void remove(channel)}
                        disabled={busy !== null}
                        className="lb-btn lb-btn-danger py-1 text-xs"
                      >
                        <Icon name="trash" className="size-3.5" />
                        {pendingDelete === channel.id
                          ? t("confirmDeleteChannel")
                          : t("deleteChannel")}
                      </button>
                    </div>
                  </td>
                </tr>
              ))
            ) : (
              <tr>
                <td colSpan={4} className="text-sm lb-muted">
                  {channels.isPending
                    ? t("loading")
                    : channels.isError
                      ? `${t("error")}: ${errorMessage(channels.error)}`
                      : t("noChannels")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      <h3 className="mt-6 text-sm font-semibold">{t("recentNotifications")}</h3>
      <div className="mt-2 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
        <table className="lb-table">
          <thead>
            <tr>
              <th>{t("startedAt")}</th>
              <th>{t("eventType")}</th>
              <th>{t("channel")}</th>
              <th>{t("eventStatus")}</th>
              <th>{t("attempts")}</th>
              <th>{t("errors")}</th>
            </tr>
          </thead>
          <tbody>
            {events.data?.length ? (
              events.data.map((event) => (
                <tr key={event.id}>
                  <td className="text-xs">{event.created_at}</td>
                  <td className="text-xs">{event.event_type}</td>
                  <td className="text-xs">{event.channel_name ?? "-"}</td>
                  <td>
                    <span className="lb-badge">{event.status}</span>
                  </td>
                  <td className="text-xs">{event.attempts}</td>
                  <td className="text-xs lb-muted">
                    {event.last_error ?? "-"}
                  </td>
                </tr>
              ))
            ) : (
              <tr>
                <td colSpan={6} className="text-sm lb-muted">
                  {events.isPending
                    ? t("loading")
                    : events.isError
                      ? `${t("error")}: ${errorMessage(events.error)}`
                      : t("noEvents")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}

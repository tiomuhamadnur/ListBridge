export interface ApiErrorBody {
  error?: string;
  message?: string;
  details?: unknown;
}

export class ApiError extends Error {
  readonly code: string;
  readonly status: number;

  constructor(code: string, message: string, status: number) {
    super(message);
    this.name = "ApiError";
    this.code = code;
    this.status = status;
  }
}

export function dispatchApiErrorToast(message: string): void {
  if (typeof window !== "undefined") {
    window.dispatchEvent(
      new CustomEvent("listbridge:toast", {
        detail: { kind: "error", message },
      }),
    );
  }
}

export async function readApiError(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as ApiErrorBody;
    const details =
      body.details &&
      typeof body.details === "object" &&
      "message" in body.details &&
      typeof body.details.message === "string"
        ? body.details.message
        : null;
    return details ?? body.message ?? body.error ?? "request_failed";
  } catch {
    return "request_failed";
  }
}

async function readApiErrorDetails(response: Response): Promise<ApiError> {
  try {
    const body = (await response.json()) as ApiErrorBody;
    const code = body.error ?? "request_failed";
    const details =
      body.details &&
      typeof body.details === "object" &&
      "message" in body.details &&
      typeof body.details.message === "string"
        ? body.details.message
        : null;
    return new ApiError(code, details ?? body.message ?? code, response.status);
  } catch {
    return new ApiError("request_failed", "request_failed", response.status);
  }
}

interface RequestOptions {
  method?: string;
  body?: unknown;
  csrfToken?: string | null;
  raw?: boolean;
}

export async function apiRequest<T>(
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  const headers: Record<string, string> = {};
  if (options.body !== undefined) {
    headers["content-type"] = "application/json";
  }
  if (options.csrfToken) {
    headers["x-csrf-token"] = options.csrfToken;
  }
  const response = await fetch(path, {
    method: options.method ?? "GET",
    credentials: "same-origin",
    headers,
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
  });
  if (!response.ok) {
    if (
      response.status === 401 &&
      typeof window !== "undefined" &&
      !["/api/auth/login", "/api/auth/me", "/api/auth/logout"].includes(path)
    ) {
      window.dispatchEvent(new CustomEvent("listbridge:unauthorized"));
    }
    const error = await readApiErrorDetails(response);
    if ((options.method ?? "GET").toUpperCase() !== "GET") {
      dispatchApiErrorToast(error.message);
    }
    throw error;
  }
  if (options.raw) {
    return (await response.text()) as T;
  }
  return (await response.json()) as T;
}

export interface GraphEntity {
  id: string;
  name?: string;
  displayName?: string;
  webUrl?: string;
  [key: string]: unknown;
}

export interface ConnectionSummary {
  id: string;
  name: string;
  site_url: string;
  list_id: string;
  tenant_id: string | null;
  is_enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface ConnectionTestResult {
  ok: boolean;
  provider: string;
  site: GraphEntity;
  list: GraphEntity;
  column_count: number;
  warning: string;
}

export interface ConnectionPreviewResult {
  ok: boolean;
  provider: string;
  site: GraphEntity;
  list: GraphEntity;
  columns: GraphEntity[];
  items: GraphEntity[];
  next_link_present: boolean;
  warning: string;
}

export interface CreateConnectionInput {
  name: string;
  site_url: string;
  list_id: string;
  username?: string;
  password?: string;
}

export interface RopcInput {
  site_url: string;
  list_name: string;
  username: string;
  password: string;
  top?: number;
}

export function fetchConnections(): Promise<ConnectionSummary[]> {
  return apiRequest<ConnectionSummary[]>("/api/connections");
}

export type DataFilterKind = "text" | "number" | "date" | "boolean";

export interface ConnectionDataColumn {
  name: string;
  data_type: string;
  filter_kind: DataFilterKind;
  is_system: boolean;
}

export interface ConnectionDataFilter {
  column: string;
  op: string;
  value?: string | number | boolean;
}

export interface ConnectionDataParams {
  search?: string;
  limit?: number;
  offset?: number;
  sort?: string;
  direction?: "asc" | "desc";
  filters?: ConnectionDataFilter[];
}

export interface ConnectionDataPage {
  connection_id: string;
  target_schema: string;
  target_table: string;
  columns: ConnectionDataColumn[];
  rows: Record<string, unknown>[];
  total: number;
  limit: number;
  offset: number;
  sort: string;
  direction: "asc" | "desc";
}

export function buildConnectionDataPath(
  connectionId: string,
  params: ConnectionDataParams = {},
): string {
  const query = new URLSearchParams();
  if (params.search?.trim()) {
    query.set("search", params.search.trim());
  }
  if (params.limit !== undefined) {
    query.set("limit", String(params.limit));
  }
  if (params.offset) {
    query.set("offset", String(params.offset));
  }
  if (params.sort) {
    query.set("sort", params.sort);
  }
  if (params.direction) {
    query.set("direction", params.direction);
  }
  if (params.filters?.length) {
    query.set("filters", JSON.stringify(params.filters));
  }
  const suffix = query.toString();
  return `/api/connections/${connectionId}/data${suffix ? `?${suffix}` : ""}`;
}

export function fetchConnectionData(
  connectionId: string,
  params: ConnectionDataParams = {},
): Promise<ConnectionDataPage> {
  return apiRequest<ConnectionDataPage>(
    buildConnectionDataPath(connectionId, params),
  );
}

export function deleteConnection(
  connectionId: string,
  csrfToken: string | null,
): Promise<{ ok: boolean; dropped_tables: string[] }> {
  return apiRequest<{ ok: boolean; dropped_tables: string[] }>(
    `/api/connections/${connectionId}`,
    { method: "DELETE", csrfToken },
  );
}

export function createConnection(
  input: CreateConnectionInput,
  csrfToken: string | null,
): Promise<{ id: string }> {
  return apiRequest<{ id: string }>("/api/connections", {
    method: "POST",
    body: input,
    csrfToken,
  });
}

export interface UpdateConnectionInput {
  name: string;
  username?: string;
  password?: string;
}

export function updateConnection(
  connectionId: string,
  input: UpdateConnectionInput,
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(`/api/connections/${connectionId}`, {
    method: "PUT",
    body: input,
    csrfToken,
  });
}

export function testConnection(
  input: RopcInput,
  csrfToken: string | null,
): Promise<ConnectionTestResult> {
  return apiRequest<ConnectionTestResult>("/api/connections/test", {
    method: "POST",
    body: input,
    csrfToken,
  });
}

export function previewConnectionSample(
  input: RopcInput,
  csrfToken: string | null,
): Promise<ConnectionPreviewResult> {
  return apiRequest<ConnectionPreviewResult>("/api/connections/preview", {
    method: "POST",
    body: input,
    csrfToken,
  });
}

export function fetchSavedPreview(
  connectionId: string,
): Promise<ConnectionPreviewResult> {
  return apiRequest<ConnectionPreviewResult>(
    `/api/connections/${connectionId}/preview`,
  );
}

export interface SyncStateResponse {
  connection_id: string;
  has_cursor: boolean;
  delta_supported: boolean | null;
  status: string;
  consecutive_failures: number;
  last_success_at: string | null;
}

export interface SyncRunErrorRecord {
  id: string;
  error_code: string;
  message: string;
  details: unknown;
  occurred_at: string;
}

export interface SyncRunRecord {
  id: string;
  connection_id: string;
  status: string;
  trigger: string | null;
  run_type: string;
  fallback_reason: string | null;
  items_read: number;
  items_written: number;
  items_deleted: number;
  items_inserted: number;
  items_updated: number;
  items_skipped: number;
  pages_read: number;
  batches_applied: number;
  retry_count: number;
  throttling_count: number;
  schema_version: number | null;
  error_code: string | null;
  correlation_id: string;
  started_at: string;
  finished_at: string | null;
  errors: SyncRunErrorRecord[];
}

export interface SyncJobRecord {
  id: string;
  connection_id: string;
  job_type: string;
  status: string;
  priority: number;
  payload: Record<string, unknown>;
  attempts: number;
  max_attempts: number;
  run_after: string;
  locked_by: string | null;
  locked_until: string | null;
  last_error_code: string | null;
  last_error_message: string | null;
  started_at: string | null;
  finished_at: string | null;
  correlation_id: string;
  created_at: string;
  updated_at: string;
}

export interface ScheduleRecord {
  id: string;
  connection_id: string;
  interval_seconds: number;
  timezone: string;
  is_paused: boolean;
  job_type: "full" | "incremental" | "reconcile" | string;
  next_run_at: string | null;
  last_dispatched_at: string | null;
  last_skipped_overlap_at: string | null;
  updated_at: string;
}

export interface MaintenanceSettings {
  enabled: boolean;
  reason?: string | null;
}

export type SyncMode = "full" | "incremental" | "reconcile";

export function fetchSyncState(
  connectionId: string,
): Promise<SyncStateResponse | null> {
  return apiRequest<SyncStateResponse | null>(
    `/api/connections/${connectionId}/sync/state`,
  );
}

export function fetchSyncRuns(connectionId: string): Promise<SyncRunRecord[]> {
  return apiRequest<SyncRunRecord[]>(
    `/api/connections/${connectionId}/sync/runs`,
  );
}

export function fetchSyncJobs(connectionId: string): Promise<SyncJobRecord[]> {
  return apiRequest<SyncJobRecord[]>(
    `/api/connections/${connectionId}/sync/jobs`,
  );
}

export function fetchSchedule(
  connectionId: string,
): Promise<ScheduleRecord | null> {
  return apiRequest<ScheduleRecord | null>(
    `/api/connections/${connectionId}/sync/schedule`,
  );
}

export function updateSchedule(
  connectionId: string,
  input: {
    interval_seconds?: number;
    is_paused?: boolean;
    job_type?: SyncMode;
  },
  csrfToken: string | null,
): Promise<ScheduleRecord> {
  return apiRequest<ScheduleRecord>(
    `/api/connections/${connectionId}/sync/schedule`,
    { method: "PUT", body: input, csrfToken },
  );
}

export function runSync(
  connectionId: string,
  mode: SyncMode,
  csrfToken: string | null,
): Promise<Record<string, unknown>> {
  return apiRequest<Record<string, unknown>>(
    `/api/connections/${connectionId}/sync/${mode === "reconcile" ? "reconcile" : mode}`,
    { method: "POST", csrfToken },
  );
}

export interface BackupSummary {
  id: string;
  file_name: string;
  size_bytes: number | null;
  checksum_sha256: string | null;
  status: string;
  created_by: string | null;
  created_at: string;
  completed_at: string | null;
}

export function fetchBackups(): Promise<BackupSummary[]> {
  return apiRequest<BackupSummary[]>("/api/backups");
}

export function createBackup(csrfToken: string | null): Promise<BackupSummary> {
  return apiRequest<BackupSummary>("/api/backups", {
    method: "POST",
    csrfToken,
  });
}

export interface VersionInfo {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  release_url: string | null;
  auto_update: boolean;
  update_instructions: string;
}

export function fetchVersion(): Promise<VersionInfo> {
  return apiRequest<VersionInfo>("/api/version");
}

export interface NotificationChannel {
  id: string;
  name: string;
  channel_type: "email" | "webhook" | string;
  is_enabled: boolean;
  config_summary: Record<string, unknown>;
  created_at: string;
  updated_at: string;
  last_tested_at: string | null;
  last_test_status: string | null;
}

export interface NotificationEvent {
  id: string;
  channel_id: string | null;
  channel_name: string | null;
  event_type: string;
  severity: string;
  status: string;
  attempts: number;
  last_error: string | null;
  created_at: string;
  sent_at: string | null;
}

export interface NotificationChannelInput {
  name: string;
  channel_type: "email" | "webhook";
  config: Record<string, unknown>;
  is_enabled?: boolean;
}

export interface RetentionSettings {
  audit_days: number;
  notification_days: number;
  sync_days: number;
  session_days: number;
  system_log_days: number;
}

export interface HousekeepingReport {
  trigger: string;
  ran_at: string;
  retention: RetentionSettings;
  audit_logs_deleted: number;
  notification_events_deleted: number;
  sync_runs_deleted: number;
  sync_jobs_deleted: number;
  schema_changes_deleted: number;
  system_logs_deleted: number;
  stale_runs_failed: number;
  sessions_deleted: number;
  login_attempts_deleted: number;
}

export interface LogEntry {
  kind: "audit" | "technical" | string;
  id: string;
  created_at: string;
  scope: "user" | "system" | "security" | string;
  level: "trace" | "debug" | "info" | "warn" | "error" | string;
  source: string | null;
  action: string | null;
  actor: string | null;
  target_type: string | null;
  target_id: string | null;
  correlation_id: string | null;
  component: string | null;
  message: string | null;
}

export interface LogDetail extends LogEntry {
  actor_type?: string | null;
  actor_user_id?: string | null;
  details?: unknown;
  fields?: unknown;
}

export interface LogQueryParams {
  scope?: string;
  source?: string;
  action?: string;
  level?: string;
  actor?: string;
  target_type?: string;
  target_id?: string;
  correlation_id?: string;
  from?: string;
  to?: string;
  q?: string;
  cursor?: string | null;
  limit?: number;
}

export function fetchLogs(
  params: LogQueryParams,
): Promise<{ items: LogEntry[]; next_cursor: string | null }> {
  const query = new URLSearchParams();
  Object.entries(params).forEach(([key, value]) => {
    if (value !== undefined && value !== null && value !== "") {
      query.set(key, String(value));
    }
  });
  const suffix = query.toString();
  return apiRequest<{ items: LogEntry[]; next_cursor: string | null }>(
    `/api/audit/logs${suffix ? `?${suffix}` : ""}`,
  );
}

export function fetchLogDetail(kind: string, id: string): Promise<LogDetail> {
  return apiRequest<LogDetail>(`/api/audit/logs/${kind}/${id}`);
}

export function fetchNotificationChannels(): Promise<NotificationChannel[]> {
  return apiRequest<NotificationChannel[]>("/api/notifications/channels");
}

export function createNotificationChannel(
  input: NotificationChannelInput,
  csrfToken: string | null,
): Promise<{ id: string }> {
  return apiRequest<{ id: string }>("/api/notifications/channels", {
    method: "POST",
    body: input,
    csrfToken,
  });
}

export function updateNotificationChannel(
  id: string,
  input: { name?: string; is_enabled?: boolean },
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(`/api/notifications/channels/${id}`, {
    method: "PUT",
    body: input,
    csrfToken,
  });
}

export function deleteNotificationChannel(
  id: string,
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(`/api/notifications/channels/${id}`, {
    method: "DELETE",
    csrfToken,
  });
}

export function testNotificationChannel(
  id: string,
  csrfToken: string | null,
): Promise<{ event_id: string }> {
  return apiRequest<{ event_id: string }>(
    `/api/notifications/channels/${id}/test`,
    { method: "POST", csrfToken },
  );
}

export function fetchNotificationEvents(
  limit = 20,
): Promise<NotificationEvent[]> {
  return apiRequest<NotificationEvent[]>(
    `/api/notifications/events?limit=${limit}`,
  );
}

export function fetchRetention(): Promise<RetentionSettings> {
  return apiRequest<RetentionSettings>("/api/settings/retention");
}

export function updateRetention(
  input: RetentionSettings,
  csrfToken: string | null,
): Promise<RetentionSettings> {
  return apiRequest<RetentionSettings>("/api/settings/retention", {
    method: "PUT",
    body: input,
    csrfToken,
  });
}

export function runHousekeeping(csrfToken: string | null): Promise<{
  ok: boolean;
  skipped: boolean;
  report: HousekeepingReport | null;
}> {
  return apiRequest<{
    ok: boolean;
    skipped: boolean;
    report: HousekeepingReport | null;
  }>("/api/settings/housekeeping/run", { method: "POST", csrfToken });
}

export function fetchMaintenance(): Promise<MaintenanceSettings> {
  return apiRequest<MaintenanceSettings>("/api/admin/maintenance");
}

export function updateMaintenance(
  input: MaintenanceSettings,
  csrfToken: string | null,
): Promise<MaintenanceSettings> {
  return apiRequest<MaintenanceSettings>("/api/admin/maintenance", {
    method: "PUT",
    body: input,
    csrfToken,
  });
}

export interface ReadyResponse {
  status: string;
  database: string;
}

export function fetchLive(): Promise<string> {
  return apiRequest<string>("/api/health/live", { raw: true });
}

export function fetchReady(): Promise<ReadyResponse> {
  return apiRequest<ReadyResponse>("/api/health/ready");
}

export interface UserRecord {
  id: string;
  email: string;
  is_active: boolean;
  is_system: boolean;
  created_at: string;
}

export interface RoleRecord {
  id: string;
  name: string;
  description: string | null;
  is_system: boolean;
  created_at: string;
  updated_at: string;
}

export interface PermissionRecord {
  code: string;
  description: string | null;
}

export function fetchUserRoleIds(
  userId: string,
): Promise<{ role_ids: string[] }> {
  return apiRequest<{ role_ids: string[] }>(`/api/admin/users/${userId}/roles`);
}

export function fetchRolePermissions(
  roleId: string,
): Promise<{ permissions: string[] }> {
  return apiRequest<{ permissions: string[] }>(
    `/api/admin/roles/${roleId}/permissions`,
  );
}

export function fetchUsers(): Promise<UserRecord[]> {
  return apiRequest<UserRecord[]>("/api/admin/users");
}

export function createUser(
  input: { email: string; password: string },
  csrfToken: string | null,
): Promise<{ id: string }> {
  return apiRequest<{ id: string }>("/api/admin/users", {
    method: "POST",
    body: input,
    csrfToken,
  });
}

export function updateUserActive(
  userId: string,
  isActive: boolean,
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(`/api/admin/users/${userId}`, {
    method: "PATCH",
    body: { is_active: isActive },
    csrfToken,
  });
}

export function assignRole(
  userId: string,
  roleId: string,
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(`/api/admin/users/${userId}/roles`, {
    method: "POST",
    body: { role_id: roleId },
    csrfToken,
  });
}

export function removeRole(
  userId: string,
  roleId: string,
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(
    `/api/admin/users/${userId}/roles/${roleId}`,
    { method: "DELETE", csrfToken },
  );
}

export function fetchRoles(): Promise<RoleRecord[]> {
  return apiRequest<RoleRecord[]>("/api/admin/roles");
}

export function createRole(
  input: { name: string; description?: string },
  csrfToken: string | null,
): Promise<{ id: string }> {
  return apiRequest<{ id: string }>("/api/admin/roles", {
    method: "POST",
    body: input,
    csrfToken,
  });
}

export function fetchPermissions(): Promise<PermissionRecord[]> {
  return apiRequest<PermissionRecord[]>("/api/admin/permissions");
}

export function updateRolePermissions(
  roleId: string,
  permissions: string[],
  csrfToken: string | null,
): Promise<{ ok: boolean }> {
  return apiRequest<{ ok: boolean }>(`/api/admin/roles/${roleId}/permissions`, {
    method: "PUT",
    body: { permissions },
    csrfToken,
  });
}

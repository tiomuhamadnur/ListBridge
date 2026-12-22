export interface ApiErrorBody {
  error?: string;
  message?: string;
  details?: unknown;
}

export async function readApiError(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as ApiErrorBody;
    return body.message ?? body.error ?? "request_failed";
  } catch {
    return "request_failed";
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
    throw new Error(await readApiError(response));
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
): Promise<SyncStateResponse> {
  return apiRequest<SyncStateResponse>(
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

export function fetchSchedule(connectionId: string): Promise<ScheduleRecord> {
  return apiRequest<ScheduleRecord>(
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

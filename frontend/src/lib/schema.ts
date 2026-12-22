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

export interface ColumnPlan {
  graph_field_name: string;
  display_name: string | null;
  graph_type: string;
  target_column_name: string;
  target_type: string;
  action: string;
  previous_column_name: string | null;
  previous_type: string | null;
  is_sensitive: boolean;
}

export interface DdlStep {
  operation: string;
  object_name: string;
  from_type: string | null;
  to_type: string | null;
  sql: string;
}

export interface SchemaPlan {
  connection_id: string;
  target_schema: string;
  target_table: string;
  source_identity_field: string;
  version: number;
  create_table: boolean;
  metadata_complete: boolean;
  metadata_column_count: number;
  columns: ColumnPlan[];
  ddl: DdlStep[];
  warnings: string[];
}

export interface ColumnOverride {
  graph_field_name: string;
  target_column_name?: string;
  target_type?: string;
  is_sensitive?: boolean;
}

export interface PlanRequest {
  target_table?: string;
  overrides: ColumnOverride[];
}

export interface ColumnDraft {
  graph_field_name: string;
  target_column_name: string;
  target_type: string;
  is_sensitive: boolean;
}

export const ALLOWED_TARGET_TYPES = [
  "TEXT",
  "BOOLEAN",
  "BIGINT",
  "NUMERIC",
  "DOUBLE PRECISION",
  "TIMESTAMPTZ",
  "JSONB",
] as const;

export async function readApiError(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as {
      error?: string;
      message?: string;
    };
    return body.message ?? body.error ?? "request_failed";
  } catch {
    return "request_failed";
  }
}

export async function fetchConnections(): Promise<ConnectionSummary[]> {
  const response = await fetch("/api/connections", {
    credentials: "same-origin",
  });
  if (!response.ok) {
    throw new Error(await readApiError(response));
  }
  return (await response.json()) as ConnectionSummary[];
}

export async function fetchSchema(connectionId: string): Promise<SchemaPlan> {
  const response = await fetch(`/api/connections/${connectionId}/schema`, {
    credentials: "same-origin",
  });
  if (!response.ok) {
    throw new Error(await readApiError(response));
  }
  return (await response.json()) as SchemaPlan;
}

export async function postSchema(
  connectionId: string,
  operation: "preview" | "apply",
  csrfToken: string | null,
  request: PlanRequest,
): Promise<SchemaPlan> {
  const headers: Record<string, string> = {
    "content-type": "application/json",
  };
  if (csrfToken) {
    headers["x-csrf-token"] = csrfToken;
  }
  const response = await fetch(
    `/api/connections/${connectionId}/schema/${operation}`,
    {
      method: "POST",
      credentials: "same-origin",
      headers,
      body: JSON.stringify(request),
    },
  );
  if (!response.ok) {
    throw new Error(await readApiError(response));
  }
  return (await response.json()) as SchemaPlan;
}

export function buildPlanRequest(
  baseline: SchemaPlan,
  targetTable: string,
  drafts: ColumnDraft[],
): PlanRequest {
  const request: PlanRequest = { overrides: [] };
  if (targetTable !== baseline.target_table) {
    request.target_table = targetTable;
  }
  for (const draft of drafts) {
    const current = baseline.columns.find(
      (column) => column.graph_field_name === draft.graph_field_name,
    );
    if (!current) {
      continue;
    }
    const override: ColumnOverride = {
      graph_field_name: draft.graph_field_name,
    };
    if (draft.target_column_name !== current.target_column_name) {
      override.target_column_name = draft.target_column_name;
    }
    if (draft.target_type !== current.target_type) {
      override.target_type = draft.target_type;
    }
    if (draft.is_sensitive !== current.is_sensitive) {
      override.is_sensitive = draft.is_sensitive;
    }
    if (
      override.target_column_name !== undefined ||
      override.target_type !== undefined ||
      override.is_sensitive !== undefined
    ) {
      request.overrides.push(override);
    }
  }
  return request;
}

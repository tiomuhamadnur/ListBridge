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
  is_included: boolean;
  display_order: number;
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
  is_included?: boolean;
  display_order?: number;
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
  is_included: boolean;
  display_order: number;
}

export interface ColumnMappingRow extends ColumnDraft {
  display_name: string | null;
  graph_type: string;
  action?: string;
  raw_sample?: unknown;
}

export function suggestedPostgresType(graphType: string): string {
  switch (graphType.trim().toLowerCase()) {
    case "text":
    case "note":
    case "choice":
    case "string":
    case "singleline":
    case "multiline":
      return "TEXT";
    case "boolean":
    case "bool":
    case "yesno":
      return "BOOLEAN";
    case "integer":
    case "int":
    case "counter":
      return "BIGINT";
    case "number":
    case "currency":
      return "NUMERIC";
    case "datetime":
    case "date":
    case "time":
      return "TIMESTAMPTZ";
    default:
      return "JSONB";
  }
}

export const TARGET_TYPE_GROUPS = [
  { labelKey: "typeGroupText", types: ["TEXT", "VARCHAR", "CHAR"] },
  {
    labelKey: "typeGroupNumeric",
    types: [
      "SMALLINT",
      "INTEGER",
      "BIGINT",
      "NUMERIC",
      "REAL",
      "DOUBLE PRECISION",
      "MONEY",
      "OID",
    ],
  },
  {
    labelKey: "typeGroupDateTime",
    types: ["DATE", "TIME", "TIMETZ", "TIMESTAMP", "TIMESTAMPTZ", "INTERVAL"],
  },
  { labelKey: "typeGroupBoolean", types: ["BOOLEAN"] },
  { labelKey: "typeGroupStructured", types: ["UUID", "JSON", "JSONB", "XML"] },
  {
    labelKey: "typeGroupNetwork",
    types: ["INET", "CIDR", "MACADDR", "MACADDR8"],
  },
  { labelKey: "typeGroupBinary", types: ["BYTEA"] },
  {
    labelKey: "typeGroupGeometric",
    types: ["POINT", "LINE", "LSEG", "BOX", "PATH", "POLYGON", "CIRCLE"],
  },
  {
    labelKey: "typeGroupRange",
    types: [
      "INT4RANGE",
      "INT8RANGE",
      "NUMRANGE",
      "TSRANGE",
      "TSTZRANGE",
      "DATERANGE",
    ],
  },
  { labelKey: "typeGroupTextSearch", types: ["TSVECTOR", "TSQUERY"] },
] as const;

export const ALLOWED_TARGET_TYPES = TARGET_TYPE_GROUPS.flatMap(
  (group) => group.types,
);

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
    if (draft.is_included !== current.is_included) {
      override.is_included = draft.is_included;
    }
    if (draft.display_order !== current.display_order) {
      override.display_order = draft.display_order;
    }
    if (
      override.target_column_name !== undefined ||
      override.target_type !== undefined ||
      override.is_sensitive !== undefined ||
      override.is_included !== undefined ||
      override.display_order !== undefined
    ) {
      request.overrides.push(override);
    }
  }
  return request;
}

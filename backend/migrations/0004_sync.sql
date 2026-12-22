CREATE TABLE sync_schedules (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL UNIQUE REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    interval_seconds integer NOT NULL CHECK (interval_seconds > 0),
    timezone text NOT NULL DEFAULT 'UTC',
    is_paused boolean NOT NULL DEFAULT false,
    next_run_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER sync_schedules_set_updated_at
BEFORE UPDATE ON sync_schedules
FOR EACH ROW EXECUTE FUNCTION listbridge_set_updated_at();

CREATE INDEX sync_schedules_due_idx ON sync_schedules (next_run_at)
WHERE is_paused = false;

CREATE TABLE sync_states (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL UNIQUE REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    delta_link text,
    last_cursor text,
    last_success_at timestamptz,
    status text NOT NULL DEFAULT 'idle',
    consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER sync_states_set_updated_at
BEFORE UPDATE ON sync_states
FOR EACH ROW EXECUTE FUNCTION listbridge_set_updated_at();

CREATE TABLE sync_jobs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    job_type text NOT NULL,
    status text NOT NULL DEFAULT 'queued',
    priority integer NOT NULL DEFAULT 0,
    payload jsonb NOT NULL DEFAULT '{}'::jsonb,
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts integer NOT NULL DEFAULT 3 CHECK (max_attempts > 0),
    run_after timestamptz NOT NULL DEFAULT now(),
    locked_by text,
    locked_until timestamptz,
    correlation_id uuid NOT NULL DEFAULT gen_random_uuid(),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER sync_jobs_set_updated_at
BEFORE UPDATE ON sync_jobs
FOR EACH ROW EXECUTE FUNCTION listbridge_set_updated_at();

CREATE INDEX sync_jobs_claim_idx ON sync_jobs (status, run_after, priority DESC);

CREATE TABLE sync_runs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    job_id uuid REFERENCES sync_jobs(id) ON DELETE SET NULL,
    status text NOT NULL,
    items_read integer NOT NULL DEFAULT 0 CHECK (items_read >= 0),
    items_written integer NOT NULL DEFAULT 0 CHECK (items_written >= 0),
    items_deleted integer NOT NULL DEFAULT 0 CHECK (items_deleted >= 0),
    error_code text,
    correlation_id uuid NOT NULL DEFAULT gen_random_uuid(),
    started_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX sync_runs_connection_started_idx ON sync_runs (connection_id, started_at DESC);

CREATE TABLE sync_run_errors (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id uuid NOT NULL REFERENCES sync_runs(id) ON DELETE CASCADE,
    error_code text NOT NULL,
    message text NOT NULL,
    details jsonb,
    occurred_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX sync_run_errors_run_id_idx ON sync_run_errors (run_id);

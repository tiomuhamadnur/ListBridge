ALTER TABLE sync_runs
    ADD COLUMN run_type text NOT NULL DEFAULT 'full'
        CHECK (run_type IN ('full', 'delta', 'reconciliation'));

ALTER TABLE sync_runs
    ADD COLUMN fallback_reason text;

ALTER TABLE sync_states
    ADD COLUMN delta_supported boolean;

CREATE INDEX sync_runs_connection_type_started_idx
    ON sync_runs (connection_id, run_type, started_at DESC);

ALTER TABLE sync_runs
    ADD COLUMN trigger text NOT NULL DEFAULT 'manual',
    ADD COLUMN items_inserted integer NOT NULL DEFAULT 0 CHECK (items_inserted >= 0),
    ADD COLUMN items_updated integer NOT NULL DEFAULT 0 CHECK (items_updated >= 0),
    ADD COLUMN items_skipped integer NOT NULL DEFAULT 0 CHECK (items_skipped >= 0),
    ADD COLUMN pages_read integer NOT NULL DEFAULT 0 CHECK (pages_read >= 0),
    ADD COLUMN batches_applied integer NOT NULL DEFAULT 0 CHECK (batches_applied >= 0),
    ADD COLUMN retry_count integer NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    ADD COLUMN throttling_count integer NOT NULL DEFAULT 0 CHECK (throttling_count >= 0),
    ADD COLUMN schema_version integer CHECK (schema_version IS NULL OR schema_version > 0);

CREATE UNIQUE INDEX sync_runs_one_running_per_connection
    ON sync_runs (connection_id)
    WHERE status = 'running';

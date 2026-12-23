ALTER TABLE sync_runs
    ADD COLUMN heartbeat_at timestamptz NOT NULL DEFAULT now();

CREATE INDEX sync_runs_created_at_idx ON sync_runs (created_at);
CREATE INDEX sync_runs_running_heartbeat_idx
    ON sync_runs (heartbeat_at)
    WHERE status = 'running';
CREATE INDEX sync_jobs_housekeeping_idx
    ON sync_jobs (status, finished_at);
CREATE INDEX schema_changes_created_at_idx
    ON schema_changes (created_at);
CREATE INDEX login_attempts_attempted_at_idx
    ON login_attempts (attempted_at);

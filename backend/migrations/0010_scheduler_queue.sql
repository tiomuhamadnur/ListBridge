ALTER TABLE sync_schedules
    ADD COLUMN job_type text NOT NULL DEFAULT 'incremental'
        CHECK (job_type IN ('full', 'incremental', 'reconcile')),
    ADD COLUMN last_dispatched_at timestamptz,
    ADD COLUMN last_skipped_overlap_at timestamptz;

ALTER TABLE sync_jobs
    ADD COLUMN last_error_code text,
    ADD COLUMN last_error_message text,
    ADD COLUMN started_at timestamptz,
    ADD COLUMN finished_at timestamptz,
    ADD COLUMN retry_after_seconds integer
        CHECK (retry_after_seconds IS NULL OR retry_after_seconds >= 0);

CREATE INDEX sync_jobs_connection_active_idx
    ON sync_jobs (connection_id, status, locked_until);

CREATE INDEX sync_schedules_active_due_idx
    ON sync_schedules (next_run_at)
    WHERE is_paused = false;

INSERT INTO app_settings (key, value, description, is_sensitive)
VALUES (
    'maintenance_mode',
    '{"enabled": false, "reason": null}'::jsonb,
    'Global maintenance mode; stops new sync job dispatch',
    false
)
ON CONFLICT (key) DO NOTHING;

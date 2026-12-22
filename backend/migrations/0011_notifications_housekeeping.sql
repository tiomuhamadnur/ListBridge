ALTER TABLE notification_events
    ADD COLUMN dedupe_key text,
    ADD COLUMN next_attempt_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN severity text NOT NULL DEFAULT 'error';

CREATE UNIQUE INDEX notification_events_dedupe_idx
    ON notification_events (channel_id, event_type, dedupe_key)
    WHERE dedupe_key IS NOT NULL;

CREATE INDEX notification_events_due_idx
    ON notification_events (next_attempt_at, created_at)
    WHERE status = 'pending';

ALTER TABLE notification_channels
    ADD COLUMN last_tested_at timestamptz,
    ADD COLUMN last_test_status text;

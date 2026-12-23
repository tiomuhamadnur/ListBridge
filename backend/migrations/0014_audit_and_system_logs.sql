ALTER TABLE audit_logs
    ADD COLUMN actor_label text;

UPDATE audit_logs a
SET actor_label = u.email
FROM users u
WHERE a.actor_user_id = u.id
  AND a.actor_label IS NULL;

UPDATE audit_logs
SET actor_label = 'worker'
WHERE actor_type = 'worker'
  AND actor_label IS NULL;

UPDATE audit_logs
SET actor_label = 'anonymous'
WHERE actor_type = 'anonymous'
  AND actor_label IS NULL;

CREATE INDEX audit_logs_actor_type_created_idx
    ON audit_logs (actor_type, created_at DESC, id DESC);
CREATE INDEX audit_logs_action_created_idx
    ON audit_logs (action, created_at DESC, id DESC);
CREATE INDEX audit_logs_target_idx
    ON audit_logs (target_type, target_id);
CREATE INDEX audit_logs_correlation_idx
    ON audit_logs (correlation_id);

CREATE TABLE system_logs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    created_at timestamptz NOT NULL DEFAULT now(),
    level text NOT NULL CHECK (level IN ('trace', 'debug', 'info', 'warn', 'error')),
    source text NOT NULL CHECK (source IN ('web', 'worker')),
    component text NOT NULL,
    message text NOT NULL,
    fields jsonb NOT NULL DEFAULT '{}'::jsonb
);

CREATE INDEX system_logs_created_at_idx
    ON system_logs (created_at DESC, id DESC);
CREATE INDEX system_logs_level_created_idx
    ON system_logs (level, created_at DESC, id DESC);
CREATE INDEX system_logs_source_created_idx
    ON system_logs (source, created_at DESC, id DESC);

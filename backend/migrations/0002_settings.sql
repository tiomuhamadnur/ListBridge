CREATE TABLE app_settings (
    key text PRIMARY KEY,
    value jsonb NOT NULL,
    description text,
    is_sensitive boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER app_settings_set_updated_at
BEFORE UPDATE ON app_settings
FOR EACH ROW EXECUTE FUNCTION listbridge_set_updated_at();

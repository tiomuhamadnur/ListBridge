ALTER TABLE schema_mappings
    ADD COLUMN last_validated_at timestamptz,
    ADD COLUMN metadata_column_count integer NOT NULL DEFAULT 0 CHECK (metadata_column_count >= 0);

ALTER TABLE schema_mappings
    DROP CONSTRAINT schema_mappings_connection_id_target_table_key;

ALTER TABLE schema_mappings
    ADD CONSTRAINT schema_mappings_connection_id_key UNIQUE (connection_id);

CREATE TABLE schema_changes (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    target_schema text NOT NULL,
    target_table text NOT NULL,
    operation text NOT NULL,
    object_name text,
    from_type text,
    to_type text,
    metadata_validated boolean NOT NULL DEFAULT false,
    details jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX schema_changes_connection_created_idx
    ON schema_changes (connection_id, created_at DESC);

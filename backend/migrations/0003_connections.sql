CREATE TABLE sharepoint_connections (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text NOT NULL UNIQUE,
    site_url text NOT NULL,
    list_id text NOT NULL,
    tenant_id text,
    client_id text NOT NULL,
    credential_ciphertext bytea,
    credential_nonce bytea,
    credential_tag bytea,
    key_version text,
    is_enabled boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (
        (credential_ciphertext IS NULL AND credential_nonce IS NULL AND credential_tag IS NULL)
        OR
        (credential_ciphertext IS NOT NULL AND credential_nonce IS NOT NULL AND credential_tag IS NOT NULL AND key_version IS NOT NULL)
    )
);

CREATE TRIGGER sharepoint_connections_set_updated_at
BEFORE UPDATE ON sharepoint_connections
FOR EACH ROW EXECUTE FUNCTION listbridge_set_updated_at();

CREATE TABLE sharepoint_column_mappings (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    graph_field_name text NOT NULL,
    target_column_name text NOT NULL,
    graph_type text NOT NULL,
    target_type text NOT NULL,
    is_sensitive boolean NOT NULL DEFAULT false,
    is_primary_key boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (connection_id, graph_field_name),
    UNIQUE (connection_id, target_column_name)
);

CREATE TABLE schema_mappings (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    connection_id uuid NOT NULL REFERENCES sharepoint_connections(id) ON DELETE CASCADE,
    target_schema text NOT NULL DEFAULT 'public',
    target_table text NOT NULL,
    source_identity_field text NOT NULL,
    version integer NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (connection_id, target_table)
);

ALTER TABLE sharepoint_column_mappings
    ADD COLUMN is_included boolean NOT NULL DEFAULT true,
    ADD COLUMN display_order integer NOT NULL DEFAULT 0 CHECK (display_order >= 0);

WITH ranked AS (
    SELECT
        id,
        row_number() OVER (PARTITION BY connection_id ORDER BY graph_field_name) - 1 AS position
    FROM sharepoint_column_mappings
)
UPDATE sharepoint_column_mappings AS mappings
SET display_order = ranked.position::integer
FROM ranked
WHERE mappings.id = ranked.id;

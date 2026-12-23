import { useState } from "react";
import { usePreferences } from "../app/PreferencesProvider";
import {
  TARGET_TYPE_GROUPS,
  suggestedPostgresType,
  type ColumnMappingRow,
} from "../lib/schema";
import { Icon } from "./Icon";

function displayRaw(value: unknown): string {
  if (value === undefined || value === null || value === "") return "—";
  if (typeof value === "string") return value;
  return JSON.stringify(value);
}

export function ColumnMappingEditor({
  rows,
  onChange,
  disabled = false,
}: {
  rows: ColumnMappingRow[];
  onChange: (rows: ColumnMappingRow[]) => void;
  disabled?: boolean;
}) {
  const { t } = usePreferences();
  const [draggedField, setDraggedField] = useState<string | null>(null);
  const orderedRows = [...rows].sort(
    (left, right) => left.display_order - right.display_order,
  );

  function updateRow(field: string, patch: Partial<ColumnMappingRow>) {
    onChange(
      orderedRows.map((row) =>
        row.graph_field_name === field ? { ...row, ...patch } : row,
      ),
    );
  }

  function moveRow(field: string, targetIndex: number) {
    const sourceIndex = orderedRows.findIndex(
      (row) => row.graph_field_name === field,
    );
    if (
      sourceIndex < 0 ||
      targetIndex < 0 ||
      targetIndex >= orderedRows.length ||
      sourceIndex === targetIndex
    ) {
      return;
    }
    const reordered = [...orderedRows];
    const [moved] = reordered.splice(sourceIndex, 1);
    reordered.splice(targetIndex, 0, moved);
    onChange(
      reordered.map((row, display_order) => ({ ...row, display_order })),
    );
  }

  return (
    <div className="mt-4 overflow-x-auto rounded-xl border border-[var(--lb-border)]">
      <table className="lb-table min-w-[78rem]">
        <thead>
          <tr>
            <th>{t("columnPosition")}</th>
            <th>{t("columns")}</th>
            <th>{t("targetColumn")}</th>
            <th>{t("targetType")}</th>
            <th>{t("includeColumn")}</th>
            <th>{t("sensitiveColumn")}</th>
            <th>{t("rawSample")}</th>
          </tr>
        </thead>
        <tbody>
          {orderedRows.map((row, index) => {
            const suggestedType = suggestedPostgresType(row.graph_type);
            const raw = displayRaw(row.raw_sample);
            return (
              <tr
                key={row.graph_field_name}
                onDragOver={(event) => {
                  if (draggedField) event.preventDefault();
                }}
                onDrop={(event) => {
                  event.preventDefault();
                  if (draggedField) moveRow(draggedField, index);
                  setDraggedField(null);
                }}
                className={`${!row.is_included ? "opacity-55" : ""} ${draggedField === row.graph_field_name ? "bg-[var(--lb-surface-alt)]" : ""}`}
              >
                <td>
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      draggable={!disabled}
                      aria-label={`${t("dragColumn")}: ${row.graph_field_name}`}
                      className="cursor-grab rounded px-1 text-lg leading-none lb-muted active:cursor-grabbing"
                      onDragStart={(event) => {
                        setDraggedField(row.graph_field_name);
                        event.dataTransfer.effectAllowed = "move";
                        event.dataTransfer.setData(
                          "text/plain",
                          row.graph_field_name,
                        );
                      }}
                      onDragEnd={() => setDraggedField(null)}
                      disabled={disabled}
                    >
                      ⠿
                    </button>
                    <span className="min-w-5 text-center text-xs lb-muted">
                      {index + 1}
                    </span>
                    <div className="flex">
                      <button
                        type="button"
                        className="lb-icon-button"
                        aria-label={`${t("moveUp")}: ${row.graph_field_name}`}
                        disabled={disabled || index === 0}
                        onClick={() => moveRow(row.graph_field_name, index - 1)}
                      >
                        <Icon
                          name="arrowRight"
                          className="size-3.5 -rotate-90"
                        />
                      </button>
                      <button
                        type="button"
                        className="lb-icon-button"
                        aria-label={`${t("moveDown")}: ${row.graph_field_name}`}
                        disabled={disabled || index === orderedRows.length - 1}
                        onClick={() => moveRow(row.graph_field_name, index + 1)}
                      >
                        <Icon
                          name="arrowRight"
                          className="size-3.5 rotate-90"
                        />
                      </button>
                    </div>
                  </div>
                </td>
                <td>
                  <p className="font-mono text-xs font-semibold">
                    {row.graph_field_name}
                  </p>
                  {row.display_name ? (
                    <p className="mt-1 text-xs lb-muted">{row.display_name}</p>
                  ) : null}
                  <p className="mt-1 text-xs lb-muted">{row.graph_type}</p>
                  {row.action ? (
                    <span className="mt-1 inline-block lb-badge">
                      {row.action}
                    </span>
                  ) : null}
                </td>
                <td>
                  <input
                    value={row.target_column_name}
                    onChange={(event) =>
                      updateRow(row.graph_field_name, {
                        target_column_name: event.target.value
                          .toLowerCase()
                          .replace(/[^a-z0-9_]+/g, "_")
                          .replace(/_+/g, "_")
                          .replace(/^_+|_+$/g, ""),
                      })
                    }
                    placeholder={row.graph_field_name}
                    className="lb-input mt-0 min-w-40 py-2 font-mono text-xs"
                    aria-label={`${t("targetColumn")}: ${row.graph_field_name}`}
                    disabled={disabled || !row.is_included}
                  />
                </td>
                <td>
                  <select
                    value={row.target_type}
                    onChange={(event) =>
                      updateRow(row.graph_field_name, {
                        target_type: event.target.value,
                      })
                    }
                    className="lb-input mt-0 min-w-48 py-2 font-mono text-xs"
                    aria-label={`${t("targetType")}: ${row.graph_field_name}`}
                    disabled={disabled || !row.is_included}
                  >
                    <option value="">
                      {t("automatic")} ({suggestedType})
                    </option>
                    {TARGET_TYPE_GROUPS.map((group) => (
                      <optgroup key={group.labelKey} label={t(group.labelKey)}>
                        {group.types.map((type) => (
                          <option key={type} value={type}>
                            {type}
                          </option>
                        ))}
                      </optgroup>
                    ))}
                  </select>
                </td>
                <td className="text-center">
                  <label className="inline-flex items-center gap-2 text-xs">
                    <input
                      type="checkbox"
                      checked={row.is_included}
                      onChange={(event) =>
                        updateRow(row.graph_field_name, {
                          is_included: event.target.checked,
                        })
                      }
                      className="size-4 accent-[var(--lb-accent)]"
                      aria-label={`${t("includeColumn")}: ${row.graph_field_name}`}
                      disabled={disabled}
                    />
                    <span>{row.is_included ? t("included") : t("hidden")}</span>
                  </label>
                </td>
                <td className="text-center">
                  <input
                    type="checkbox"
                    checked={row.is_sensitive}
                    onChange={(event) =>
                      updateRow(row.graph_field_name, {
                        is_sensitive: event.target.checked,
                      })
                    }
                    className="size-4 accent-[var(--lb-accent)]"
                    aria-label={`${t("sensitiveColumn")}: ${row.graph_field_name}`}
                    disabled={disabled || !row.is_included}
                  />
                </td>
                <td className="max-w-72 truncate text-xs lb-muted" title={raw}>
                  {raw}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { Icon } from "../components/Icon";
import { DeleteConnectionDialog } from "../components/DeleteConnectionDialog";
import {
  ApiError,
  fetchConnectionData,
  fetchConnections,
  type ConnectionDataColumn,
  type ConnectionDataFilter,
  type ConnectionDataParams,
} from "../lib/api";

interface FilterRow {
  key: string;
  column: string;
  op: string;
  value: string;
}

function defaultOperator(column: ConnectionDataColumn): string {
  return column.filter_kind === "text" ? "contains" : "eq";
}

function operatorsFor(column: ConnectionDataColumn): string[] {
  if (column.filter_kind === "boolean") {
    return ["eq", "neq", "is_null", "not_null"];
  }
  if (column.filter_kind === "number" || column.filter_kind === "date") {
    return ["eq", "neq", "gt", "gte", "lt", "lte", "is_null", "not_null"];
  }
  return [
    "contains",
    "eq",
    "neq",
    "starts_with",
    "ends_with",
    "is_null",
    "not_null",
  ];
}

export function ConnectionData() {
  const { id = "" } = useParams();
  const { user } = useAuth();
  const { t } = usePreferences();
  const canRead = user?.permissions.includes("connections.read") ?? false;
  const canManageSchema = user?.permissions.includes("schema.manage") ?? false;

  const connections = useQuery({
    queryKey: ["connections"],
    queryFn: fetchConnections,
    enabled: canRead,
  });
  const connection = connections.data?.find((item) => item.id === id);

  const [searchDraft, setSearchDraft] = useState("");
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(50);
  const [offset, setOffset] = useState(0);
  const [sort, setSort] = useState<string | undefined>();
  const [direction, setDirection] = useState<"asc" | "desc">("desc");
  const [filterRows, setFilterRows] = useState<FilterRow[]>([]);
  const [appliedFilters, setAppliedFilters] = useState<ConnectionDataFilter[]>(
    [],
  );

  useEffect(() => {
    const timer = setTimeout(() => {
      setSearch(searchDraft.trim());
      setOffset(0);
    }, 350);
    return () => clearTimeout(timer);
  }, [searchDraft]);

  const params: ConnectionDataParams = {
    search: search || undefined,
    limit,
    offset,
    sort,
    direction: sort ? direction : undefined,
    filters: appliedFilters.length ? appliedFilters : undefined,
  };
  const dataQuery = useQuery({
    queryKey: ["connection-data", id, params],
    queryFn: () => fetchConnectionData(id, params),
    enabled: Boolean(id) && canRead,
  });
  const data = dataQuery.data;
  const columns = data?.columns ?? [];

  function operatorLabel(op: string): string {
    const labels: Record<string, string> = {
      contains: t("opContains"),
      eq: t("opEquals"),
      neq: t("opNotEquals"),
      gt: t("opGreaterThan"),
      gte: t("opGreaterOrEqual"),
      lt: t("opLessThan"),
      lte: t("opLessOrEqual"),
      starts_with: t("opStartsWith"),
      ends_with: t("opEndsWith"),
      is_null: t("opIsNull"),
      not_null: t("opNotNull"),
    };
    return labels[op] ?? op;
  }

  function addFilter() {
    const column = columns[0];
    if (!column) {
      return;
    }
    setFilterRows((rows) => [
      ...rows,
      {
        key: `${Date.now()}-${rows.length}`,
        column: column.name,
        op: defaultOperator(column),
        value: column.filter_kind === "boolean" ? "true" : "",
      },
    ]);
  }

  function updateFilter(key: string, patch: Partial<FilterRow>) {
    setFilterRows((rows) =>
      rows.map((row) => {
        if (row.key !== key) {
          return row;
        }
        const next = { ...row, ...patch };
        if (patch.column) {
          const column = columns.find((item) => item.name === patch.column);
          if (column) {
            next.op = defaultOperator(column);
            next.value = column.filter_kind === "boolean" ? "true" : "";
          }
        }
        return next;
      }),
    );
  }

  function applyFilters() {
    setAppliedFilters(
      filterRows
        .filter(
          (row) =>
            row.column &&
            row.op &&
            (row.op === "is_null" || row.op === "not_null" || row.value),
        )
        .map((row) => ({
          column: row.column,
          op: row.op,
          value:
            row.op === "is_null" || row.op === "not_null"
              ? undefined
              : row.value,
        })),
    );
    setOffset(0);
  }

  function resetFilters() {
    setFilterRows([]);
    setAppliedFilters([]);
    setOffset(0);
  }

  function toggleSort(column: string) {
    if (sort === column) {
      setDirection((current) => (current === "asc" ? "desc" : "asc"));
    } else {
      setSort(column);
      setDirection("asc");
    }
    setOffset(0);
  }

  function cellText(value: unknown): string {
    if (value === null || value === undefined) {
      return "—";
    }
    if (typeof value === "boolean") {
      return value ? t("booleanTrue") : t("booleanFalse");
    }
    if (typeof value === "object") {
      return JSON.stringify(value);
    }
    return String(value);
  }

  const error = dataQuery.error;
  const schemaMissing =
    error instanceof ApiError &&
    (error.code === "schema_not_configured" ||
      error.code === "target_table_missing");
  const total = data?.total ?? 0;
  const page = Math.floor(offset / limit) + 1;
  const pages = Math.max(1, Math.ceil(total / limit));

  if (!canRead) {
    return (
      <div className="lb-card p-5">
        <p className="text-sm lb-muted">{t("permissionsRequired")}</p>
      </div>
    );
  }

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="text-xs font-semibold uppercase tracking-widest text-[var(--lb-accent)]">
            <Link to={`/connections/${id}`} className="lb-link hover:underline">
              {t("connectionDetail")}
            </Link>{" "}
            / {t("data")}
          </p>
          <div className="mt-2 flex items-center gap-3">
            <span className="lb-page-heading-icon">
              <Icon name="database" className="size-5" />
            </span>
            <h1 className="text-2xl font-bold tracking-tight">
              {connection?.name ?? t("data")}
            </h1>
          </div>
          {data ? (
            <p className="mt-1 text-xs lb-muted">
              {data.target_schema}.{data.target_table}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          {canManageSchema ? (
            <Link
              to={`/schema?connection_id=${encodeURIComponent(id)}`}
              className="lb-btn"
            >
              <Icon name="schema" className="size-4" />
              {t("schema")}
            </Link>
          ) : null}
          <Link to={`/connections/${id}`} className="lb-btn">
            <Icon name="connections" className="size-4" />
            {t("openDetail")}
          </Link>
          {connection ? (
            <DeleteConnectionDialog connection={connection} />
          ) : null}
        </div>
      </div>

      <section className="lb-card p-4">
        <div className="grid gap-3 lg:grid-cols-[2fr_1fr]">
          <label className="lb-label">
            {t("search")}
            <input
              value={searchDraft}
              onChange={(event) => setSearchDraft(event.target.value)}
              placeholder={t("searchPlaceholder")}
              className="lb-input"
            />
          </label>
          <label className="lb-label">
            {t("rowsPerPage")}
            <select
              value={limit}
              onChange={(event) => {
                setLimit(Number(event.target.value));
                setOffset(0);
              }}
              className="lb-input"
            >
              {[25, 50, 100, 200].map((size) => (
                <option key={size} value={size}>
                  {size}
                </option>
              ))}
            </select>
          </label>
        </div>
      </section>

      <section className="lb-card p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{t("filters")}</h2>
          <button
            type="button"
            onClick={addFilter}
            disabled={!columns.length}
            className="lb-btn py-1 text-xs"
          >
            {t("addFilter")}
          </button>
        </div>
        {filterRows.length ? (
          <div className="mt-3 space-y-2">
            {filterRows.map((row) => {
              const column =
                columns.find((item) => item.name === row.column) ?? columns[0];
              if (!column) {
                return null;
              }
              const nullable = row.op === "is_null" || row.op === "not_null";
              return (
                <div
                  key={row.key}
                  className="grid gap-2 rounded-lg border border-[var(--lb-border)] p-2 sm:grid-cols-[2fr_1.5fr_2fr_auto]"
                >
                  <select
                    value={row.column}
                    onChange={(event) =>
                      updateFilter(row.key, { column: event.target.value })
                    }
                    className="lb-input mt-0"
                    aria-label={t("filterColumn")}
                  >
                    {columns.map((item) => (
                      <option key={item.name} value={item.name}>
                        {item.name}
                      </option>
                    ))}
                  </select>
                  <select
                    value={row.op}
                    onChange={(event) =>
                      updateFilter(row.key, { op: event.target.value })
                    }
                    className="lb-input mt-0"
                    aria-label={t("filterOperator")}
                  >
                    {operatorsFor(column).map((op) => (
                      <option key={op} value={op}>
                        {operatorLabel(op)}
                      </option>
                    ))}
                  </select>
                  {nullable ? (
                    <span className="self-center text-xs lb-muted">—</span>
                  ) : column.filter_kind === "boolean" ? (
                    <select
                      value={row.value}
                      onChange={(event) =>
                        updateFilter(row.key, { value: event.target.value })
                      }
                      className="lb-input mt-0"
                      aria-label={t("filterValue")}
                    >
                      <option value="true">{t("booleanTrue")}</option>
                      <option value="false">{t("booleanFalse")}</option>
                    </select>
                  ) : (
                    <input
                      type={
                        column.filter_kind === "number"
                          ? "number"
                          : column.filter_kind === "date"
                            ? "date"
                            : "text"
                      }
                      value={row.value}
                      onChange={(event) =>
                        updateFilter(row.key, { value: event.target.value })
                      }
                      className="lb-input mt-0"
                      aria-label={t("filterValue")}
                    />
                  )}
                  <button
                    type="button"
                    onClick={() =>
                      setFilterRows((rows) =>
                        rows.filter((item) => item.key !== row.key),
                      )
                    }
                    className="lb-btn py-1 text-xs"
                  >
                    {t("cancel")}
                  </button>
                </div>
              );
            })}
          </div>
        ) : (
          <p className="mt-3 text-xs lb-muted">{t("addFilter")}</p>
        )}
        <div className="mt-3 flex flex-wrap gap-2">
          <button
            type="button"
            onClick={applyFilters}
            disabled={!filterRows.length}
            className="lb-btn lb-btn-primary py-1 text-xs"
          >
            {t("applyFilters")}
          </button>
          <button
            type="button"
            onClick={resetFilters}
            disabled={!filterRows.length && !appliedFilters.length}
            className="lb-btn py-1 text-xs"
          >
            {t("resetFilters")}
          </button>
        </div>
      </section>

      {dataQuery.isError ? (
        schemaMissing ? (
          <section className="lb-card p-5">
            <p className="text-sm text-[var(--lb-warn)]">
              {t("schemaNotReady")}
            </p>
            <Link
              to={`/schema?connection_id=${encodeURIComponent(id)}`}
              className="lb-btn lb-btn-primary mt-3 inline-block"
            >
              {t("goToSchema")}
            </Link>
          </section>
        ) : (
          <p className="lb-alert-error">
            {t("dataLoadFailed")} {error instanceof Error ? error.message : ""}
          </p>
        )
      ) : null}

      <section className="lb-card p-0">
        {dataQuery.isPending ? (
          <p className="p-5 text-sm lb-muted">{t("loading")}</p>
        ) : data && data.rows.length ? (
          <>
            <div className="overflow-x-auto">
              <table className="lb-table">
                <thead>
                  <tr>
                    {columns.map((column) => (
                      <th key={column.name} className="whitespace-nowrap">
                        <button
                          type="button"
                          onClick={() => toggleSort(column.name)}
                          className="font-semibold hover:underline"
                        >
                          {column.name}
                          {sort === column.name
                            ? direction === "asc"
                              ? " ↑"
                              : " ↓"
                            : ""}
                        </button>
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {data.rows.map((row, index) => (
                    <tr key={String(row.sharepoint_item_id ?? index)}>
                      {columns.map((column) => {
                        const text = cellText(row[column.name]);
                        return (
                          <td
                            key={column.name}
                            title={text}
                            className="max-w-96 truncate font-mono text-xs"
                          >
                            {text}
                          </td>
                        );
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--lb-border)] p-3 text-xs lb-muted">
              <span>
                {t("totalRows")}: {total} · {page}/{pages}
              </span>
              <div className="flex gap-2">
                <button
                  type="button"
                  onClick={() => setOffset(Math.max(0, offset - limit))}
                  disabled={offset === 0}
                  className="lb-btn py-1 text-xs"
                >
                  {t("previous")}
                </button>
                <button
                  type="button"
                  onClick={() => setOffset(offset + limit)}
                  disabled={offset + limit >= total}
                  className="lb-btn py-1 text-xs"
                >
                  {t("nextPage")}
                </button>
              </div>
            </div>
          </>
        ) : dataQuery.isSuccess ? (
          <div className="p-5">
            <p className="text-sm lb-muted">{t("noData")}</p>
            <p className="mt-1 text-xs lb-muted">{t("noDataHint")}</p>
            <Link
              to={`/connections/${id}`}
              className="lb-link mt-3 inline-block text-sm hover:underline"
            >
              {t("openDetail")}
            </Link>
          </div>
        ) : null}
      </section>
    </div>
  );
}

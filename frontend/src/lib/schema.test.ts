import { afterEach, describe, expect, it, vi } from "vitest";
import {
  buildPlanRequest,
  postSchema,
  readApiError,
  type SchemaPlan,
} from "./schema";

function mockResponse(body: unknown, ok = true): Response {
  return {
    ok,
    status: ok ? 200 : 409,
    json: async () => body,
  } as unknown as Response;
}

function samplePlan(): SchemaPlan {
  return {
    connection_id: "conn-1",
    target_schema: "public",
    target_table: "items",
    source_identity_field: "sharepoint_item_id",
    version: 1,
    create_table: true,
    metadata_complete: true,
    metadata_column_count: 2,
    columns: [
      {
        graph_field_name: "Title",
        display_name: "Title",
        graph_type: "text",
        target_column_name: "title",
        target_type: "TEXT",
        action: "create",
        previous_column_name: null,
        previous_type: null,
        is_sensitive: false,
        is_included: true,
        display_order: 0,
      },
      {
        graph_field_name: "Count",
        display_name: "Count",
        graph_type: "number",
        target_column_name: "count",
        target_type: "BIGINT",
        action: "create",
        previous_column_name: null,
        previous_type: null,
        is_sensitive: false,
        is_included: true,
        display_order: 1,
      },
    ],
    ddl: [],
    warnings: [],
  };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("schema API helpers", () => {
  it("reads error message from API body", async () => {
    expect(
      await readApiError(
        mockResponse(
          { error: "unsafe_type_change", message: "not allowed" },
          false,
        ),
      ),
    ).toBe("not allowed");
  });

  it("sends CSRF token when previewing a plan", async () => {
    const plan = samplePlan();
    const fetchMock = vi.fn(async () => mockResponse(plan));
    vi.stubGlobal("fetch", fetchMock);

    const result = await postSchema("conn-1", "preview", "token-1", {
      overrides: [],
    });

    expect(result).toEqual(plan);
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/connections/conn-1/schema/preview",
      expect.objectContaining({
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-csrf-token": "token-1",
        },
      }),
    );
  });

  it("builds overrides only for changed columns and target table", () => {
    const plan = samplePlan();
    const request = buildPlanRequest(plan, "custom_items", [
      {
        graph_field_name: "Title",
        target_column_name: "item_title",
        target_type: "TEXT",
        is_sensitive: true,
        is_included: false,
        display_order: 1,
      },
      {
        graph_field_name: "Count",
        target_column_name: "count",
        target_type: "BIGINT",
        is_sensitive: false,
        is_included: true,
        display_order: 0,
      },
    ]);

    expect(request).toEqual({
      target_table: "custom_items",
      overrides: [
        {
          graph_field_name: "Title",
          target_column_name: "item_title",
          is_sensitive: true,
          is_included: false,
          display_order: 1,
        },
        {
          graph_field_name: "Count",
          display_order: 0,
        },
      ],
    });
  });
});

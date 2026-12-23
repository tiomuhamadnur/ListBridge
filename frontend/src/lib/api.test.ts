import { afterEach, describe, expect, it, vi } from "vitest";
import {
  apiRequest,
  buildConnectionDataPath,
  createBackup,
  deleteConnection,
  readApiError,
  testConnection,
} from "./api";

afterEach(() => {
  vi.restoreAllMocks();
});

function mockResponse(body: unknown, ok = true): Response {
  return {
    ok,
    status: ok ? 200 : 403,
    json: async () => body,
  } as unknown as Response;
}

describe("api client", () => {
  it("sends CSRF token on credential test without exposing password in URL", async () => {
    const fetchMock = vi.fn().mockResolvedValue(mockResponse({ ok: true }));
    vi.stubGlobal("fetch", fetchMock);

    await testConnection(
      {
        site_url: "https://contoso.sharepoint.com/sites/ops",
        list_name: "Tickets",
        username: "svc@example.com",
        password: "top-secret",
      },
      "csrf-token",
    );

    const [url, options] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe("/api/connections/test");
    expect(url).not.toContain("top-secret");
    expect((options.headers as Record<string, string>)["x-csrf-token"]).toBe(
      "csrf-token",
    );
    expect(options.body).toContain("top-secret");
  });

  it("reads API error messages", async () => {
    expect(
      await readApiError(mockResponse({ error: "maintenance_mode" }, false)),
    ).toBe("maintenance_mode");
  });

  it("throws API error on non-ok responses", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(mockResponse({ error: "forbidden" }, false)),
    );
    await expect(apiRequest("/api/connections")).rejects.toMatchObject({
      code: "forbidden",
      status: 403,
    });
  });

  it("builds data query paths with filters and pagination", () => {
    const path = buildConnectionDataPath("conn-1", {
      search: " alpha ",
      limit: 25,
      offset: 50,
      sort: "title",
      direction: "asc",
      filters: [{ column: "status", op: "eq", value: "open" }],
    });
    expect(path).toContain("/api/connections/conn-1/data?");
    expect(path).toContain("search=alpha");
    expect(path).toContain("limit=25");
    expect(path).toContain("offset=50");
    expect(path).toContain("sort=title");
    expect(path).toContain("direction=asc");
    expect(decodeURIComponent(path)).toContain(
      'filters=[{"column":"status","op":"eq","value":"open"}]',
    );
  });

  it("deletes a connection with CSRF and no request body", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(mockResponse({ ok: true, dropped_tables: [] }));
    vi.stubGlobal("fetch", fetchMock);

    await deleteConnection("conn-1", "csrf-token");

    const [url, options] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe("/api/connections/conn-1");
    expect(options.method).toBe("DELETE");
    expect((options.headers as Record<string, string>)["x-csrf-token"]).toBe(
      "csrf-token",
    );
    expect(options.body).toBeUndefined();
  });

  it("creates a backup with CSRF and no secret in the request body", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValue(mockResponse({ id: "backup-1", status: "completed" }));
    vi.stubGlobal("fetch", fetchMock);

    await createBackup("csrf-token");

    const [url, options] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(url).toBe("/api/backups");
    expect(options.method).toBe("POST");
    expect((options.headers as Record<string, string>)["x-csrf-token"]).toBe(
      "csrf-token",
    );
    expect(options.body).toBeUndefined();
  });
});

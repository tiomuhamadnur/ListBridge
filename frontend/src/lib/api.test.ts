import { afterEach, describe, expect, it, vi } from "vitest";
import { apiRequest, readApiError, testConnection } from "./api";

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
    await expect(apiRequest("/api/connections")).rejects.toThrow("forbidden");
  });
});

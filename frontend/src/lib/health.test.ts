import { describe, expect, it } from "vitest";
import { healthLabel } from "./health";

describe("healthLabel", () => {
  it("labels healthy API", () => {
    expect(healthLabel("ok")).toBe("API aktif");
  });

  it("labels unhealthy API", () => {
    expect(healthLabel("down")).toBe("API tidak tersedia");
  });
});

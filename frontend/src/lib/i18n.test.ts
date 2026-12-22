import { describe, expect, it } from "vitest";
import { en, id, translate } from "./i18n";

describe("i18n", () => {
  it("has matching keys in Indonesian and English", () => {
    expect(Object.keys(en).sort()).toEqual(Object.keys(id).sort());
  });

  it("translates known keys", () => {
    expect(translate("id", "appName")).toBe("ListBridge");
    expect(translate("en", "addList")).toBe("Add List");
  });

  it("warns that credentials are never shown again", () => {
    expect(translate("id", "credentialWarning")).toContain("tidak pernah");
    expect(translate("en", "credentialWarning")).toContain("never shown again");
  });
});

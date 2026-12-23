import { describe, expect, it } from "vitest";
import { parseSharePointListUrl } from "./sharepoint";

describe("parseSharePointListUrl", () => {
  it("extracts a personal site and List name from a full URL", () => {
    expect(
      parseSharePointListUrl(
        "https://jakartamrt-my.sharepoint.com/personal/ayasir_jakartamrt_co_id/Lists/Gangguan%20RSISM/AllItems.aspx?env=WebViewList",
      ),
    ).toEqual({
      siteUrl:
        "https://jakartamrt-my.sharepoint.com/personal/ayasir_jakartamrt_co_id",
      listName: "Gangguan RSISM",
    });
  });

  it("extracts a team site and leaves the List empty for a site URL", () => {
    expect(
      parseSharePointListUrl(
        "https://contoso.sharepoint.com/sites/Ops/Shared%20Documents",
      ),
    ).toEqual({
      siteUrl: "https://contoso.sharepoint.com/sites/Ops",
      listName: "",
    });
  });

  it("rejects non-HTTPS and malformed input", () => {
    expect(
      parseSharePointListUrl("http://contoso.sharepoint.com/sites/Ops"),
    ).toBeNull();
    expect(parseSharePointListUrl("not a url")).toBeNull();
    expect(parseSharePointListUrl("")).toBeNull();
    expect(
      parseSharePointListUrl(
        "https://contoso.sharepoint.com/sites/Ops%ZZ/Lists/Items",
      ),
    ).toBeNull();
  });

  it("keeps encoded site path and decodes only values", () => {
    expect(
      parseSharePointListUrl(
        "https://contoso.sharepoint.com/sites/My%20Site/Lists/Daftar%20Tiket/AllItems.aspx",
      ),
    ).toEqual({
      siteUrl: "https://contoso.sharepoint.com/sites/My%20Site",
      listName: "Daftar Tiket",
    });
  });
});

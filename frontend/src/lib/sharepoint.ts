export interface ParsedSharePointListUrl {
  siteUrl: string;
  listName: string;
}

export function parseSharePointListUrl(
  raw: string,
): ParsedSharePointListUrl | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return null;
  }
  if (url.protocol !== "https:") {
    return null;
  }
  let segments: { raw: string; decoded: string }[];
  try {
    segments = url.pathname
      .split("/")
      .filter(Boolean)
      .map((raw) => ({ raw, decoded: decodeURIComponent(raw) }));
  } catch {
    return null;
  }
  const rootIndex = segments.findIndex((segment) =>
    ["sites", "teams", "personal"].includes(segment.decoded.toLowerCase()),
  );
  if (rootIndex === -1 || segments.length <= rootIndex + 1) {
    return null;
  }
  const siteUrl = `${url.origin}/${segments
    .slice(0, rootIndex + 2)
    .map((segment) => segment.raw)
    .join("/")}`;
  const listsIndex = segments.findIndex(
    (segment, index) =>
      index > rootIndex + 1 && segment.decoded.toLowerCase() === "lists",
  );
  const listName =
    listsIndex !== -1 && segments[listsIndex + 1]
      ? segments[listsIndex + 1].decoded
      : "";
  return { siteUrl, listName };
}

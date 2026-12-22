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
  const segments = url.pathname
    .split("/")
    .filter(Boolean)
    .map((segment) => decodeURIComponent(segment));
  const rootIndex = segments.findIndex((segment) =>
    ["sites", "teams", "personal"].includes(segment.toLowerCase()),
  );
  if (rootIndex === -1 || segments.length <= rootIndex + 1) {
    return null;
  }
  const siteUrl = `${url.origin}/${segments.slice(0, rootIndex + 2).join("/")}`;
  const listsIndex = segments.findIndex(
    (segment, index) =>
      index > rootIndex + 1 && segment.toLowerCase() === "lists",
  );
  const listName =
    listsIndex !== -1 && segments[listsIndex + 1]
      ? segments[listsIndex + 1]
      : "";
  return { siteUrl, listName };
}

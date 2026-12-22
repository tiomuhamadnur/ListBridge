export function healthLabel(status: string): string {
  return status === "ok" ? "API aktif" : "API tidak tersedia";
}

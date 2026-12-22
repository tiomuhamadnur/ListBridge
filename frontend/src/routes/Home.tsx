import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { healthLabel } from "../lib/health";

interface HealthResponse {
  status: string;
}

async function fetchHealth(): Promise<HealthResponse> {
  const response = await fetch("/api/health/live");
  if (!response.ok) {
    throw new Error("health check failed");
  }
  return { status: await response.text() };
}

export function Home() {
  const { user, logout } = useAuth();
  const { data, isLoading, isError } = useQuery({
    queryKey: ["health"],
    queryFn: fetchHealth,
  });

  const label = isLoading
    ? "Memeriksa API…"
    : isError
      ? "API tidak tersedia"
      : healthLabel(data?.status ?? "");

  return (
    <main className="flex min-h-screen items-center justify-center bg-slate-950 p-6 text-slate-100">
      <section className="w-full max-w-xl rounded-2xl border border-slate-700 bg-slate-900 p-8 shadow-xl">
        <p className="text-xs font-semibold uppercase tracking-widest text-sky-400">
          ListBridge
        </p>
        <h1 className="mt-2 text-2xl font-bold">
          Railway Signaling &amp; Telecommunication Maintenance
        </h1>
        <p className="mt-6 text-sm text-slate-300">Status API: {label}</p>
        <p className="mt-2 text-sm text-slate-300">
          Masuk sebagai: {user?.email}
        </p>
        <p className="mt-1 text-xs text-slate-500">
          {user?.permissions.length} permission aktif
        </p>
        {user?.permissions.includes("schema.manage") ? (
          <Link
            to="/schema"
            className="mt-6 inline-block rounded-lg bg-sky-600 px-4 py-2 text-sm font-semibold text-white"
          >
            Kelola column mapping
          </Link>
        ) : null}
        <button
          type="button"
          onClick={() => void logout()}
          className="mt-6 rounded-lg border border-slate-600 px-4 py-2 text-sm text-slate-200"
        >
          Keluar
        </button>
        <p className="mt-6 text-xs text-slate-500">
          Dashboard dan fitur sinkronisasi menyusul.
        </p>
      </section>
    </main>
  );
}

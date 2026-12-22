# Phase 1 Summary — Repository, tooling, dan Docker skeleton

Status: **selesai**.

## Acceptance criteria

1. `docker compose` dev dapat menjalankan stack — **lulus**.
   - Command: `docker compose -f compose.dev.yml up --build -d`
   - Hasil: `listbridge-dev-postgres-1` healthy; `listbridge-dev-app-1` healthy.
2. API health endpoint dan frontend placeholder dapat diakses — **lulus**.
   - `curl.exe -fsS http://127.0.0.1:8080/api/health/live` → `ok`
   - `curl.exe -fsS http://127.0.0.1:8080/api/health/ready` → `{"database":"ok","status":"ready"}`
   - `curl.exe -fsS http://127.0.0.1:8080/` → `<title>ListBridge — Railway Signaling &amp; Telecommunication Maintenance</title>`
3. Build reproducible dan berjalan non-root pada image runtime — **lulus**.
   - Lockfile: `frontend/package-lock.json`, `backend/Cargo.lock`.
   - Base image pinned: `rust:1.100.1-slim-bookworm`, `node:22.24.0-bookworm-slim`, `debian:bookworm-slim`, `postgres:16.16-alpine3.25`, `nginx:1.30.9-alpine3.24`.
   - Build: `docker compose -f compose.dev.yml build` sukses; backend memakai `cargo build --release --locked`.
   - Runtime: `docker exec listbridge-dev-app-1 id` → `uid=10001(appuser) gid=10001(appuser) groups=10001(appuser)`.

## Verifikasi tambahan

- `docker compose -f compose.dev.yml config --quiet` → `dev compose config OK`.
- `docker compose -f compose.prod.yml config --quiet` → `prod compose config OK` dengan `.env.prod` sementara berisi placeholder; file dihapus setelah verifikasi.
- Frontend:
  - `npm install --no-audit --no-fund` → `added 190 packages` (node 22.12 memberi EBADENGINE warning untuk ESLint 10; Docker memakai Node 22.24).
  - `npm run typecheck` → lulus.
  - `npm run lint` → lulus.
  - `npm test` → `2 passed`.
  - `npm run build` → sukses.
- Backend via `rust:1.100.1-slim-bookworm`:
  - `cargo fmt --all -- --check` → lulus setelah format diterapkan.
  - `cargo test` → `3 passed; 0 failed`.
  - `cargo clippy --all-targets -- -D warnings` → lulus tanpa error.

## Catatan

- `compose.prod.yml` masih skeleton: reverse proxy hanya HTTP port 80; TLS, resource limits, log rotation, dan secret produksi masuk Phase 12.
- `compose.prod.yml` memerlukan Docker secret eksternal `listbridge_postgres_password` dan `.env.prod` yang tidak di-commit.
- Tidak ada kredensial nyata, token, atau data SharePoint yang ditulis ke repository pada fase ini.

## Langkah berikutnya

Phase 2 — Database internal dan konfigurasi, dimulai dari migrations dan SQLx repositories.

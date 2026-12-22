---
name: listbridge-docker-verification
description: "Use when verifying ListBridge backend or frontend changes. Provides the exact Docker-only commands for rustfmt, clippy, tests, integration tests, npm checks, compose rebuild, and smoke probes."
---

# ListBridge Docker Verification

Run verification only through Docker. Host cargo fails on this machine.

## Backend: format, lint, tests

```powershell
docker run --rm -v "C:\Users\mtio\OneDrive - PT MRT JAKARTA\Documents\WEB\ListBridge\backend:/work" -w /work rust:1.100.1-slim-bookworm sh -c "apt-get update >/dev/null && apt-get install -y --no-install-recommends build-essential >/dev/null; /usr/local/cargo/bin/cargo fmt --all -- --check && /usr/local/cargo/bin/cargo clippy --all-targets -- -D warnings && /usr/local/cargo/bin/cargo test"
```

If `Cargo.toml` changed, regenerate the lockfile inside the same container before the command above:

```powershell
/usr/local/cargo/bin/cargo generate-lockfile
```

## Integration tests

```powershell
docker run --rm --network listbridge-dev_default -v "C:\Users\mtio\OneDrive - PT MRT JAKARTA\Documents\WEB\ListBridge\backend:/work" -w /work -e DATABASE_URL=postgres://listbridge@postgres:5432/listbridge rust:1.100.1-slim-bookworm sh -c "apt-get update >/dev/null && apt-get install -y --no-install-recommends build-essential >/dev/null; /usr/local/cargo/bin/cargo test -- --ignored"
```

## Frontend

```powershell
docker run --rm -v "C:\Users\mtio\OneDrive - PT MRT JAKARTA\Documents\WEB\ListBridge\frontend:/app" -w /app node:22.24.0-bookworm-slim sh -c "npm ci >/dev/null && npm run format:check && npm run typecheck && npm run lint && npm test && npm run build"
```

## Compose and smoke

```powershell
docker compose -f compose.dev.yml up --build -d
docker compose -f compose.dev.yml ps
curl.exe -sS -o NUL -w "LIVE %{http_code}`n" http://localhost:8080/api/health/live
curl.exe -sS -o NUL -w "READY %{http_code}`n" http://localhost:8080/api/health/ready
curl.exe -sS -o NUL -w "LOGIN_PAGE %{http_code}`n" http://localhost:8080/login
```

For JSON POSTs, write the body to a UTF-8 file without BOM and use `curl.exe --data-binary "@file"`. Do not use `echo` or `--data-raw` for JSON on PowerShell.

After code changes, run `graphify update .` before declaring the task complete.

---
name: listbridge-docker-verification
description: "Use when verifying ListBridge backend or frontend changes. Provides the exact Docker-only commands for rustfmt, clippy, tests, integration tests, npm checks, compose rebuild, and smoke probes."
---

# ListBridge Docker Verification

Run verification only through Docker. Host cargo fails on this machine.

## Backend: format, lint, tests

```powershell
docker run --rm --network listbridge-dev_default -v "${PWD}/backend:/app" -v listbridge_cargo_target:/tmp/target -v listbridge_cargo_registry:/usr/local/cargo/registry -w /app -e CARGO_TARGET_DIR=/tmp/target -e DATABASE_URL="postgres://listbridge@postgres:5432/listbridge" rust:1.100.1-slim-bookworm sh -c "cargo fmt --all && cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test"
```

If `Cargo.toml` changed, regenerate the lockfile inside the same container before the command above with `cargo generate-lockfile`.

## Integration tests

`migrations_and_bootstrap_work_from_empty_database` needs a dedicated empty database; run the remaining ignored tests on a separate fresh database so migrations never collide:

```powershell
docker compose -f compose.dev.yml exec -T postgres dropdb --if-exists -U listbridge it_empty
docker compose -f compose.dev.yml exec -T postgres createdb -U listbridge it_empty
docker run --rm --network listbridge-dev_default -v "${PWD}/backend:/app" -v listbridge_cargo_target:/tmp/target -v listbridge_cargo_registry:/usr/local/cargo/registry -w /app -e CARGO_TARGET_DIR=/tmp/target -e DATABASE_URL="postgres://listbridge@postgres:5432/it_empty" rust:1.100.1-slim-bookworm sh -c "cargo test --test phase2_integration -- --ignored"

docker compose -f compose.dev.yml exec -T postgres dropdb --if-exists -U listbridge it_all
docker compose -f compose.dev.yml exec -T postgres createdb -U listbridge it_all
docker run --rm --network listbridge-dev_default -v "${PWD}/backend:/app" -v listbridge_cargo_target:/tmp/target -v listbridge_cargo_registry:/usr/local/cargo/registry -w /app -e CARGO_TARGET_DIR=/tmp/target -e DATABASE_URL="postgres://listbridge@postgres:5432/it_all" rust:1.100.1-slim-bookworm sh -c "cargo test -- --ignored --skip migrations_and_bootstrap_work_from_empty_database"
```

## Frontend

`npm ci --include=optional` is required in this container; plain `npm ci` fails with `Cannot find native binding` from `@rolldown/binding-wasm32-wasi`:

```powershell
docker run --rm -v "${PWD}/frontend:/app" -w /app node:22.24.0-bookworm-slim sh -c "npm ci --include=optional >/dev/null && npm run format:check && npm run typecheck && npm run lint && npm test && npm run build"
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

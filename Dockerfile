FROM node:22.24.0-bookworm-slim AS frontend-builder
WORKDIR /frontend
COPY frontend/package.json frontend/package-lock.json* ./
RUN npm ci --include=optional
COPY frontend/ ./
RUN npm run build

FROM rust:1.100.1-slim-bookworm AS backend-builder
WORKDIR /backend
COPY backend/rust-toolchain.toml backend/Cargo.toml backend/Cargo.lock* ./
COPY backend/src ./src
COPY backend/migrations ./migrations
RUN cargo build --release --locked

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl gnupg \
    && curl -fsSL -o /tmp/pgdg.asc https://www.postgresql.org/media/keys/ACCC4CF8.asc \
    && test "$(gpg --show-keys --with-colons /tmp/pgdg.asc | awk -F: '$1 == "fpr" { print $10; exit }')" = "B97B0AFCAA1A47F044F244A07FCC7D46ACCC4CF8" \
    && gpg --dearmor -o /usr/share/keyrings/postgresql.gpg /tmp/pgdg.asc \
    && echo "deb [signed-by=/usr/share/keyrings/postgresql.gpg] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" \
        > /etc/apt/sources.list.d/pgdg.list \
    && apt-get update \
    && apt-get install -y --no-install-recommends postgresql-client-16 \
    && apt-get purge -y --auto-remove gnupg \
    && rm -rf /var/lib/apt/lists/* /tmp/pgdg.asc \
    && useradd --create-home --uid 10001 appuser
WORKDIR /app
RUN mkdir -p /backups && chown appuser:appuser /backups
COPY --from=backend-builder /backend/target/release/listbridge /app/listbridge
COPY --from=frontend-builder /frontend/dist /app/frontend/dist
ENV LISTBRIDGE_HTTP_ADDR=0.0.0.0:8080 \
    LISTBRIDGE_LOG_LEVEL=info \
    LISTBRIDGE_STATIC_DIR=/app/frontend/dist
USER appuser
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --retries=10 CMD curl -fsS http://127.0.0.1:8080/api/health/live || exit 1
ENTRYPOINT ["/app/listbridge"]
CMD ["web"]

# Phase 2 Plan — Database internal dan konfigurasi

## Tujuan

Membangun fondasi data internal applications: schema versioned, repository SQLx, konfigurasi yang tidak membocorkan secret, dan bootstrap superadmin tanpa credential default.

## Keputusan desain

- Migrasi SQLx dippingat dalam `backend/migrations/` dan dijalankan melalui `sqlx::migrate!`.
- Tabel internal mengikuti daftar BLUEPRINT §6: users, RBAC, settings, connections, sync state/jobs/runs/errors, audit, notification, backup, schema mapping.
- Semua ID internal memakai `uuid` dengan `gen_random_uuid()`; timestamp memakai `timestamptz DEFAULT now()`.
- Kredensial Microsoft, konfigurasi channel notifikasi, dan encryption key tidak disimpan plaintext. Kolom ciphertext/nonce/tag/key_version disiapkan sejak migrasi awal.
- Password aplikasi disimpan sebagai hash Argon2id; plaintext password hanya dibaca dari file secret atau stdin dan tidak pernah dicatat ke log.
- `Config` memakai `SecretString` untuk `database_url` dan path/key secret agar `Debug` tidak menampilkan nilai sensitif.
- Bootstrap hanya berjalan lewat subcommand eksplisit `bootstrap --email ... --password-file ...`; tidak ada password default.
- `web`, `worker`, dan `migrate` menjalankan migrasi sebelum memakai database.

## File yang akan dibuat/diubah

- `backend/Cargo.toml`: tambah `argon2`, `chrono`, `secrecy`, `uuid`.
- `backend/migrations/0001_rbac.sql`
- `backend/migrations/0002_settings.sql`
- `backend/migrations/0003_connections.sql`
- `backend/migrations/0004_sync.sql`
- `backend/migrations/0005_operations.sql`
- `backend/src/config/mod.rs`: config loader dengan secret redaction.
- `backend/src/security/mod.rs`: secret-file loader dan password hashing.
- `backend/src/db/mod.rs`: pool + runner migrasi.
- `backend/src/repositories/mod.rs` dan submodul: users, rbac, settings, connections, sync, audit.
- `backend/src/bootstrap/mod.rs`: superadmin bootstrap.
- `backend/src/lib.rs`, `backend/src/main.rs`: wiring subcommand.
- `backend/tests/phase2_integration.rs`: migrasi dari database kosong dan bootstrap aman (skipped bila `DATABASE_URL` tidak tersedia).
- `docs/phase-2-summary.md`: bukti acceptance criteria.

## Verifikasi

- `cargo fmt --all -- --check`
- `cargo test`
- `cargo clippy --all-targets -- -D warnings`
- Integration test dengan database kosong: `DATABASE_URL=... cargo test --test phase2_integration -- --ignored`
- Bootstrap dengan password file sementara; file dihapus setelah uji.
- Pemeriksaan bahwa tidak ada secret di source, log, atau evidence: grep pola password/token/ciphertext.

## Acceptance criteria

- Migrations berjalan dari database kosong.
- Superadmin bootstrap aman dan tidak memakai credential default.
- Tidak ada secret di source code atau log.

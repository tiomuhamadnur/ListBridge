# ListBridge

Sinkronisasi satu arah SharePoint Online ke PostgreSQL untuk Railway Signaling & Telecommunication Maintenance. Lihat `BLUEPRINT.md` untuk spesifikasi penuh dan `docs/phase-0-summary.md` untuk status Phase 0.

Status implementasi: **Phase 10 selesai (Admin UI responsif dengan branding, login/dashboard, Add List wizard + Test Connection/preview, detail List & riwayat sync, users/roles/permissions, settings/maintenance/health/backup placeholder, i18n ID/EN, dan tema terang/gelap; alur Add List sampai sync tersedia dari UI, credential mentah tidak pernah ditampilkan; verifikasi Docker lulus)**; lihat `BLUEPRINT.md:1084`. Berikutnya: Phase 11 - Notifications.

## Prasyarat

- Docker Engine + Docker Compose Plugin
- Node.js 22.12+ dan npm 11 (untuk pengembangan frontend di luar container)
- Rust 1.100.1 + rustfmt + clippy hanya diperlukan jika membangun backend di luar Docker

## Menjalankan stack dev

```powershell
docker compose -f compose.dev.yml up --build
```

Akses:

- Admin UI dan Web/API: <http://localhost:8080>
- Liveness: <http://localhost:8080/api/health/live>
- Readiness (koneksi PostgreSQL): <http://localhost:8080/api/health/ready>

Dev Compose memakai `POSTGRES_HOST_AUTH_METHOD=trust` untuk memudahkan skeleton; jangan dipakai di produksi. Dev Compose juga membaca kunci enkripsi lokal dari `deploy/secrets/app_encryption_key.txt` (32-byte hex/base64, sudah diabaikan Git) melalui Docker Secret.

## Perintah pengembangan

Backend (dari folder `backend`):

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Frontend (dari folder `frontend`):

```powershell
npm ci --include=optional
npm run typecheck
npm run lint
npm run format:check
npm test
npm run build
```

## Produksi (skeleton)

```powershell
Copy-Item .env.prod.example .env.prod
docker secret create listbridge_postgres_password deploy/secrets/postgres_password.txt
docker compose -f compose.prod.yml config
docker compose -f compose.prod.yml up --build -d
```

`compose.prod.yml` masih skeleton: TLS, resource limits, log rotation, dan hardening lengkap direncanakan pada Phase 12. Satu-satunya port yang dipublish adalah reverse proxy.

## Konfigurasi

Salin `.env.example` menjadi `.env` untuk referensi lokal. `.env`, `.env.prod`, secret, evidence, dan data SharePoint tidak boleh di-commit.

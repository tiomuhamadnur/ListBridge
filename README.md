# ListBridge

Sinkronisasi satu arah SharePoint Online ke PostgreSQL untuk Railway Signaling & Telecommunication Maintenance. Lihat `BLUEPRINT.md` untuk spesifikasi penuh dan `docs/phase-0-summary.md` untuk status Phase 0.

Status implementasi: **Phase 11 selesai; Phase 12 sedang berjalan.** Backup manual melalui UI/API, checksum SHA-256, kontrol permission, restore ke database terpisah dengan encryption key yang sama, dan hardening Compose sudah diimplementasikan. Stack Compose produksi juga sudah diuji lokal dengan secret sementara dan sertifikat self-signed: HTTP→HTTPS, endpoint health/UI, security headers, serta backup dan download lulus. Revisi UI/UX terbaru (mapping kolom lanjutan, preview contoh raw, edit koneksi/kredensial, branding, toggle bahasa EN/ID, dashboard metric cards role-aware, favicon) sudah diimplementasikan dan diverifikasi di Docker. Halaman **Logs** menyediakan tab Aktivitas Pengguna, Aktivitas Sistem (Audit Sistem + Log Teknis), dan Keamanan & Auth dengan filter/pagination/detail payload; log teknis web/worker disimpan di `system_logs` dengan retensi default 14 hari. Konversi `TIMESTAMPTZ` ke `TIMESTAMP` mengikuti nilai `TZ` dari `.env`/`.env.prod`. Validasi dengan secret/sertifikat deployment sebenarnya, browser E2E, dan review keamanan akhir masih perlu diselesaikan. Lihat `BLUEPRINT.md:1158`.

## Prasyarat

- Docker Engine + Docker Compose Plugin
- Node.js 22.12+ dan npm 11 (untuk pengembangan frontend di luar container)
- Rust 1.100.1 + rustfmt + clippy hanya diperlukan jika membangun backend di luar Docker
- Untuk produksi: domain yang mengarah ke host (DNS A/AAAA), akses publik hanya port 80/443, sertifikat TLS domain, dan secret produksi yang disimpan di luar Git

## Menjalankan stack dev

Dev stack default berjalan di `http://localhost:8080` dengan PostgreSQL `trust` auth untuk kemudahan lokal. Port host hanya dipublikasikan ke `127.0.0.1` secara default. Jangan dipakai untuk produksi dan jangan mengekspos port dev ke jaringan publik.

### 1. Siapkan konfigurasi dev

```powershell
Copy-Item .env.example .env
```

Sesuaikan variabel di `.env`:

- `LISTBRIDGE_GRAPH_TENANT_ID` dan `LISTBRIDGE_GRAPH_CLIENT_ID`: tenant dan application/client ID Microsoft 365 untuk SharePoint.
- `LISTBRIDGE_GRAPH_AUTHORITY`: default `https://login.microsoftonline.com` (ubah hanya jika memakai authority lain).
- `TZ`: zona waktu konversi `TIMESTAMPTZ` ke `TIMESTAMP`, contoh `Asia/Jakarta`.
- `LISTBRIDGE_DEV_HTTP_BIND`: alamat bind host untuk UI/API dev, default `127.0.0.1` (hanya localhost).
- `LISTBRIDGE_DEV_HTTP_PORT`: port host UI/API dev, default `8080`.
- `LISTBRIDGE_CORS_ALLOWED_ORIGINS`: harus sesuai origin browser, default `http://localhost:8080`; jika port dev diubah, sesuaikan juga origin ini dan URL pada smoke test.

`.env` sudah diabaikan Git. Jangan menaruh secret/kredensial di file ini.

### 2. Siapkan encryption key dev

`compose.dev.yml` membaca `deploy/secrets/app_encryption_key.txt` melalui Docker Secret. Key harus 32 byte dalam format hex atau base64. Jika belum ada, buat di PowerShell:

```powershell
New-Item -ItemType Directory -Force deploy/secrets | Out-Null
$key = New-Object byte[] 32
$rng = [Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($key)
$hex = ($key | ForEach-Object { $_.ToString('x2') }) -join ''
Set-Content -NoNewline -Encoding ascii deploy/secrets/app_encryption_key.txt $hex
```

Peringatan: key ini dipakai untuk mengenkripsi kredensial koneksi yang tersimpan. Jika key diganti setelah ada data, kredensial lama tidak bisa didekripsi. Jangan commit `deploy/secrets/`. Di Linux alternatifnya: `openssl rand -hex 32 > deploy/secrets/app_encryption_key.txt`.

### 3. Build dan jalankan

```powershell
docker compose -f compose.dev.yml up --build -d
docker compose -f compose.dev.yml ps
```

Tunggu sampai `postgres` healthy dan `app` healthy. Migration SQLx dijalankan otomatis oleh `app` saat startup. Data tersimpan di volume `pgdata` dan `backupdata`; `docker compose -f compose.dev.yml down -v` akan menghapus data dev.

Worker latar belakang (sync terjadwal/antrian) berada di profile `worker` dan tidak ikut start default. Jalankan bila diperlukan:

```powershell
docker compose -f compose.dev.yml --profile worker up -d --build
```

### 4. Bootstrap superadmin (sekali saja)

Aplikasi tidak memiliki password default. Buat user superadmin pertama lewat subcommand `bootstrap`. Password minimal 12 karakter, memakai minimal 3 jenis karakter (huruf besar/kecil, angka, simbol), dan jangan memakai pola umum seperti `password`/`admin123`. Buat file sementara berisi password ASCII, lalu kirim ke container:

```powershell
# Buat file .\admin-password.txt berisi password superadmin (jangan menaruh password di riwayat perintah).
Get-Content -Raw .\admin-password.txt | docker compose -f compose.dev.yml exec -T app sh -c 'umask 077; cat > /tmp/admin-password.txt; /app/listbridge bootstrap --email admin@example.com --password-file /tmp/admin-password.txt; code=$?; rm -f /tmp/admin-password.txt; exit $code'
Remove-Item .\admin-password.txt
```

Gunakan email admin yang sebenarnya. Jika email sudah terdaftar, bootstrap akan gagal dan tidak menimpa user.

### 5. Verifikasi smoke dev

```powershell
curl.exe -sS -o NUL -w "live=%{http_code}`n" http://localhost:8080/api/health/live
curl.exe -sS -o NUL -w "ready=%{http_code}`n" http://localhost:8080/api/health/ready
curl.exe -sS -o NUL -w "login=%{http_code}`n" http://localhost:8080/login
curl.exe -sS -o NUL -w "favicon=%{http_code}`n" http://localhost:8080/favicon.svg
```

Semua endpoint harus mengembalikan `200`. Setelah login, daftarkan koneksi SharePoint, uji koneksi, ambil sample, lalu simpan mapping/schema.

### 6. Setelah mengubah kode atau `.env`

```powershell
docker compose -f compose.dev.yml up -d --build
docker compose -f compose.dev.yml --profile worker up -d --build
```

`compose.dev.yml` membaca interpolasi `LISTBRIDGE_GRAPH_TENANT_ID`, `LISTBRIDGE_GRAPH_CLIENT_ID`, dan `TZ` dari `.env`. Setelah mengubahnya, recreate container agar nilai baru dipakai:

```powershell
docker compose -f compose.dev.yml up -d --force-recreate app worker
```

Jika `TZ` diubah, baris `TIMESTAMP` yang sudah tersimpan tidak otomatis bergeser; lakukan sync ulang untuk data tersebut.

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

## Deployment produksi

Produksi memakai `compose.prod.yml`: hanya `reverse-proxy` yang mempublikasikan port host (default `0.0.0.0:80` dan `0.0.0.0:443`, dapat diubah lewat `.env.prod`); PostgreSQL, app, dan worker tidak dipublikasikan ke host. `app` dan `worker` berjalan non-root, read-only, tanpa capabilities, dengan healthcheck, resource limit, log rotation, dan graceful shutdown. Secret dikirim melalui file di `deploy/secrets/`, bukan environment variable.

PostgreSQL sengaja tidak dibuka ke host. Untuk konsumsi BI: jika BI berjalan sebagai container di host yang sama, join network internal `listbridge-prod_backend` dan konek ke `postgres:5432`; jika BI berada di host/jaringan lain, gunakan VPN/private network lalu tambahkan publikasi terbatas ke IP private/VPN atau SSH tunnel ke loopback melalui override terpisah, dengan firewall allowlist dan role read-only khusus BI. Jangan membuka `0.0.0.0:5432` ke publik.

### 1. Siapkan host, DNS, dan firewall

- Arahkan DNS domain (contoh `listbridge.example.com`) ke host produksi.
- Buka hanya port TCP 80 dan 443 dari firewall/security group. Jangan buka port 5432, 8080, atau port internal lain.
- Pastikan Docker Engine dan Docker Compose Plugin terpasang. Direktori kerja berisi repo ini; file `.env.prod`, `deploy/secrets/`, dan `deploy/certs/` tidak boleh masuk Git.

### 2. Siapkan `.env.prod`

```powershell
Copy-Item .env.prod.example .env.prod
```

Edit `.env.prod` sesuai deployment:

- `LISTBRIDGE_CORS_ALLOWED_ORIGINS`: isi origin HTTPS domain, contoh `https://listbridge.example.com`.
- `LISTBRIDGE_COOKIE_SECURE`: biarkan `true` di produksi (HTTPS).
- `LISTBRIDGE_GRAPH_TENANT_ID` dan `LISTBRIDGE_GRAPH_CLIENT_ID`: nilai tenant/client Microsoft 365 produksi.
- `LISTBRIDGE_GRAPH_AUTHORITY`: default `https://login.microsoftonline.com`.
- `TZ`: zona waktu konversi data, contoh `Asia/Jakarta` (jika kosong backend memakai `UTC`).
- `LISTBRIDGE_VERSION`: versi aplikasi yang ditampilkan di dashboard.
- `LISTBRIDGE_LATEST_VERSION` dan `LISTBRIDGE_RELEASE_URL`: opsional, untuk notifikasi rilis manual.
- `LISTBRIDGE_HTTP_BIND` dan `LISTBRIDGE_HTTPS_BIND`: alamat bind host reverse proxy, default `0.0.0.0` (bisa diarahkan ke IP private/VPN bila perlu; batasi juga lewat firewall).
- `LISTBRIDGE_HTTP_PORT` dan `LISTBRIDGE_HTTPS_PORT`: port host reverse proxy, default `80` dan `443`.
- Jangan menaruh password database atau encryption key di `.env.prod`; keduanya disimpan sebagai file di `deploy/secrets/`.

Compose prod membaca service env dari `env_file: .env.prod`. Gunakan `--env-file .env.prod` pada perintah Compose agar interpolasi variabel (termasuk bind dan port reverse proxy) juga konsisten. Jika port host diubah, sesuaikan juga URL smoke test/domain.

### 3. Siapkan secret file

Buat direktori dan file berikut di host (mode ketat, jangan commit):

```powershell
New-Item -ItemType Directory -Force deploy/secrets | Out-Null

# Encryption key 32 byte (hex)
$key = New-Object byte[] 32
$rng = [Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($key)
$keyHex = ($key | ForEach-Object { $_.ToString('x2') }) -join ''
Set-Content -NoNewline -Encoding ascii deploy/secrets/app_encryption_key.txt $keyHex

# Password PostgreSQL (hex agar aman dipakai di URI) dan database URL yang sesuai
$pg = New-Object byte[] 24
$rng.GetBytes($pg)
$pgPass = ($pg | ForEach-Object { $_.ToString('x2') }) -join ''
Set-Content -NoNewline -Encoding ascii deploy/secrets/postgres_password.txt $pgPass
Set-Content -NoNewline -Encoding ascii deploy/secrets/database_url.txt "postgres://listbridge:$pgPass@postgres:5432/listbridge"
```

Keterangan:

- `app_encryption_key.txt`: key 32 byte hex/base64. Simpan backup key ini di tempat aman di luar server. Jangan mengganti key setelah ada kredensial terenkripsi tanpa rencana migrasi/re-entry kredensial.
- `postgres_password.txt`: password role `listbridge`; dipakai saat volume PostgreSQL pertama kali diinisialisasi.
- `database_url.txt`: URI PostgreSQL lengkap dari dalam network Compose, host `postgres`, port `5432`, database `listbridge`. Password harus sama persis dengan `postgres_password.txt`. Jika password mengandung karakter khusus, gunakan bentuk hex/base64url atau URL-encode.
- Di Linux, batasi permission: `chmod 0600 deploy/secrets/*.txt` dan pastikan hanya user deploy yang bisa membaca.
- Mengganti `postgres_password.txt` setelah volume `pgdata` terbentuk tidak mengubah password role di database. Jika perlu rotasi, ubah password role lewat `ALTER USER` di PostgreSQL lalu perbarui `database_url.txt`, kemudian recreate `app`/`worker`.

### 4. Siapkan sertifikat TLS

Letakkan sertifikat domain produksi:

- `deploy/certs/fullchain.pem` (sertifikat + chain)
- `deploy/certs/privkey.pem` (private key)

Reverse proxy nginx berjalan sebagai UID/GID `101`. Pada host Linux:

```bash
sudo chown 101:101 deploy/certs/privkey.pem && sudo chmod 0400 deploy/certs/privkey.pem
sudo chown 101:101 deploy/certs/fullchain.pem && sudo chmod 0444 deploy/certs/fullchain.pem
```

Pastikan direktori `deploy/certs` dapat ditelusuri oleh UID `101`. Tanpa kedua file valid, `reverse-proxy` gagal start.

### 5. Validasi dan jalankan stack

```powershell
docker compose --env-file .env.prod -f compose.prod.yml config --quiet
docker compose --env-file .env.prod -f compose.prod.yml up --build -d
docker compose --env-file .env.prod -f compose.prod.yml ps
```

Semua service (`postgres`, `app`, `worker`, `reverse-proxy`) harus `healthy`/`running` dan `app`/`worker` menjalankan migrasi otomatis saat startup. Untuk deployment dari registry, build/tag/push image `listbridge/app:<versi>`, samakan tag image `app` dan `worker` di `compose.prod.yml`, lalu jalankan `pull` sebelum `up -d`.

### 6. Bootstrap superadmin produksi

Jalankan sekali setelah stack sehat, dengan password admin sementara yang memenuhi aturan (minimal 12 karakter, minimal 3 jenis karakter):

```powershell
# Buat .\admin-password.txt berisi password superadmin (jangan menaruh password di riwayat perintah).
Get-Content -Raw .\admin-password.txt | docker compose --env-file .env.prod -f compose.prod.yml exec -T app sh -c 'umask 077; cat > /tmp/admin-password.txt; /app/listbridge bootstrap --email admin@listbridge.example.com --password-file /tmp/admin-password.txt; code=$?; rm -f /tmp/admin-password.txt; exit $code'
Remove-Item .\admin-password.txt
```

Ganti email admin sesuai kebutuhan. Setelah itu login di `https://listbridge.example.com`, ganti password jika perlu, atur role/permission, lalu daftarkan koneksi SharePoint dan uji sync dari UI.

### 7. Verifikasi pasca-deploy

```powershell
curl.exe -sS -o NUL -w "http=%{http_code} redirect=%{redirect_url}`n" http://listbridge.example.com/
curl.exe -sS -o NUL -w "live=%{http_code}`n" https://listbridge.example.com/api/health/live
curl.exe -sS -o NUL -w "ready=%{http_code}`n" https://listbridge.example.com/api/health/ready
curl.exe -sS -o NUL -w "login=%{http_code}`n" https://listbridge.example.com/login
curl.exe -sS -o NUL -w "favicon=%{http_code}`n" https://listbridge.example.com/favicon.svg
```

Hasil yang diharapkan: HTTP mengembalikan `301` ke HTTPS, sedangkan endpoint health/login/favicon mengembalikan `200`. Uji juga login admin, buat backup manual di **Settings → Backup**, unduh, dan verifikasi checksum. Untuk sertifikat self-signed di lingkungan uji lokal saja, gunakan `curl.exe -k`; jangan dipakai untuk validasi produksi.

### 8. Operasional produksi

- **Logs:** `docker compose --env-file .env.prod -f compose.prod.yml logs -f --tail=100 app worker reverse-proxy`
- **Restart service:** `docker compose --env-file .env.prod -f compose.prod.yml restart app worker`
- **Update aplikasi:** buat backup lebih dulu, siapkan image versi baru, lalu `docker compose --env-file .env.prod -f compose.prod.yml pull` dan `up -d`; cek `ps`, log, dan smoke test. Rollback ke tag image sebelumnya bila perlu; migrasi database bersifat forward-only sehingga restore backup diperlukan bila schema tidak kompatibel.
- **Perubahan `TZ`:** ubah `.env.prod`, lalu `docker compose --env-file .env.prod -f compose.prod.yml up -d --force-recreate app worker`. Nilai `TZ` memengaruhi session PostgreSQL untuk konversi dan penulisan kolom `TIMESTAMP`; data lama di kolom `TIMESTAMP` tidak otomatis berubah, jadi lakukan sync ulang bila perlu.
- **Perubahan `.env.prod` lain:** recreate `app` dan `worker` agar env baru terbaca: `up -d --force-recreate app worker`. Untuk perubahan bind/port `LISTBRIDGE_HTTP_*`/`LISTBRIDGE_HTTPS_*`: `docker compose --env-file .env.prod -f compose.prod.yml up -d --force-recreate reverse-proxy`. Di dev, perubahan `LISTBRIDGE_DEV_HTTP_*` diterapkan dengan recreate `app`.
- **Volume:** `pgdata` menyimpan database dan `backupdata` menyimpan file backup. Jangan menghapus volume tanpa backup tervalidasi.
- **Sertifikat TLS:** ganti file di `deploy/certs/` lalu recreate `reverse-proxy`: `up -d --force-recreate reverse-proxy`.
- **Backup terenkripsi:** file backup tidak menyertakan encryption key. Simpan encryption key terpisah; tanpa key tersebut credential di backup tidak bisa didekripsi.
- **Housekeeping:** worker menjalankan housekeeping tiap jam dan menghapus data lama sesuai **Settings → Retention**: audit log, notification event selesai/gagal, sync run, sync job selesai/gagal, schema change, system log teknis, session, dan login attempt. `sync_runs` berstatus `running` yang heartbeat-nya tidak bergerak lebih dari 6 jam ditandai `failed` (`abandoned`) agar koneksi tidak terkunci. Backup berstatus `running` yang macet lebih dari 2 jam ditandai `failed` dan file parsialnya dibersihkan saat backup berikutnya dibuat.
- **Pertumbuhan yang perlu dikelola manual:** file `.dump` di `backupdata`/`LISTBRIDGE_BACKUP_DIR` dan baris `backup_records` **tidak** dihapus otomatis (belum ada retensi/hapus backup); unduh lalu bersihkan backup lama secara berkala, atau tambahkan kebijakan retensi backup sebelum volume membesar. Volume `pgdata` juga akan tumbuh seiring jumlah baris data target SharePoint. Log container prod dan dev dibatasi rotasi `10m` × 3 file.

## Logs dan audit

Menu sidebar **Logs** (permission `audit.read`) berisi tiga tab:

- **Aktivitas Pengguna** — aksi user pada connection, schema, settings, user/role, backup, notifikasi, dan sync manual.
- **Aktivitas Sistem** — pilihan sumber **Semua**, **Audit Sistem** (event worker dari `audit_logs`), dan **Log Teknis** (log terstruktur web/worker dari tabel `system_logs`).
- **Keamanan & Auth** — login berhasil/gagal, rate limit, dan logout.

Setiap tab mendukung filter aksi, level, aktor, target, correlation ID, rentang waktu, pencarian teks, pagination, serta panel detail payload JSON. `system_logs` dibersihkan housekeeping sesuai **Settings → Retention → Log sistem (hari)** dengan default **14 hari**. Log teknis yang dikumpulkan hanya dari proses web dan worker; log akses nginx/reverse-proxy tetap di stdout Docker dengan rotasi `10m` × 3.

## Backup dan restore

Backup dibuat dari **Settings → Backup** (permission `backup.create`) dan diunduh lewat tombol **Unduh** (permission `backup.download`). Setiap backup mencatat ukuran dan checksum SHA-256; backup **tidak** menyertakan encryption key.

Runbook restore (uji dulu pada environment terpisah):

```powershell
# 1. Siapkan database restore kosong.
docker compose --env-file .env.prod -f compose.prod.yml exec -T postgres createdb -U listbridge listbridge_restore

# 2. Salin file backup yang sudah diunduh ke container PostgreSQL lalu restore.
$pg = docker compose --env-file .env.prod -f compose.prod.yml ps -q postgres
docker cp .\listbridge-backup.dump "${pg}:/tmp/restore.dump"
docker compose --env-file .env.prod -f compose.prod.yml exec -T postgres pg_restore -U listbridge -d listbridge_restore --no-owner --no-privileges /tmp/restore.dump

# 3. Jalankan app terpisah dengan DATABASE_URL ke listbridge_restore dan
#    app_encryption_key yang sama, lalu verifikasi login, data List, dan sync.
```

Untuk cutover: aktifkan maintenance mode, buat backup final, hentikan `app`/`worker`, arahkan `database_url.txt` ke database hasil restore, jalankan migration, start ulang, lalu verifikasi. Jangan restore di atas database live tanpa backup tervalidasi dan konfirmasi eksplisit.

## Konfigurasi

Salin `.env.example` menjadi `.env` untuk referensi lokal. `.env`, `.env.prod`, secret, evidence, dan data SharePoint tidak boleh di-commit.

Zona waktu untuk konversi `TIMESTAMPTZ` ke `TIMESTAMP` dan penyimpanan kolom `TIMESTAMP` mengikuti variabel lingkungan `TZ` (contoh `TZ=Asia/Jakarta` di `.env` dev dan `.env.prod`; jika kosong memakai `UTC`). Setelah mengubahnya, recreate container `app` dan `worker`.

`LISTBRIDGE_BACKUP_TIMEOUT_SECONDS` opsional membatasi durasi `pg_dump` (default `1800` detik, rentang 30–86400). `LISTBRIDGE_BACKUP_DIR` mengatur direktori file backup (default `backups`; di Compose produksi memakai volume `/backups`).

Webhook dan SMTP notifikasi menolak host privat, link-local/metadata, multicast, dan loopback secara default (webhook HTTP loopback tetap diizinkan untuk pengujian lokal). Untuk webhook HTTPS atau relay SMTP internal/privat, set `LISTBRIDGE_NOTIFICATION_ALLOW_PRIVATE_HOSTS=true` secara eksplisit di `.env`/`.env.prod` setelah Anda memverifikasi host tujuannya.

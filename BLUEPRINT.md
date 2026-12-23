# ListBridge --- BLUEPRINT

**Product identity:** ListBridge\
**Unit identity:** Railway Signaling & Telecommunication Maintenance\
**Purpose:** Sinkronisasi satu arah SharePoint Online (Microsoft 365) ke
PostgreSQL secara terjadwal, terkelola, dan dapat diaudit.\
**Document status:** Baseline blueprint untuk implementasi AI Agent\
**Primary stack:** Rust, Axum, Tokio, SQLx, React, TypeScript, Tailwind
CSS, PostgreSQL, Docker Compose

------------------------------------------------------------------------

## 1. Tujuan dan ruang lingkup

ListBridge adalah aplikasi self-hosted berbasis Docker untuk mengambil
data dari beberapa SharePoint Online Lists, lalu menyimpannya ke satu
PostgreSQL yang dikelola oleh aplikasi.

Admin dapat: - Mendaftarkan banyak akun Microsoft 365; setiap SharePoint
List memiliki credential sendiri. - Mendaftarkan banyak SharePoint
Site/List dari URL. - Menguji koneksi dan memvalidasi akses ke List
sebelum konfigurasi disimpan. - Melihat sample data dan struktur kolom
sebelum mengaktifkan sinkronisasi. - Mengatur nama tabel tujuan,
pemetaan nama/tipe kolom, interval sync, concurrency, dan batas jumlah
List. - Menjalankan sync manual, menghentikan sementara seluruh
sinkronisasi, serta melihat histori dan error. - Mengelola user, role,
dan permission secara dinamis. Superadmin selalu memiliki seluruh
permission. - Melakukan backup PostgreSQL manual melalui tombol di Web
UI. - Mengatur retensi log dan housekeeping otomatis.

Aplikasi bersifat **read-only terhadap SharePoint**. Tidak ada perubahan
data yang dikirim dari PostgreSQL ke SharePoint.

### 1.1 Di luar ruang lingkup versi awal

-   Sinkronisasi dua arah.
-   Multi-tenant antarorganisasi.
-   Banyak database PostgreSQL tujuan.
-   REST API publik untuk integrasi sistem eksternal.
-   Versioning konfigurasi dan rollback skema.
-   Prometheus metrics dan dashboard resource CPU/RAM/disk.
-   Update aplikasi otomatis dari dashboard.
-   Dukungan SharePoint On-Premises.

## 2. Keputusan arsitektur utama

  -----------------------------------------------------------------------
  Area                                Keputusan
  ----------------------------------- -----------------------------------
  Backend                             Rust + Axum

  Async runtime                       Tokio

  Database access                     SQLx

  Frontend                            React + TypeScript

  Styling                             Tailwind CSS

  Database                            PostgreSQL

  Microsoft API                       Microsoft Graph v1.0

  Auth awal yang diminta              Username/password melalui OAuth
                                      ROPC, hanya jika tenant mengizinkan

  Background processing               Worker Rust + PostgreSQL-backed job
                                      queue

  Scheduler                           Scheduler internal, interval per
                                      List

  Deployment                          Docker Compose; mode
                                      single-container dev dan
                                      multi-container production

  Reverse proxy                       HTTPS termination di reverse proxy

  Bahasa UI                           Indonesia dan Inggris

  Tema                                Light/Dark, manual dan mengikuti
                                      sistem

  Timezone default                    Asia/Jakarta, dapat diubah global

  REST API                            Internal untuk Web UI

  Data sync                           Full sync pertama, kemudian
                                      incremental jika metode Graph
                                      tersedia; fallback yang tervalidasi

  Tabel tujuan                        Satu SharePoint List = satu tabel
                                      PostgreSQL

  Tipe data kompleks                  JSONB

  Schema evolution                    Otomatis mengikuti perubahan List,
                                      termasuk penghapusan kolom setelah
                                      validasi penuh

  Penghapusan item                    Hapus di PostgreSQL hanya setelah
                                      bukti penghapusan/reconciliation
                                      valid
  -----------------------------------------------------------------------

### 2.1 Risiko autentikasi Microsoft 365 --- keputusan wajib sebelum implementasi

Permintaan awal menggunakan email dan password. Pada Microsoft identity
platform, mekanisme yang relevan adalah **Resource Owner Password
Credentials (ROPC)**. ROPC tidak direkomendasikan Microsoft, tidak
kompatibel dengan MFA dan Conditional Access, serta memiliki
keterbatasan untuk akun federasi. Karena sebagian akun organisasi dapat
menggunakan MFA atau Conditional Access, username/password **tidak dapat
dijanjikan berfungsi untuk semua akun**.

Ketentuan implementasi: 1. Buat proof-of-concept autentikasi sebagai
**Phase 0** sebelum membangun sync engine. 2. Implementasikan ROPC hanya
sebagai provider opsional untuk akun/tenant yang benar-benar
mengizinkan. 3. Jangan mencoba mengakali MFA, Conditional Access,
CAPTCHA, atau kebijakan tenant. 4. Jika ROPC ditolak, tampilkan alasan
dan status yang bisa ditindaklanjuti; jangan menyimpan konfigurasi
seolah koneksi berhasil. 5. Rancang `AuthProvider` interface agar
provider dapat diganti/ditambah tanpa mengubah sync engine. Provider
alternatif yang direkomendasikan adalah OAuth Authorization Code + PKCE
(login interaktif) atau app-only/client credentials dengan admin consent
dan permission paling minimal. 6. Jangan menyebut dukungan
email/password sebagai dukungan universal. Dokumentasikan batasan ini di
halaman Add Connection dan dokumentasi admin.

Referensi resmi: - [Microsoft: ROPC flow --- warning dan
batasan](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth-ropc) -
[Microsoft: Username/password authentication --- deprecated dan tidak
kompatibel dengan MFA/Conditional
Access](https://learn.microsoft.com/en-us/azure/active-directory/develop/scenario-desktop-acquire-token-username-password) -
[Microsoft Graph: Permission
model](https://learn.microsoft.com/en-us/graph/permissions-overview)

## 3. Arsitektur sistem

``` text
Browser
  |
  | HTTPS
  v
Reverse Proxy (TLS, security headers)
  |
  v
Web/API container
  |-- Axum REST API (internal UI API)
  |-- React static assets
  |-- Authentication + RBAC
  |-- Connection/List management
  |-- Scheduler control
  |
  +----------------------+
  |                      |
  v                      v
PostgreSQL           Worker container(s)
  |                      |
  | job queue            | Microsoft Graph client
  | sync state           | pagination / delta / retry
  | audit + logs         | schema mapper
  | dynamic target data  | reconciliation
  |                      |
  +----------------------+
```

### 3.1 Mode deployment

-   **Development:** satu container aplikasi (API + worker mode) dan
    satu PostgreSQL.
-   **Production:** reverse proxy, web/API, worker, PostgreSQL dipisah
    sebagai service Compose.
-   Web/API dan worker menggunakan image/build yang sama dengan
    command/role berbeda.
-   Worker dapat dijalankan lebih dari satu instance, tetapi lock per
    List wajib mencegah overlap.
-   Semua data persisten berada di Docker named volumes atau bind mounts
    yang ditentukan admin.

### 3.2 Batas tanggung jawab

-   **Web/API:** validasi input, UI API, autentikasi user, RBAC,
    pengelolaan konfigurasi, audit, trigger job.
-   **Worker:** mengambil job, memperoleh token, memanggil Graph,
    mengubah schema, menulis data, memperbarui cursor dan histori.
-   **PostgreSQL:** menyimpan konfigurasi, encrypted credentials,
    users/roles, job queue, sync state, audit, log, dan tabel hasil
    sync.
-   **Frontend:** tidak pernah menerima password Microsoft 365,
    encryption key, access token, atau refresh token mentah.

## 4. Integrasi SharePoint Online

### 4.1 Input koneksi

Setiap konfigurasi List memiliki: - Display name. - SharePoint site
URL. - List URL atau List ID (jika diketahui). - Username/email. -
Password. - Tenant ID/domain (jika diperlukan oleh provider auth). -
Target table name. - Interval sync. - Status enabled/paused. -
Concurrency/batch configuration sesuai batas global dan per List. -
Mapping kolom opsional.

Credential bersifat **khusus per List** sesuai keputusan produk. Jangan
membuat asumsi bahwa satu credential otomatis dipakai oleh banyak List.

### 4.2 Resolusi URL

Saat admin memasukkan URL: 1. Parse URL dan validasi scheme HTTPS. 2.
Batasi host ke domain SharePoint/Microsoft yang valid; cegah SSRF ke
host internal/private. 3. Resolve site dan List menggunakan Microsoft
Graph. 4. Simpan stable `site_id` dan `list_id`, bukan mengandalkan URL
sebagai satu-satunya identitas. 5. Tampilkan nama site, nama List,
jumlah/sample item jika tersedia, dan permission check. 6. Minta admin
mengonfirmasi hasil resolusi sebelum menyimpan konfigurasi.

### 4.3 Test Connection

Test Connection harus: - Menguji autentikasi. - Menguji akses ke site
dan List yang dipilih. - Mengambil metadata kolom. - Mengambil sample
data terbatas (default 5--10 item, configurable). - Menampilkan nama
kolom, tipe Graph, required/read-only jika tersedia, dan contoh nilai
yang sudah disamarkan bila sensitif. - Tidak membuat tabel tujuan atau
menjalankan full sync. - Mengembalikan error terstruktur: invalid
credentials, MFA/Conditional Access, consent/permission, site/list not
found, throttling, network/TLS, dan unknown.

### 4.4 Graph API client

Gunakan Microsoft Graph v1.0 melalui HTTPS. Buat modul terisolasi: -
`auth`: token acquisition/cache/expiry. - `sites`: site resolution. -
`lists`: list metadata dan columns. - `items`: item reads, pagination,
field values. - `delta`: incremental change tracking bila endpoint dan
tenant mendukung. - `errors`: klasifikasi error Graph. - `throttling`:
Retry-After dan exponential backoff.

Semua URL `@odata.nextLink` dan `@odata.deltaLink` dari Graph
diperlakukan sebagai opaque continuation URL. Validasi host tetap pada
`graph.microsoft.com` sebelum request berikutnya.

Microsoft Graph menyediakan delta query untuk mengambil item baru,
berubah, dan terhapus tanpa membaca ulang seluruh koleksi. Namun,
dukungan dan perilakunya harus diuji untuk jenis List/tenant yang
digunakan. Gunakan capability detection; jangan mengasumsikan semua List
mendukung jalur incremental yang sama. Referensi: [Microsoft Graph
listItem
delta](https://learn.microsoft.com/en-us/graph/api/listitem-delta?view=graph-rest-1.0)
dan [Delta query
overview](https://learn.microsoft.com/en-us/graph/delta-query-overview?view=graph-rest-1.0).

### 4.5 Strategi sinkronisasi

1.  Sync pertama: full sync dengan pagination dan batch upsert.
2.  Sync berikutnya: gunakan delta query jika tersedia dan tervalidasi.
3.  Jika delta tidak tersedia/invalid: gunakan fallback incremental yang
    aman bila ada watermark yang dapat dipercaya; selain itu lakukan
    full reconciliation.
4.  Simpan delta link/watermark hanya setelah seluruh halaman dan
    transaksi sinkronisasi terkait berhasil.
5.  Jika delta token invalid/expired, tandai cursor invalid dan jalankan
    full sync/reconciliation.
6.  Proses item secara idempotent berdasarkan `sharepoint_item_id`.
7.  Gunakan bounded concurrency, bukan membuat task tanpa batas.
8.  Hormati `Retry-After` saat throttling; gunakan exponential backoff +
    jitter untuk kegagalan sementara.
9.  Error permanen tidak boleh di-retry tanpa batas.

### 4.6 Penghapusan item

-   Untuk incremental sync, proses tombstone/deleted marker yang dikirim
    Graph.
-   Untuk full reconciliation, tandai item yang terlihat dalam snapshot
    sync saat ini.
-   **Jangan menghapus item yang tidak ditemukan sebelum seluruh
    pagination selesai dan full reconciliation dinyatakan sukses.**
-   Jika satu halaman gagal, batalkan keputusan delete untuk seluruh
    reconciliation tersebut.
-   Terapkan delete dalam transaksi setelah validasi kelengkapan
    snapshot.
-   Simpan event penghapusan di sync log/audit sesuai retensi.
-   Jangan pernah melakukan delete berdasarkan sample data atau preview.

## 5. Dynamic PostgreSQL schema

### 5.1 Aturan dasar

-   Satu SharePoint List memiliki satu tabel tujuan.
-   Nama tabel otomatis diusulkan dari nama List; admin dapat
    mengubahnya.
-   Semua identifier SQL harus di-quote dengan benar dan tidak boleh
    berasal dari string mentah tanpa validasi.
-   Gunakan internal mapping antara Graph field key, display name, dan
    nama kolom PostgreSQL.
-   Nama kolom harus deterministic, lowercase snake_case, dan
    collision-safe.
-   Hindari reserved words dan nama kolom sistem.

### 5.2 Metadata wajib pada setiap tabel tujuan

Setiap tabel hasil sync memiliki: - `sharepoint_item_id` --- stable item
ID, primary key atau unique key. - `created_at` --- waktu dibuat di
SharePoint jika tersedia. - `modified_at` --- waktu modifikasi di
SharePoint jika tersedia. - `synced_at` --- waktu record berhasil
diproses di ListBridge. - `is_deleted` --- metadata status penghapusan;
pada kebijakan produk, record yang dihapus akhirnya dihapus secara fisik
setelah validasi reconciliation. Kolom ini dapat dipakai selama proses
internal/observability.

Jangan menimpa metadata sistem dengan field SharePoint yang memiliki
nama sama. Jika bentrok, prefix field SharePoint atau gunakan mapping
khusus.

### 5.3 Mapping tipe data

Gunakan mapping deterministik dan terdokumentasi. Contoh: - Text/Note →
`TEXT`. - Boolean → `BOOLEAN`. - Integer → `BIGINT` bila aman. -
Number/Currency → `NUMERIC(p,s)` atau `DOUBLE PRECISION` hanya bila
semantik sumber memang floating point. - DateTime → `TIMESTAMPTZ`. -
Choice → `TEXT`. - Multi-choice → `JSONB` atau `TEXT[]` setelah
konsistensi format dipastikan. - Lookup → `JSONB` berisi ID dan label;
jangan hanya menyimpan label. - Person/Group → `JSONB` berisi identifier
dan properti yang tersedia. - Hyperlink → `JSONB` atau `TEXT` dengan URL
dan description. - Location/complex fields → `JSONB`. - Attachment
metadata → `JSONB`; file binary tidak diunduh pada versi awal kecuali
ada keputusan produk terpisah. - Unknown/future type → `JSONB` agar
tidak kehilangan data.

Simpan raw Graph field payload bila diperlukan untuk debugging/mapping,
tetapi batasi ukuran dan jangan memasukkan token/credential ke log.

### 5.4 Perubahan struktur otomatis

-   Kolom baru: `ALTER TABLE ADD COLUMN`.
-   Perubahan tipe: lakukan cast hanya jika aman dan dapat diverifikasi;
    jika tidak aman, hentikan sinkronisasi List tersebut dan tampilkan
    migration error yang jelas. Jangan melakukan cast lossy diam-diam.
-   Kolom dihapus di SharePoint: hapus kolom PostgreSQL secara otomatis
    **hanya setelah metadata schema berhasil diambil lengkap dan
    tervalidasi**. Catat operasi pada audit/sync log.
-   Perubahan nama kolom: gunakan internal field identity jika tersedia
    untuk membedakan rename dari delete + add.
-   Semua perubahan DDL dilakukan dengan transaction/lock yang sesuai.
-   Tidak ada rollback konfigurasi/schema history pada versi ini; karena
    itu, destructive DDL harus tercatat dan membutuhkan hasil metadata
    lengkap.
-   Jangan pernah melakukan schema alteration dari payload item yang
    tidak lengkap.

### 5.5 Column mapping

Admin dapat: - Mengubah nama kolom target. - Override tipe data target
dari pilihan yang aman. - Menandai field sensitif untuk field-level
encryption. - Memilih representasi tipe kompleks jika didukung. -
Melihat preview mapping sebelum aktivasi.

Validasi mapping harus mendeteksi benturan nama, tipe tidak kompatibel,
metadata wajib, reserved words, dan potensi kehilangan data.

## 6. Data model internal

Nama tabel berikut adalah rancangan awal. AI Agent boleh menyempurnakan
detail teknis, tetapi tidak boleh menghilangkan kebutuhan domain.

  -----------------------------------------------------------------------
  Table                               Fungsi
  ----------------------------------- -----------------------------------
  `users`                             Akun pengguna aplikasi

  `roles`                             Role dinamis

  `permissions`                       Permission granular

  `role_permissions`                  Relasi role-permission

  `user_roles`                        Relasi user-role

  `sharepoint_connections`            Konfigurasi koneksi per List,
                                      termasuk encrypted credential

  `sharepoint_column_mappings`        Mapping Graph field ke kolom
                                      PostgreSQL

  `sync_schedules`                    Interval dan konfigurasi jadwal

  `sync_states`                       Cursor/delta link, last success,
                                      status

  `sync_jobs`                         Antrean job dan status eksekusi

  `sync_runs`                         Histori setiap eksekusi

  `sync_run_errors`                   Detail error per run

  `audit_logs`                        Aktivitas penting pengguna dan
                                      sistem

  `app_settings`                      Pengaturan global

  `notification_channels`             Konfigurasi email/webhook

  `notification_events`               Status pengiriman notifikasi

  `backup_records`                    Metadata backup manual

  `schema_mappings`                   Mapping identitas kolom dan schema
                                      target
  -----------------------------------------------------------------------

Gunakan migration SQL yang versioned untuk **schema internal aplikasi**.
Keputusan "tanpa versioning/rollback konfigurasi" tidak berarti
migration internal boleh dilakukan tanpa kontrol. Dynamic target tables
dikelola oleh schema manager terpisah.

### 6.1 Role dan permission

-   Superadmin adalah role sistem dan selalu memiliki seluruh
    permission.
-   Role lain dapat dibuat, diubah, dan dihapus oleh user yang memiliki
    permission pengelolaan RBAC.
-   Permission disimpan granular, misalnya `connections.read`,
    `connections.create`, `connections.update`, `connections.delete`,
    `sync.run`, `sync.pause`, `logs.read`, `users.manage`,
    `roles.manage`, `settings.manage`, `backup.create`,
    `backup.download`.
-   Semua endpoint memeriksa permission di backend. Menyembunyikan
    tombol di frontend bukan kontrol keamanan.
-   Cegah penghapusan role sistem/superadmin dan cegah hilangnya
    superadmin terakhir.
-   Audit perubahan role dan permission.

## 7. Security blueprint

### 7.1 Credential dan encryption

-   Password aplikasi: Argon2id dengan salt unik.
-   Credential Microsoft 365: enkripsi authenticated encryption
    AES-256-GCM atau algoritma AEAD setara.
-   Encryption key tidak boleh disimpan di database, image, source code,
    atau repository.
-   Key diberikan melalui Docker Secret atau file secret read-only saat
    runtime. Backup key dikelola terpisah dari backup database.
-   Jangan menggunakan satu key hard-coded di `docker-compose.yml`.
-   Terapkan key version identifier agar rotasi key dapat direncanakan.
-   Access token disimpan hanya dalam cache sementara dan tidak pernah
    ditampilkan ke UI/log.
-   Refresh token (jika provider menggunakannya) diperlakukan sebagai
    secret dan dienkripsi.
-   Field-level encryption untuk field data SharePoint yang ditandai
    sensitif: enkripsi di application layer sebelum disimpan ke
    PostgreSQL. Simpan ciphertext, nonce, tag, dan key version. UI harus
    menjelaskan bahwa pencarian/filter/sort atas ciphertext tidak
    tersedia kecuali ada desain indeks khusus.
-   Jangan menganggap `pgcrypto` sendirian menyelesaikan pengelolaan
    key.

### 7.2 Web security

-   HTTPS wajib di production.
-   Secure, HttpOnly, SameSite cookies untuk session.
-   CSRF protection bila menggunakan cookie session.
-   Rate limit login dan endpoint sensitif.
-   Session expiry dan logout/revocation.
-   Validasi input dan output encoding.
-   CORS allowlist, bukan wildcard.
-   Security headers pada reverse proxy.
-   Batasi ukuran request, sample data, dan payload log.
-   Proteksi SSRF saat menerima URL SharePoint.
-   SQL injection prevention: SQLx bind parameters untuk values;
    identifier dinamis wajib melalui allowlist/quoting helper.
-   Jangan menyimpan password dalam plaintext walaupun hanya sementara
    di log atau job payload.
-   Secret masking pada seluruh response API.

### 7.3 Audit

Catat minimal: - Login sukses/gagal, logout. - Create/update/delete
user, role, permission. - Create/update/delete koneksi/List. -
Credential ditambahkan/diganti/diuji (tanpa merekam nilainya). -
Perubahan jadwal, mapping, dan setting. - Sync manual, pause/resume,
maintenance mode. - Backup dibuat/diunduh/dihapus. - Perubahan
konfigurasi notifikasi. - Aktivitas housekeeping dan schema change
otomatis.

Audit event berisi actor, timestamp, action, resource type/id, outcome,
request/correlation ID, dan metadata yang sudah disanitasi. Jangan
mencatat password, token, encryption key, atau isi field sensitif.

## 8. Scheduler, queue, dan worker

### 8.1 Scheduler

-   Setiap List mempunyai interval sync sendiri.
-   Global timezone default `Asia/Jakarta`; setting global dapat diubah.
-   Simpan waktu internal dalam UTC (`TIMESTAMPTZ`), tampilkan sesuai
    timezone global.
-   Interval dapat diubah tanpa restart container.
-   Perubahan interval berlaku pada jadwal berikutnya dan harus
    tercermin di UI.
-   Global maintenance mode menghentikan dispatch job baru. Job yang
    sedang berjalan diselesaikan dengan aman atau dihentikan secara
    graceful sesuai batas waktu.
-   Jika jadwal berikutnya tiba saat sync List yang sama masih berjalan,
    **skip** jadwal itu; jangan overlap dan jangan menumpuk job
    duplikat.

### 8.2 Queue dan locking

-   Gunakan PostgreSQL-backed queue pada versi awal untuk menghindari
    dependency tambahan.
-   Claim job secara atomic menggunakan row locking
    (`FOR UPDATE SKIP LOCKED`) atau mekanisme setara.
-   Gunakan lease/heartbeat agar job yang worker-nya mati dapat
    dipulihkan.
-   Unique active job constraint per List.
-   Idempotency key per List + sync generation/cursor.
-   Bounded global concurrency dan per-List concurrency; nilai dapat
    dikonfigurasi admin dengan batas aman.
-   Job memiliki timeout, retry policy, attempt count, next retry time,
    dan dead-letter/error state.

### 8.3 Retry

Retry untuk: - Network timeout/reset. - HTTP 429 dengan `Retry-After`. -
HTTP 5xx sementara. - Token refresh transient failure.

Jangan retry tanpa batas untuk: - Invalid credentials. - MFA/Conditional
Access block. - Missing consent/permission. - Site/List tidak
ditemukan. - Schema incompatibility yang membutuhkan tindakan admin.

## 9. Sync run, log, retention, housekeeping

Setiap sync run menyimpan: - Start/end time, duration. - Connection/List
ID. - Trigger: scheduled/manual. - Status:
queued/running/success/partial/failed/cancelled/skipped. - Jumlah item
fetched/inserted/updated/deleted/skipped. - Jumlah halaman/batch. -
Retry count dan throttling count. - Cursor state sebelum/sesudah (jangan
tampilkan token sensitif). - Schema changes. - Error summary dan detail
terstruktur.

Retensi log dapat diatur admin dalam hari. Housekeeping: - Menghapus
detail log yang melewati retensi. - Menghapus notification events lama
sesuai retensi yang ditetapkan. - Membersihkan job selesai/expired yang
sudah tidak dibutuhkan. - Tidak menghapus audit log aktif atau data
hasil sinkronisasi sebagai efek samping retensi log. - Catat hasil
housekeeping dan jumlah record yang dihapus. - Housekeeping tidak boleh
berjalan bersamaan dengan operasi yang dapat menghapus histori yang
masih dipakai.

## 10. Notifikasi

Sediakan sistem channel yang extensible: - Email. - Webhook generik. -
Telegram/WhatsApp melalui webhook atau gateway eksternal yang
dikonfigurasi admin. - Channel lain dapat ditambahkan melalui adapter.

Notifikasi minimal: - Sync gagal setelah retry habis. - Sync berhasil
kembali setelah sebelumnya gagal. - Credential/authentication expired
atau ditolak. - Schema change gagal. - Maintenance mode
aktif/nonaktif. - Backup selesai/gagal. - Worker atau database health
check gagal.

Konfigurasi channel harus dapat dibuat/diubah/dinonaktifkan admin.
Simpan secret webhook/token dalam bentuk terenkripsi. Gunakan
notification queue, retry, deduplication, dan masking. Jangan mengirim
data SharePoint mentah dalam notifikasi.

## 11. Web UI/UX

UI sederhana, modern, responsif untuk desktop/tablet/mobile. Gunakan
React + TypeScript + Tailwind CSS. Semua halaman memiliki identitas:
**ListBridge --- Railway Signaling & Telecommunication Maintenance**

Identitas unit tampil di login page, sidebar, dashboard, dan footer.

Halaman: 1. **Login** --- username/password aplikasi, branding unit,
language/theme selector. 2. **Dashboard** --- total List, aktif/paused,
last sync, failed sync, next sync, recent activity. 3. **Connections /
SharePoint Lists** --- daftar koneksi, status, search/filter,
create/edit/delete. 4. **Add/Edit List wizard** --- credential, URL,
Test Connection, sample data, target table, mapping, schedule, review.
5. **List detail** --- statistik, record count, column schema, mapping,
jadwal berikutnya, status cursor, histori, error. 6. **Sync history**
--- filter tanggal, List, status, trigger; detail run. 7. **Users** ---
user management. 8. **Roles & Permissions** --- role dinamis dan
permission matrix. 9. **Notifications** --- channel dan delivery
history. 10. **Settings** --- timezone, language default, theme default,
concurrency, max Lists, retention, maintenance mode. 11. **Backup** ---
tombol create backup, status/progress, daftar backup dan download. 12.
**System health** --- health check API, worker, database, Graph
connectivity. Bukan dashboard resource metrics.

Ketentuan UX: - Loading, empty, success, warning, dan error state
konsisten. - Konfirmasi untuk aksi destructive. - Jangan tampilkan
credential dalam bentuk plaintext setelah disimpan. - Sample data harus
terbatas dan bisa disamarkan. - Semua tabel punya pagination. - Mobile
layout tidak boleh mengandalkan tabel lebar tanpa responsive handling. -
Bahasa Indonesia dan Inggris dapat diganti dari UI. - Light/Dark mode:
manual atau ikut system preference. - Accessibility: keyboard
navigation, label input, focus state, kontras memadai.

## 12. Internal API

REST API hanya untuk kebutuhan Web UI. Tidak dipublikasikan sebagai
integration API eksternal pada versi awal.

Kelompok endpoint (nama final boleh disesuaikan): - `/api/auth/*` -
`/api/me` - `/api/dashboard` - `/api/connections` -
`/api/connections/{id}/test` - `/api/connections/{id}/preview` -
`/api/connections/{id}/sync` - `/api/connections/{id}/pause` -
`/api/sync-runs` - `/api/sync-runs/{id}` - `/api/users` - `/api/roles` -
`/api/permissions` - `/api/settings` - `/api/notifications/channels` -
`/api/backups` - `/api/health`

Standar: - JSON request/response. - Pagination dan filter konsisten. -
Error envelope konsisten dengan code, message, details,
correlation_id. - Validasi RBAC di setiap route. - Credential/token
tidak pernah dikembalikan. - Endpoint internal tidak boleh dianggap aman
hanya karena tidak didokumentasikan. - OpenAPI spec dihasilkan dan diuji
terhadap implementasi.

## 13. Backup dan restore

Versi awal menyediakan **manual backup melalui tombol Web UI**: -
Backend menjalankan `pg_dump` melalui proses terkontrol atau
library/tool resmi yang tersedia di image. - Backup disimpan pada volume
khusus. - Tampilkan waktu, ukuran, status, dan checksum. - Download
hanya untuk permission yang sesuai. - Lindungi endpoint backup dari path
traversal dan arbitrary file access. - Backup database tidak menyertakan
encryption key. - Encryption key disimpan/backup terpisah oleh
administrator. - Dokumentasikan restore procedure secara manual dan uji
pada environment terpisah. - Jangan menyatakan backup valid sebelum
proses selesai dan checksum berhasil diverifikasi.

## 14. Docker dan deployment

Production Compose minimal: - `reverse-proxy` - `app` (Axum API +
frontend assets) - `worker` - `postgres`

Ketentuan: - Multi-stage Docker build. - Non-root user. - Read-only
filesystem jika memungkinkan. - Drop Linux capabilities yang tidak
dibutuhkan. - Healthcheck pada app, worker, dan PostgreSQL. - Restart
policy. - CPU/memory limits. - Logging rotation. - Persistent volume
untuk PostgreSQL dan backup. - Docker network internal untuk
app/worker/database. - Hanya reverse proxy yang expose port ke host. -
Secrets diberikan melalui Docker Secrets atau secret files read-only. -
Pin image tag; jangan gunakan `latest` untuk production. - Graceful
shutdown dan worker drain. - `.env.example` hanya berisi non-secret
configuration. - Jangan commit `.env`, credential, key, token, backup,
atau data SharePoint.

Sediakan: - `compose.dev.yml` - `compose.prod.yml` - `Dockerfile` -
`.dockerignore` - healthcheck scripts bila diperlukan - dokumentasi
install, upgrade manual, backup, restore, dan troubleshooting.

Update versi baru: dashboard hanya menampilkan notifikasi versi baru dan
instruksi update manual; tidak melakukan auto-update.

## 15. Health check

Health check minimum: - API liveness. - API readiness. - Database
connectivity. - Worker heartbeat. - Queue backlog/worker availability
secara status ringkas. - Last successful Graph connectivity (bukan
panggilan Graph terus-menerus).

Health check tidak boleh membocorkan detail internal, credential,
hostname sensitif, atau stack trace kepada user tanpa permission.

## 16. Observability dan error handling

-   Structured JSON logs.
-   Correlation ID dari request sampai job/run.
-   Tracing dengan `tracing` dan `tracing-subscriber`.
-   Masking secret pada semua log.
-   Error taxonomy: auth, permission, Graph API, throttling, network,
    database, schema, scheduler, notification, backup.
-   User-facing error message harus actionable; detail teknis hanya
    untuk role yang berwenang.
-   Log level configurable.
-   Rotasi log container dan retensi database berjalan terpisah.

## 17. Rekomendasi struktur repository

``` text
listbridge/
├── BLUEPRINT.md
├── README.md
├── LICENSE
├── .gitignore
├── .dockerignore
├── .env.example
├── compose.dev.yml
├── compose.prod.yml
├── Dockerfile
├── backend/
│   ├── Cargo.toml
│   ├── Cargo.lock
│   ├── rust-toolchain.toml
│   ├── migrations/
│   └── src/
│       ├── main.rs
│       ├── lib.rs
│       ├── config/
│       ├── api/
│       ├── auth/
│       ├── rbac/
│       ├── security/
│       ├── microsoft_graph/
│       ├── connections/
│       ├── schema_manager/
│       ├── sync/
│       ├── scheduler/
│       ├── queue/
│       ├── notifications/
│       ├── backup/
│       ├── audit/
│       ├── housekeeping/
│       ├── health/
│       └── telemetry/
├── frontend/
│   ├── package.json
│   ├── tsconfig.json
│   ├── vite.config.ts
│   └── src/
│       ├── app/
│       ├── components/
│       ├── features/
│       ├── hooks/
│       ├── i18n/
│       ├── layouts/
│       ├── lib/
│       ├── routes/
│       └── styles/
├── deploy/
│   ├── reverse-proxy/
│   ├── secrets/
│   └── scripts/
├── docs/
│   ├── architecture.md
│   ├── security.md
│   ├── operations.md
│   └── api/
└── tests/
    ├── integration/
    ├── fixtures/
    └── e2e/
```

Struktur boleh berkembang, tetapi pemisahan domain harus dipertahankan.
Hindari satu file besar untuk seluruh backend.

## 18. Rust crate dan frontend dependency guidance

Pilih versi stabil yang saling kompatibel saat implementasi dimulai dan
commit lockfiles.

Backend kandidat: - `axum` - `tokio` - `sqlx` dengan fitur PostgreSQL,
runtime Tokio, migrations, dan TLS yang sesuai - `serde`, `serde_json` -
`reqwest` dengan rustls - `tracing`, `tracing-subscriber` - `argon2` -
crate AEAD yang terawat (misalnya AES-GCM) - `uuid`, `chrono`/`time` -
`validator` atau validasi domain sendiri - `tower`, `tower-http` -
`utoipa` atau solusi OpenAPI sepadan - `secrecy`/`zeroize` untuk
mengurangi paparan secret di memory

Frontend kandidat: - React + TypeScript + Vite - Tailwind CSS - React
Router - TanStack Query - React Hook Form + Zod - i18next atau solusi
i18n setara - komponen UI accessible yang konsisten

AI Agent wajib memeriksa maintenance status, advisories, lisensi, dan
kompatibilitas dependency. Jangan memilih crate hanya karena populer.

## 19. Testing strategy

### Unit test

-   URL parser dan SSRF guard.
-   Auth provider dan token expiry.
-   Graph pagination/delta parser.
-   Graph error classification dan retry.
-   Type mapper.
-   Identifier sanitizer/collision handling.
-   RBAC evaluator.
-   Encryption/decryption dan key version.
-   Scheduler interval dan timezone.
-   Retention cutoff.

### Integration test

-   PostgreSQL migrations.
-   SQLx repository.
-   Job claim/lease/heartbeat.
-   Dynamic table create/alter.
-   Upsert idempotent.
-   Delete reconciliation transaction.
-   Encryption at rest.
-   Audit log.
-   Backup generation/checksum.

### Contract test

-   Microsoft Graph response fixtures untuk list metadata, columns, list
    items, delta pages, tombstones, throttling, invalid cursor, dan
    permission failure.
-   Jangan menjadikan live tenant sebagai satu-satunya test suite.

### End-to-end test

-   Login dan RBAC.
-   Add List → Test Connection → Preview → Save.
-   Manual sync.
-   Scheduled sync.
-   Retry dan failure display.
-   Schema add/rename/type-change/delete.
-   Maintenance mode.
-   Retention housekeeping.
-   Manual backup.

### Security test

-   SQL injection pada identifier dinamis.
-   SSRF.
-   CSRF/session.
-   Brute-force login/rate limit.
-   Credential leakage di log/API/frontend.
-   Unauthorized role escalation.
-   Path traversal pada backup download.
-   Secret/key tidak masuk image atau repository.

## 20. Tahapan implementasi AI Agent

**Aturan mutlak:** implementasi dilakukan berurutan. Jangan melompati
fase. Setiap fase harus menghasilkan kode, test, dan catatan keputusan.
Jangan lanjut sebelum acceptance criteria fase tersebut lulus. Jangan
membuat seluruh aplikasi sekaligus dalam satu perubahan besar.

Status per 2026-12-22: Phase 0 sampai Phase 4 selesai dan terverifikasi
memakai Docker. Phase 5 --- Microsoft Graph connector --- adalah pekerjaan
berikutnya.

**Workflow konsistensi AI Agent:**

-   Gunakan knowledge graph di `graphify-out/` untuk navigasi. Untuk
    pertanyaan codebase, jalankan `graphify query "<pertanyaan>"`; pakai
    `graphify path` untuk relasi dan `graphify explain` untuk konsep.
    `GRAPH_REPORT.md` hanya untuk review arsitektur luas.
-   Skill proyek yang wajib dipakai: `listbridge-workflow`,
    `listbridge-docker-verification`, dan `listbridge-security-review`.
-   Agent proyek: `listbridge-implementer` untuk implementasi dan
    `listbridge-reviewer` untuk review tanpa edit.
-   Semua verifikasi dev/test berjalan di Docker. Host `cargo` dilarang.
-   Setelah mengubah kode, jalankan `graphify update .` sebelum menyatakan
    fase selesai.
-   Graph saat ini: 675 nodes, 1364 edges, 49 communities. Diagnostik
    melaporkan 191 dangling-endpoint edges, 2 self-loop edges, dan 63
    collapsed edges; perlakukan sebagai caveat extractor, bukan bukti relasi
    yang valid.
-   Update `README.md` dan `BLUEPRINT.md` yang sudah ada; jangan membuat
    dokumen baru tanpa permintaan eksplisit.

### Phase 0 --- Feasibility dan technical spike

Status: SELESAI. Keputusan auth dan batasan ROPC tercatat di
`docs/adr/0001-microsoft-auth-provider.md`.

Tasks: - Buat test tenant/account Microsoft 365 yang diizinkan untuk
pengujian. - Uji ROPC dengan akun tanpa MFA dan catat kegagalan
MFA/Conditional Access. - Uji Graph API untuk resolve site, list,
columns, sample items, pagination, dan delta. - Uji permission minimum
yang benar-benar diperlukan. - Putuskan provider auth yang dapat dipakai
untuk production. - Buat ADR singkat untuk keputusan auth.

Acceptance criteria: - Ada bukti request/response yang sudah
disanitasi. - Status ROPC dan batasannya terdokumentasi. - Tidak ada
implementasi yang mencoba melewati MFA/Conditional Access. - Jika
autentikasi tidak dapat dipakai, proyek berhenti pada gate ini sampai
provider yang layak disetujui.

### Phase 1 --- Repository, tooling, dan Docker skeleton

Status: SELESAI. Compose dev/prod, image non-root, dan health endpoint
terverifikasi di Docker.

Tasks: - Inisialisasi workspace Rust dan frontend React. - Setup lint,
format, test, build. - Buat Docker multi-stage dan Compose dev/prod
skeleton. - Setup PostgreSQL dan health checks.

Acceptance criteria: - `docker compose` dev dapat menjalankan stack. -
API health endpoint dan frontend placeholder dapat diakses. - Build
reproducible dan berjalan non-root pada image runtime.

### Phase 2 --- Database internal dan konfigurasi

Status: SELESAI. Migrations dari database kosong, repository SQLx,
bootstrap superadmin, config loader, dan secret-file loader sudah
terverifikasi.

Tasks: - Implementasikan migrations untuk users, RBAC, settings,
connections, sync state, jobs, logs, audit, notification, backup. -
Implementasikan SQLx repositories. - Buat bootstrap superadmin melalui
mekanisme aman. - Buat config loader dan secret-file loader.

Acceptance criteria: - Migrations berjalan dari database kosong. -
Superadmin bootstrap aman dan tidak memakai credential default. - Tidak
ada secret di source code atau log.

### Phase 3 --- Authentication aplikasi, session, dan RBAC

Status: SELESAI. Login/logout, session, Argon2id, CSRF, dynamic RBAC,
admin API, dan audit terverifikasi dengan test allow/deny.

Tasks: - Login/logout/session. - Password hashing Argon2id. - Dynamic
role/permission management. - Middleware authorization pada semua
endpoint. - Audit login dan perubahan RBAC.

Acceptance criteria: - Test akses allow/deny untuk tiap permission. -
Superadmin selalu full access. - User tanpa permission tidak dapat
mengakses resource melalui direct API.

### Phase 4 --- Security primitives

Status: SELESAI (2026-12-22). Implementasi utama:
`backend/src/security/crypto.rs` (AES-256-GCM, redaction),
`load_encryption_key`, `validate_sharepoint_url`, CORS allowlist, CSRF,
secure cookie, login rate limiting, dan helper credential terenkripsi di
`backend/src/repositories/connections.rs`. Verifikasi: `cargo fmt`,
`cargo clippy -D warnings`, 28 unit test, 6 integration test ignored,
semua frontend checks, rebuild Compose, dan smoke endpoint lolos di
Docker. Database dev di-reset sehingga hanya admin bootstrap yang ada.

Tasks: - Implementasi AEAD credential encryption. - Key loading dari
Docker Secret/file secret. - Masking dan redaction. - CSRF, rate
limiting, secure cookie, CORS allowlist. - SSRF protection untuk URL
input.

Acceptance criteria: - Credential tersimpan ciphertext dan dapat
didekripsi hanya oleh service yang memiliki key. - Key tidak berada di
PostgreSQL atau image. - Test memastikan secret tidak muncul pada
response/log. - URL internal/private ditolak.

### Phase 5 --- Microsoft Graph connector

Status: SELESAI (2026-12-22). Implementasi utama:
`backend/src/graph/` (AuthProvider, ROPC, token cache, site/list/columns/items,
pagination/delta, error classification/redaction), `backend/src/connections/`
(endpoint test/preview/saved preview, env-only tenant/client, AEAD credential),
`backend/migrations/0003_connections.sql`, dan `.env.example`/`compose.dev.yml`.
Verifikasi: `cargo fmt`, `cargo clippy -D warnings`, 47 unit test, 9 integration
test ignored (termasuk 3 fixture-backed Phase 5 di
`backend/tests/phase5_graph_integration.rs`), rebuild Compose, dan smoke endpoint
lolos di Docker. Test Connection, preview terbatas, pagination tanpa skip/duplikat,
serta MFA/Conditional Access unsupported/blocked dibuktikan dengan fixture lokal;
akuisisi terhadap tenant Graph production masih memerlukan env tenant/client dan
akun uji yang diizinkan ROPC. Sesuai
`docs/adr/0001-microsoft-auth-provider.md`, MFA/Conditional Access tidak diakali.

Tasks: - Implementasi AuthProvider interface. - Implementasi provider
ROPC hanya bila Phase 0 menyatakan layak. - Implementasi token cache dan
expiry. - Site/List resolution. - Columns metadata, sample data,
pagination. - Error classification dan throttling.

Acceptance criteria: - Test Connection membuktikan auth + akses List. -
Preview menampilkan sample data terbatas. - Pagination tidak melewatkan
atau menggandakan item pada fixture. - MFA/Conditional Access error
ditampilkan sebagai unsupported/blocked, bukan diakali.

### Phase 6 --- Dynamic schema manager

Status: SELESAI (2026-12-22). Implementasi utama:
`backend/migrations/0007_schema_management.sql`, `backend/src/schema/`
(identifier, types, manager, routes API preview/apply/get),
`backend/src/connections/mod.rs`, `backend/src/lib.rs`,
`backend/src/health/mod.rs`, serta `frontend/src/routes/Schema.tsx` dan
`frontend/src/lib/schema.ts` (pemilihan koneksi, target table, mapping nama/tipe
kolom, flag sensitif, preview DDL, apply dengan CSRF). Verifikasi: `cargo fmt`,
`cargo clippy -D warnings`, 55 unit test, 11 integration test ignored (termasuk
2 fixture-backed Phase 6 di `backend/tests/phase6_schema_integration.rs`),
semua frontend checks (5 unit test), rebuild Compose, dan smoke endpoint lolos
di Docker. Create table, validasi identifier, type mapping/JSONB,
add/rename/type-change/drop dengan metadata lengkap, mapping column, serta
audit `schema.applied` dibuktikan dengan fixture lokal; akuisisi tenant Graph
production masih memerlukan env tenant/client dan akun uji yang diizinkan ROPC.
Sesuai `docs/adr/0001-microsoft-auth-provider.md`, MFA/Conditional Access
tidak diakali.

Tasks: - Identifier normalization dan collision mapping. - Create target
table. - Metadata columns. - Type mapping sederhana dan JSONB untuk tipe
kompleks. - Add/rename/type-change/drop handling. - Column mapping
UI/API.

Acceptance criteria: - Schema dapat dibuat konsisten dari metadata
List. - Kolom baru ditambahkan. - Tipe yang tidak aman menghentikan sync
dengan error jelas. - Kolom dihapus hanya setelah metadata lengkap dan
tervalidasi. - SQL identifier tidak dapat diinjeksi.

### Phase 7 --- Full sync engine

Status: SELESAI (2026-12-22). Implementasi utama:
`backend/migrations/0008_full_sync_runs.sql`, `backend/src/sync/` (routes
full sync + run logs, engine pagination, bounded batch, typed upsert,
progress/error logging), `backend/src/schema/mod.rs`,
`backend/src/connections/mod.rs`, `backend/src/lib.rs`,
`backend/src/health/mod.rs`, serta
`backend/tests/phase7_full_sync_integration.rs`. Verifikasi: `cargo fmt`,
`cargo clippy -D warnings`, 59 unit test, 13 integration test ignored
(termasuk 2 fixture-backed Phase 7), semua frontend checks (5 unit test),
rebuild Compose, dan smoke endpoint lolos di Docker. Full sync pertama
mengisi tabel tujuan, pengulangan sync tidak membuat duplikasi, kegagalan
batch dicatat sebagai failed beserta error run, dan progress/audit tercatat
akurat pada fixture lokal; akuisisi tenant Graph production masih
memerlukan env tenant/client dan akun uji yang diizinkan ROPC. Sesuai
`docs/adr/0001-microsoft-auth-provider.md`, MFA/Conditional Access
tidak diakali.

Tasks: - Pagination dan bounded batch processing. - Idempotent upsert. -
Progress counters. - Transaction boundaries. - Sync run logging.

Acceptance criteria: - Full sync pertama mengisi tabel tujuan. -
Mengulang sync tidak membuat duplikasi. - Kegagalan batch tidak
menghasilkan status success palsu. - Progress dan hasil tercatat akurat.

### Phase 8 --- Incremental sync dan reconciliation

Status: SELESAI (2026-12-22). Implementasi utama:
`backend/migrations/0009_incremental_sync.sql`, `backend/src/sync/`
(incremental engine, delta capability/cursor classification, bounded
throttling retry, reconciliation, tombstone dan delete guard),
`backend/src/sync/full.rs`, `backend/src/sync/mod.rs`,
`backend/src/repositories/sync.rs`, serta
`backend/tests/phase8_incremental_sync_integration.rs`. Verifikasi:
`cargo fmt`, `cargo clippy -D warnings`, 61 unit test, 17 integration
test ignored (termasuk 4 fixture-backed Phase 8), semua frontend checks
(5 unit test), rebuild Compose, dan smoke endpoint lolos di Docker.
Delta/create/update/delete, cursor tidak maju saat gagal, recovery
invalid cursor, dan fallback delta unsupported terbukti pada fixture
lokal; raw deltaLink tidak diekspos lewat API. Akuisisi tenant Graph
production masih memerlukan env tenant/client dan akun uji yang
diizinkan ROPC. Sesuai
`docs/adr/0001-microsoft-auth-provider.md`, MFA/Conditional Access
tidak diakali.

Tasks: - Delta query capability detection. - Simpan/commit delta link
hanya setelah sync sukses. - Invalid cursor recovery. - Tombstone
handling. - Full reconciliation fallback. - Delete hanya setelah full
reconciliation valid.

Acceptance criteria: - Create/update/delete tercermin di PostgreSQL. -
Cursor tidak maju ketika run gagal. - Item tidak dihapus ketika satu
halaman reconciliation gagal. - Delta unsupported dapat beralih ke
fallback yang terdokumentasi.

### Phase 9 --- Scheduler, queue, retry, dan maintenance mode

Status: SELESAI (2026-12-22). Implementasi utama:
`backend/migrations/0010_scheduler_queue.sql`, `backend/src/sync/scheduler.rs`,
`backend/src/sync/queue.rs`, `backend/src/sync/full.rs`,
`backend/src/sync/incremental.rs`, `backend/src/sync/mod.rs`,
`backend/src/main.rs` (role `worker`), `backend/src/repositories/audit.rs`,
`backend/src/connections/mod.rs`, `compose.dev.yml` (service `worker`
opsional dengan profile `worker`), serta
`backend/tests/phase9_scheduler_queue_integration.rs`. Scheduler
mendukung interval/job_type dinamis tanpa restart, `FOR UPDATE SKIP LOCKED`,
skip overlap berdasarkan `sync_runs` + `sync_jobs` aktif, dan maintenance
mode global yang juga memblokir manual sync (503 `maintenance_mode`).
Queue memakai claim/lease atomik dengan heartbeat renewal, retry/backoff
eksponensial serta `Retry-After` Graph yang dibatasi, recovery lewat
lease expiry, dan audit `sync.run_started`/`sync.run_finished` dengan
actor `worker` untuk job terjadwal. Verifikasi: `cargo fmt`,
`cargo clippy -D warnings`, 64 unit test, 21 integration test ignored
(termasuk 4 fixture-backed Phase 9; 20 di DB bersama + 1 empty-DB
terpisah), semua frontend checks (5 unit test), rebuild Compose, smoke
endpoint, dan boot service `worker` lolos di Docker. Akuisisi tenant
Graph production masih memerlukan env tenant/client dan akun uji yang
diizinkan ROPC. Sesuai
`docs/adr/0001-microsoft-auth-provider.md`, MFA/Conditional Access
tidak diakali.

Tasks: - PostgreSQL job queue. - Scheduler interval dinamis. - Atomic
job claim dan lease. - Skip overlapping run per List. - Retry/backoff
dan throttling. - Global maintenance mode.

Acceptance criteria: - Interval berubah tanpa restart. - Satu List tidak
pernah memiliki dua sync aktif. - Jadwal yang overlap di-skip. - Worker
mati dapat dipulihkan melalui lease expiry. - Maintenance mode
menghentikan dispatch job baru.

### Phase 10 --- Admin UI

Tasks: - Branding dan responsive layout. - Login/dashboard. -
Connections wizard, Test Connection, preview. - List detail dan
history. - Users, roles, permissions. - Settings, maintenance mode,
backup, health. - i18n dan theme.

Acceptance criteria: - Alur Add List sampai sync dapat dilakukan dari
UI. - Layout usable pada mobile/tablet/desktop. - Bahasa dan tema dapat
diganti. - UI tidak pernah menampilkan credential mentah.

Status: SELESAI (2026-12-22). Implementasi utama:
`frontend/src/app/Layout.tsx`,
`frontend/src/app/PreferencesProvider.tsx`,
`frontend/src/components/PreferenceControls.tsx`,
`frontend/src/lib/api.ts`, `frontend/src/lib/i18n.ts`,
`frontend/src/routes/Connections.tsx`,
`frontend/src/routes/ConnectionDetail.tsx`,
`frontend/src/routes/Home.tsx`, `frontend/src/routes/Login.tsx`,
`frontend/src/routes/Schema.tsx`, `frontend/src/routes/Settings.tsx`,
`frontend/src/routes/Users.tsx`, `frontend/src/styles/index.css`, dan
`Dockerfile` (`npm ci --include=optional`). Admin UI menyediakan shell
responsive (sidebar desktop + menu mobile), branding ListBridge, kontrol
bahasa Indonesia/Inggris dan tema terang/gelap yang tersimpan di
localStorage, wizard Add List dengan Test Connection serta preview sampel
sebelum create, detail List dengan state/jadwal/manual sync (full,
incremental, reconcile)/saved preview/riwayat run/antrean job, manajemen
users/roles/permissions, serta settings maintenance mode, health, dan
placeholder backup Phase 12. Input password memakai `type="password"`,
dihapus setelah submit, tidak pernah dirender atau dimasukkan ke URL/log;
seluruh write mengirim header `x-csrf-token` dan mematuhi permission
RBAC. Untuk mendukung editor RBAC ditambahkan dua read endpoint
`GET /api/admin/users/{id}/roles` (`users.manage`) dan
`GET /api/admin/roles/{id}/permissions` (`roles.manage`) di
`backend/src/admin/mod.rs` memakai helper repository yang sudah ada.
Verifikasi: `cargo fmt`, `cargo clippy -D warnings`, 64 unit test,
21 integration test ignored (20 di DB bersama + 1 empty-DB terpisah),
frontend `format:check`/`typecheck`/`lint`/11 unit test/build, rebuild
Compose, smoke health + login `422` + SPA fallback `/connections`,
`/admin/users`, `/settings`, serta boot service `worker` lolos di
Docker. Alur Add List sampai sync tersedia dari UI; bukti tetap
fixture-local karena env tenant Graph production masih pending.

### Phase 11 --- Audit, notifications, retention, housekeeping

Tasks: - Audit event untuk seluruh aktivitas penting. - Email/webhook
adapters. - Notification queue, retry, dedupe. - Configurable log
retention. - Housekeeping scheduler.

Acceptance criteria: - Event penting tercatat. - Notifikasi
failure/recovery terkirim ke channel yang aktif. - Retensi hanya
menghapus data log/event yang ditentukan. - Data hasil sinkronisasi
tidak terhapus oleh housekeeping log.

Status: SELESAI (2026-12-23). Implementasi utama:
`backend/migrations/0011_notifications_housekeeping.sql`,
`backend/src/notifications/mod.rs`, `backend/src/housekeeping/mod.rs`,
`backend/src/sync/full.rs` (event gagal/pulih), `backend/src/sync/queue.rs`
(worker notifikasi + housekeeping),
`frontend/src/components/NotificationChannels.tsx`,
`frontend/src/components/RetentionSettings.tsx`,
`frontend/src/routes/Settings.tsx`, dan
`backend/tests/phase11_notifications_housekeeping_integration.rs`.
Adapter email memakai `lettre` dan webhook memakai HTTP; konfigurasi channel
disimpan terenkripsi dengan `EncryptedCredential` dan tidak pernah
dikembalikan mentah. Queue memakai klaim atomik, retry backoff, dan dedupe
per channel/event/run. Housekeeping menghapus audit, event notifikasi
terkirim/gagal, riwayat sync, sesi, dan login attempt lama sesuai retensi;
tabel data hasil sinkronisasi tidak disentuh. Verifikasi: `cargo fmt`,
`cargo clippy -D warnings`, 74 unit test, 22 integration test ignored
(21 di DB bersama + 1 empty-DB terpisah), semua frontend checks (16 unit
test), rebuild Compose, dan smoke API notifikasi/retensi/housekeeping lolos
di Docker.

### Phase 12 --- Backup, hardening, dan release

Tasks: - Manual backup melalui UI. - Checksum dan download
authorization. - Restore runbook. - Security test, integration test,
E2E. - Compose production hardening. - README dan operations guide. -
Release image/version notification manual.

Status: BERJALAN (2026-12-23). Backup manual melalui UI/API, checksum
SHA-256 yang diverifikasi ulang saat download, authorization `backup.create`
dan `backup.download`, audit event, serta pemberitahuan versi terbaru tanpa
auto-update sudah diimplementasikan. Compose production menambahkan reverse
proxy HTTPS, pemisahan network, secret files, container non-root/read-only,
resource limits, healthcheck, dan log rotation. README memuat runbook restore.
Verifikasi Docker: build dev, `cargo fmt`, Clippy, 87 unit test, 25
integration test ignored, test migration dari database kosong, seluruh
frontend checks (18 unit test), rebuild Compose, dan smoke liveness/readiness/
login page lulus. Revisi UI/UX (mapping kolom lanjutan dengan include/hidden,
urutan drag-and-drop, tipe PostgreSQL lengkap, preview contoh raw, edit koneksi
dan kredensial, branding/tagline, toggle bahasa berbendera, dashboard metric
cards role-aware, favicon) sudah diimplementasikan dan diverifikasi pada stack
dev dan prod-localtest. Konversi `TIMESTAMPTZ` ke `TIMESTAMP` kini mengikuti
nilai `TZ` dari `.env`/`.env.prod` (misalnya `TZ=Asia/Jakarta`): pool koneksi
PostgreSQL menyetel session `TimeZone` dan penulisan kolom `TIMESTAMP` memakai
`::timestamptz::timestamp`, sehingga nilai jam lokal konsisten; transisi tipe
kebalikannya tetap ditolak. Housekeeping worker kini juga membersihkan
`sync_jobs` selesai/gagal dan `schema_changes` sesuai retensi, menandai
`sync_runs` running yang heartbeat-nya macet lebih dari 6 jam sebagai
`failed`/`abandoned`, serta memakai migration
`0013_sync_heartbeat_housekeeping_indexes.sql`. Fitur visualisasi log
ditambahkan melalui migration `0014_audit_and_system_logs.sql`: halaman `/logs`
dengan tab Aktivitas Pengguna, Aktivitas Sistem (Audit Sistem dan Log Teknis),
serta Keamanan & Auth, filter dan detail payload; log teknis web/worker
dikumpulkan dari tracing ke `system_logs` dengan retensi default 14 hari.
Audit menyeluruh menemukan dan
memperbaiki beberapa bug tambahan: orphan running run, tombstone full sync,
pagination metadata kolom Graph, seeding permission RBAC saat startup,
pelanggaran nama koneksi duplikat, proteksi last-superadmin, heartbeat worker
saat job panjang, batas retry job, panic UTF-8, serta bug frontend (status
readiness dashboard, parser URL SharePoint, cache query saat logout/401,
form settings/retention, editor permission role, stale state antar-route, dan
race ganti koneksi schema). Sisa risiko operasional: file `.dump` di volume
`backupdata` dan baris `backup_records` belum memiliki retensi/hapus otomatis,
dan validasi kredensial/sertifikat deployment sebenarnya, browser E2E, serta
review keamanan akhir masih terbuka. Integration backup membuat dump, memeriksa checksum,
menguji izin download, mendeteksi file korup, lalu restore ke database
terpisah dan mendekripsi credential dengan key yang sama. Stack Compose
produksi diuji lokal pada project terisolasi dengan secret sementara dan
sertifikat self-signed: semua service healthy, HTTP mengalihkan ke HTTPS,
endpoint health/UI merespons 200, security headers terpasang, dan backup dapat
dibuat, didaftar, serta diunduh. Pemeriksaan container mengonfirmasi app,
worker, dan reverse proxy non-root/read-only tanpa capabilities; PostgreSQL
tidak mengekspos port host. Ditemukan dan diperbaiki konfigurasi network
frontend yang sebelumnya menghalangi publikasi port serta alias `app` yang
diperlukan reverse proxy. Validasi kredensial/sertifikat deployment sebenarnya,
browser E2E, dan review keamanan akhir masih terbuka. Jangan tandai fase selesai
sampai butir tersebut divalidasi.

Acceptance criteria: - Backup dapat dibuat dan checksum diverifikasi. -
Restore diuji pada environment terpisah dengan encryption key yang
benar. - Semua test kritis lulus. - Container berjalan non-root,
healthcheck aktif, resource limits dan log rotation diterapkan. - Tidak
ada critical/high security finding yang belum ditangani atau diterima
secara eksplisit.

## 21. Aturan kerja AI Agent

1.  Baca `BLUEPRINT.md` sepenuhnya sebelum mengubah kode.
2.  Mulai dari Phase 0; jangan langsung membuat seluruh aplikasi.
3.  Kerjakan satu fase pada satu waktu.
4.  Sebelum coding, tulis rencana file yang akan dibuat/diubah.
5.  Jangan mengubah keputusan produk tanpa mencatat alasan dan meminta
    persetujuan manusia jika berdampak pada scope, security, data loss,
    atau kompatibilitas.
6.  Setelah setiap task: format, lint, unit test, dan integration test
    yang relevan.
7.  Sebelum menyatakan fase selesai, tampilkan checklist acceptance
    criteria dengan bukti command/test result.
8.  Jangan menyembunyikan test yang gagal, memakai mock sebagai bukti
    integrasi live, atau mengklaim fitur selesai jika hanya placeholder.
9.  Jangan memasukkan secret nyata ke prompt, source code, fixture,
    screenshot, log, atau commit.
10. Jangan melakukan operasi destructive terhadap database pengguna
    tanpa konfirmasi eksplisit dan backup yang tervalidasi.
11. Jangan menghapus kolom/record hanya berdasarkan data parsial.
12. Jangan mengubah schema internal secara manual di luar SQLx
    migration.
13. Pertahankan test regression untuk setiap bug yang diperbaiki.
14. Jika spesifikasi ambigu, pilih opsi paling aman dan dokumentasikan
    pertanyaan/assumption; jangan mengarang requirement.
15. Berhenti dan laporkan jika ada blocker autentikasi Microsoft 365,
    permission, atau keamanan.
16. Setiap fase menghasilkan ringkasan: perubahan, file, test, risiko
    tersisa, dan status acceptance criteria.

## 22. Definition of Done

ListBridge dianggap siap untuk pilot jika: - Admin dapat login dan
mengelola role/permission. - Admin dapat mendaftarkan List, menguji
koneksi, melihat sample, dan menyimpan konfigurasi. - Credential
tersimpan terenkripsi dan key dikelola terpisah. - Full sync dan
incremental sync yang didukung dapat berjalan idempotent. - Schema
target mengikuti metadata SharePoint dengan guardrail destructive. -
Item yang dihapus tidak menyebabkan data loss akibat sync parsial. -
Interval dinamis, manual sync, retry, skip overlap, dan maintenance mode
berfungsi. - Log, audit, retensi, notifikasi, dan backup manual
berfungsi. - UI responsif, bilingual, light/dark. - Docker production
stack memiliki HTTPS reverse proxy, network isolation, healthcheck,
resource limit, logging rotation, dan persistent volume. - Seluruh
acceptance criteria fase lulus dan runbook operasional tersedia.

------------------------------------------------------------------------

## 23. Catatan keputusan yang harus dikonfirmasi saat pilot

Hal berikut tidak boleh ditebak AI Agent: - Apakah tenant Microsoft 365
mengizinkan auth provider yang dipilih. - Permission Graph minimum yang
benar-benar cukup untuk List yang digunakan. - Batas concurrency dan
interval yang aman terhadap throttling. - Daftar field SharePoint yang
diklasifikasikan sensitif dan wajib dienkripsi. - Kebijakan backup
retention dan lokasi penyimpanan backup. - Apakah attachment binary
perlu masuk scope versi berikutnya. - Apakah penghapusan kolom otomatis
perlu approval tambahan setelah pilot.

**Prinsip utama:** data source adalah SharePoint; PostgreSQL adalah
salinan read-only untuk konsumsi internal. Keutuhan data, keamanan
credential, dan kemampuan mendeteksi sync yang tidak lengkap lebih
penting daripada kecepatan menyelesaikan job.

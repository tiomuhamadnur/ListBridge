# Phase 3 Plan - Authentication aplikasi, session, dan RBAC

## Tujuan

Menambahkan autentikasi aplikasi, sesi aman, dan enforcement RBAC untuk seluruh endpoint internal.

## Ruang lingkup

- Tabel sesi/login attempt (migrasi baru) dan repository terkait.
- Password hashing/verifikasi Argon2id (sudah ada) + kebijakan lockout/rate limit login.
- Endpoint auth: login, logout, me (session check), CSRF/session cookie.
- Middleware authN + authZ berbasis permission code (`rbac::PERMISSIONS`).
- API manajemen user/role/permission dasar (minimal untuk superadmin).
- Audit log untuk login sukses/gagal/logout dan perubahan RBAC/user.
- UI login sederhana + guard route.

## Acceptance criteria (BLUEPRINT)

- Test akses allow/deny untuk tiap permission.
- Superadmin selalu full access.
- User tanpa permission tidak dapat mengakses resource melalui direct API.

## Catatan implementasi

- Session cookie: HttpOnly, Secure (configurable dev), SameSite=Lax/Strict sesuai flow, rotasi session saat login.
- Jangan log password/token/session secret.
- Semua endpoint baru wajib melewati middleware authorization kecuali health/login publik yang ditentukan.
- Siapkan test integrasi untuk allow/deny matrix.

## Verifikasi target

- `cargo fmt --all -- --check`
- `cargo test`
- `cargo clippy --all-targets -- -D warnings`
- Test integrasi DB: auth + RBAC allow/deny.

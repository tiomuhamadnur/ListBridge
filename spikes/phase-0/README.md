# Phase 0 — Feasibility & technical spike

Status: **lulus untuk tenant uji** (ROPC memakai client ID milik tenant). Bukti tersimpan di `evidence/spike-20261221T145631Z.json`; ringkasan di `docs/phase-0-summary.md`. Client ID first-party Microsoft tetap ditolak dengan `AADSTS65002`.

Tujuan: membuktikan apakah ROPC dan Microsoft Graph dapat dipakai sebelum membangun sync engine. Lihat `BLUEPRINT.md` §20 Phase 0 dan `docs/adr/0001-microsoft-auth-provider.md`.

## Aturan kredensial

- Jangan menempelkan password, token, client secret, atau email asli ke chat, source, fixture, screenshot, log, atau commit.
- Password dibaca dari file secret (`LISTBRIDGE_SPIKE_PASSWORD_FILE`) atau, sebagai fallback, environment variable. File secret harus berada di luar repository atau sudah terdaftar di `.gitignore`.
- Harness tidak menerima password sebagai argumen CLI dan tidak pernah menulis token ke evidence.
- Evidence yang dihasilkan sudah diredaksi dan diverifikasi terhadap nilai rahasia yang dipakai saat run.

## Menjalankan

Harness memakai Python 3.12 standard library saja, tanpa dependency tambahan.

```powershell
$env:LISTBRIDGE_SPIKE_TENANT_ID = '<tenant-id-uji>'
$env:LISTBRIDGE_SPIKE_CLIENT_ID = '<public-client-id-uji>'
$env:LISTBRIDGE_SPIKE_USERNAME = '<akun-uji@domain>'
$env:LISTBRIDGE_SPIKE_PASSWORD_FILE = 'C:\path\di\luar\repo\password.txt'
$env:LISTBRIDGE_SPIKE_SITE_URL = 'https://<tenant>.sharepoint.com/sites/<site>'
$env:LISTBRIDGE_SPIKE_SCOPE = 'https://graph.microsoft.com/Sites.Read.All offline_access'
python spikes/phase-0/graph_spike.py
```

`LISTBRIDGE_SPIKE_CLIENT_ID` harus berasal dari app registration milik tenant dengan **Allow public client flows** aktif dan delegated permission `Sites.Read.All`. Client ID first-party Microsoft (Azure CLI, Office, PowerShell) ditolak dengan `AADSTS65002` karena memerlukan preauthorization; itu bukan bukti MFA/Conditional Access.

`LISTBRIDGE_SPIKE_TENANT_ID` boleh berupa domain tenant (misalnya `contoso.co.id`) atau GUID tenant ID.

Opsional: `LISTBRIDGE_SPIKE_SITE_ID`, `LISTBRIDGE_SPIKE_LIST_ID`, `LISTBRIDGE_SPIKE_SAMPLE` (1–10, default 5), `LISTBRIDGE_SPIKE_MAX_PAGES` (1–10, default 3), `LISTBRIDGE_SPIKE_OUTPUT_DIR`.

Exit code: `0` = auth berhasil dan Graph diperiksa, `2` = auth ditolak/blokir (MFA/Conditional Access/consent), `1` = konfigurasi atau error lain.

## Test offline

```powershell
python -m unittest discover -s spikes/phase-0 -p 'test_*.py'
```

Test mencakup redaksi secret, klasifikasi error AADSTS, validasi host Graph, SSRF guard URL SharePoint, deteksi duplikat pagination, dan jaminan tidak ada secret di evidence.

## Yang harus dibuktikan dari evidence

- [ ] ROPC request/response tersanitasi: status HTTP, `error`, dan kode AADSTS (tanpa token/password/email utuh).
- [ ] Status ROPC untuk tenant uji: layak atau tidak, beserta batasannya.
- [ ] Tidak ada percobaan melewati MFA/Conditional Access.
- [ ] Graph: resolusi site/list, metadata kolom, sample data terbatas, pagination tanpa duplikat.
- [ ] Capability delta: didukung atau tidak; link delta tidak disimpan mentah.
- [ ] Permission minimum yang benar-benar cukup (jangan mengasumsikan).
- [ ] Jika auth tidak layak, proyek berhenti di gate ini sampai provider disetujui manusia.

Format ringkas evidence ada di `EVIDENCE_TEMPLATE.md`. File evidence mentah berada di `spikes/phase-0/evidence/` dan sengaja tidak di-commit.

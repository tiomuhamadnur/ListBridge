# Phase 0 — Ringkasan hasil

Tanggal: 2026-12-21
Status: **Lulus** (gate autentikasi Microsoft 365 untuk tenant uji)

## Perubahan

- Menambah harness spike ROPC + Graph berbasis Python standard library di `spikes/phase-0/graph_spike.py`.
- Menambah 28 unit test offline di `spikes/phase-0/test_graph_spike.py`.
- Menambah panduan, template evidence, ADR keputusan auth, dan `.gitignore` untuk mencegah secret/evidence masuk commit.
- Parser URL diperluas untuk site `/personal/` dan menangkap hint nama List dari URL `AllItems.aspx`.
- Deteksi error ditambah untuk `AADSTS65002` (client ID first-party Microsoft ditolak, bukan indikasi MFA/Conditional Access).

## File

- `spikes/phase-0/graph_spike.py`
- `spikes/phase-0/test_graph_spike.py`
- `spikes/phase-0/README.md`
- `spikes/phase-0/EVIDENCE_TEMPLATE.md`
- `spikes/phase-0/evidence/spike-20261221T145631Z.json` (gitignored)
- `docs/adr/0001-microsoft-auth-provider.md`
- `.gitignore`

## Bukti dan test

- `python -m unittest discover -s spikes/phase-0 -p 'test_*.py'` → 28 test lulus.
- Live run dengan client ID milik tenant → exit code `0`.
- Evidence terverifikasi tidak mengandung password, token, atau email utuh; hanya fingerprint dan identitas termasker.
- File password sementara di luar repository sudah dihapus setelah pengujian.

## Status acceptance criteria Phase 0

- [x] Ada bukti request/response yang sudah disanitasi — `spike-20261221T145631Z.json`.
- [x] Status ROPC dan batasannya terdokumentasi — ADR 0001.
- [x] Tidak ada percobaan melewati MFA/Conditional Access — error hanya diklasifikasikan dan dihentikan.
- [x] Provider auth layak untuk pilot → lanjut ke Phase 1; tidak ada gate yang memblokir.

## Hasil pengujian signifikan

- ROPC: HTTP 200, token diterima, `expires_in` lazim; tidak ada error MFA/Conditional Access untuk akun uji.
- Client ID first-party Microsoft: `AADSTS65002` — tidak dapat dipakai.
- Graph: site dan List `Gangguan RSISM` ter-resolusi; 43 kolom; 15 item dari 3 halaman tanpa duplikat; semua continuation URL ber-host `graph.microsoft.com`.
- Delta: endpoint merespons HTTP 200 dengan continuation URL valid; `@odata.deltaLink` belum tercapai dalam batas 3 halaman spike.
- Permission yang terpakai: delegated `Sites.Read.All` + `offline_access`.

## Risiko tersisa

- ROPC tidak universal: akun lain di tenant dengan MFA/Conditional Access tetap akan ditolak dan harus dilaporkan, bukan diakali.
- Permission minimum serta batas concurrency/interval belum disetujui admin (BLUEPRINT §23).
- `@odata.deltaLink` harus diikuti sampai ditemukan dan baru di-commit setelah transaksi sukses pada Phase 8.
- Metadata kolom tidak memakai field generik `type`; tipe harus dibaca dari properti spesifik (`text`, `choice`, `dateTime`, dan sebagainya). Property key sudah direkam di evidence untuk Phase 6.
- Banyak kolom sistem/read-only pada List uji; mapping Phase 6 perlu filter dan collation-safe snake_case.
- Kredensial uji pernah dikirimkan dalam prompt; disarankan rotasi password setelah pilot.

## Langkah berikutnya

Phase 1 — repository, tooling, dan Docker skeleton.

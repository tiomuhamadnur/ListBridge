# Template bukti Phase 0

Contoh di bawah **fiktif** dan hanya menunjukkan bentuk evidence yang tersanitasi. Jangan menempelkan nilai asli ke repository, chat, atau dokumentasi.

```json
{
  "phase": 0,
  "generated_at": "2026-12-21T00:00:00+00:00",
  "tenant_fingerprint": "a1b2c3d4e5f6",
  "client_fingerprint": "0f1e2d3c4b5a",
  "identity": "u***@contoso.com",
  "scope": "https://graph.microsoft.com/Sites.Read.All offline_access",
  "auth": {
    "provider": "ropc",
    "result": "blocked",
    "http_status": 400,
    "token_received": false,
    "expires_in": null,
    "classification": {
      "category": "conditional_access_blocked",
      "evidence_code": "AADSTS53003",
      "http_status": 400,
      "retryable": false,
      "unsupported_for_ropc": true
    }
  },
  "graph": {
    "skipped": true,
    "reason": "no_token"
  },
  "gates": {
    "ropc_usable": false,
    "mfa_or_ca_detected": true,
    "graph_checked": false
  }
}
```

## Catatan pengisian

- `*_fingerprint` adalah hash pendek, bukan identifier asli.
- `evidence_code` boleh berisi kode AADSTS karena tidak bersifat rahasia; itu bukti klasifikasi.
- `access_token`, `refresh_token`, `password`, `client_secret`, dan header `Authorization` tidak boleh muncul dalam bentuk apa pun.
- `identity` hanya menampilkan karakter pertama local-part.
- Nilai `@odata.nextLink` dan `@odata.deltaLink` tidak dicatat apa-adanya; cukup status host validation dan keberadaannya.
- Untuk kasus auth berhasil, `graph` berisi blok `site`, `lists`, `list`, `columns`, `items`, dan `delta` dengan hitungan serta klasifikasi error, bukan payload mentah.
- Jika `result` = `blocked` karena MFA/Conditional Access/consent, Phase 0 **belum lulus** dan implementasi tidak boleh lanjut ke Phase 5 dengan ROPC.

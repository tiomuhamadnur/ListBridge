---
name: listbridge-security-review
description: "Use when reviewing or implementing ListBridge auth, secrets, credentials, CORS, SSRF, redaction, or Phase 4/5 security primitives. Enforces secret-file handling, AEAD credential storage, and verification checks."
---

# ListBridge Security Review

Use this skill for auth, secret, credential, CORS, SSRF, redaction, and Microsoft Graph connector work.

1. Secrets come from a Docker secret or secret file, never from source, PostgreSQL, or an image layer. `secrets/`, `*.key`, and `*.pem` are ignored by Git.
2. The encryption key must be exactly 32 bytes, supplied as hex or base64 through `LISTBRIDGE_ENCRYPTION_KEY_FILE`; its version comes from `LISTBRIDGE_ENCRYPTION_KEY_VERSION`.
3. Credentials are stored only as `credential_ciphertext`, `credential_nonce`, `credential_tag`, and `key_version` in `sharepoint_connections`. Plaintext must never reach a repository, log, response, or test artifact.
4. Decrypt only in the service holding the key. `Debug` output for key and credential types must show `[REDACTED]` or ciphertext only.
5. On Windows Docker Desktop, bind-mounted secrets appear as mode `0777`. The dev compose copies the secret to `/tmp/app_encryption_key` and chmods it `0400` before starting the service; do not weaken `read_secret_file` to accept group/other-writable files globally.
6. CORS uses an explicit allowlist from `LISTBRIDGE_CORS_ALLOWED_ORIGINS`, credentials enabled, and `x-csrf-token` allowed. Never combine wildcard origins with credentials.
7. SharePoint URLs must be HTTPS, use a Microsoft SharePoint host, port 443 only, and contain no IP literal, userinfo, query, or fragment.
8. Session cookies are `HttpOnly`, `SameSite=Lax`, and `Secure` only when `LISTBRIDGE_COOKIE_SECURE` is enabled. CSRF is required for state-changing API calls.
9. Verification must include unit tests for tampered tag, wrong key version, short key, debug redaction, URL rejection, and integration tests that read raw DB columns to confirm no plaintext at rest.

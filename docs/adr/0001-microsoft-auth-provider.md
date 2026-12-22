# ADR 0001 — Microsoft 365 authentication provider

- **Status:** Accepted for pilot — ROPC is optional and tenant-specific (Phase 0 passed)
- **Date:** 2026-12-21
- **Scope:** `BLUEPRINT.md` §2.1, §4.1, §20 Phase 0, §23
- **Approval:** tenant-owned public client supplied by human; final production provider remains subject to §23 confirmation

## Context

The initial product request is email/password authentication against Microsoft 365. In the Microsoft identity platform this maps to Resource Owner Password Credentials (ROPC). Microsoft marks ROPC as not recommended: it is incompatible with MFA and Conditional Access, has limitations for federated accounts, and is not able to satisfy modern tenant policies. The application must be read-only against SharePoint and must never circumvent MFA, Conditional Access, CAPTCHA, or tenant policy.

Because some organizational accounts use MFA or Conditional Access, username/password cannot be promised for all accounts. The auth layer must be replaceable without changing the sync engine.

## Options

| Option | Use case | Constraints |
| --- | --- | --- |
| A — ROPC | Optional, only for tenants/accounts that explicitly allow it | No MFA, no Conditional Access, no federated accounts; blocked accounts must be reported, not retried |
| B — OAuth Authorization Code + PKCE | Interactive login, user-delegated access | Requires interactive sign-in and redirect handling; refresh token must be encrypted |
| C — App-only client credentials | Unattended scheduled sync | Requires tenant admin consent and least-privilege application permissions |

## Decision

Phase 0 evidence shows ROPC succeeds for the pilot tenant/account when using a **tenant-owned public client** with `Sites.Read.All` delegated permission. Microsoft first-party client IDs are rejected with `AADSTS65002` and are not usable. No MFA or Conditional Access block was observed for the tested account; that is not proof that all accounts in the tenant are exempt.

Direction for Phase 5:

1. Define an `AuthProvider` interface so providers can be added or swapped without touching the sync engine.
2. Implement ROPC as an **optional** provider for tenants that explicitly permit it, using a tenant-owned public client ID.
3. Keep B and C available as alternatives for accounts or tenants where ROPC is blocked; do not treat ROPC as universal.
4. Never attempt to bypass MFA, Conditional Access, or any tenant control.
5. On rejection, return a structured, actionable status and do **not** save the connection as valid.
6. Do not advertise email/password as universal support in the Add Connection UI or admin docs.

## Consequences

- Phase 0 is a hard gate: if no viable provider is confirmed, work stops until a human approves one.
- UI copy and admin documentation must state the auth limitation explicitly.
- Test Connection must distinguish `invalid_credentials`, `mfa_required`, `conditional_access_blocked`, `consent_required`, `permission`, `throttling`, `network/TLS`, and `unknown`.
- Credentials and tokens never reach the frontend, logs, fixtures, or repository.

## Gate evidence

- Sanitized evidence: `spikes/phase-0/evidence/spike-20261221T145631Z.json` (token/password/email redacted; fingerprints only).
- ROPC: HTTP 200, token received, `expires_in` present; no MFA/CA error for the tested account.
- Graph: site resolved (HTTP 200), list `Gangguan RSISM` resolved via URL hint, 43 columns returned, 15 items across 3 pages with 0 duplicates, all continuation hosts valid.
- Delta: endpoint returns HTTP 200 with valid continuation URLs; `@odata.deltaLink` was not reached inside the 3-page spike cap, so production must follow continuation until the delta link is committed.
- Permission confirmed by test: delegated `https://graph.microsoft.com/Sites.Read.All` plus `offline_access`. Admin must still confirm this is the minimum for the lists actually used.
- First-party client IDs: `AADSTS65002` — preauthorization required, not an MFA/CA signal.

## References

- <https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth-ropc>
- <https://learn.microsoft.com/en-us/azure/active-directory/develop/scenario-desktop-acquire-token-username-password>
- <https://learn.microsoft.com/en-us/graph/permissions-overview>

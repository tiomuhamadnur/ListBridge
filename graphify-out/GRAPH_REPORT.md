# Graph Report - ListBridge  (2026-12-23)

## Corpus Check
- 103 files · ~60,499 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 1444 nodes · 3753 edges · 119 communities (56 shown, 63 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 131 edges (avg confidence: 0.8)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `d15f609c`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- test_graph_spike.py
- EncryptionKey
- AppState
- devDependencies
- connections/mod.rs
- security/mod.rs
- client.rs
- Schema.tsx
- phase3_auth_integration.rs
- users.rs
- Config
- rbac.rs
- compilerOptions
- ListBridge Blueprint
- SchemaError
- graph_spike.py
- ropc.rs
- sync.rs
- sessions.rs
- phase8_incremental_sync_integration.rs
- dependencies
- ADR 0001 — Microsoft 365 authentication provider
- get_setting
- opencode.json
- Phase 2 plan — Database internal and configuration
- ADR decision: ROPC optional and tenant-specific for pilot
- api.ts
- frontend/index.html
- Phase 2 acceptance criteria
- Versioned SQLx migrations in backend/migrations
- No plaintext secrets, Argon2id, SecretString, and explicit bootstrap
- Phase 0 hard gate for auth viability
- ADR Test Connection error classification requirement
- Graph resolution results and unconfirmed delta link
- ROPC + Graph spike harness and 28 offline tests
- Phase 0 passed for Microsoft 365 test tenant
- Phase 0 remaining risks and column metadata properties
- Sanitized evidence and AADSTS65002 detection
- Phase 1 completed
- Production Compose still HTTP-only with hardening deferred
- Dev Compose, health endpoints, pinned images, and non-root runtime
- Internal tables from BLUEPRINT §6
- Allow/deny permission matrix integration test
- Phase 3 goal and scope
- AuthN + AuthZ middleware using permission codes
- Secure session tables, cookies, and auth endpoints
- scripts
- record
- package.json
- telemetry/mod.rs
- eslint-plugin-react-hooks
- queue.rs
- @tailwindcss/vite
- @types/react
- typescript-eslint
- @vitejs/plugin-react
- vitest
- access_control_allow_origin
- aead
- alloworigin
- content_type
- cookie
- corslayer
- delete
- digest
- error
- exposesecret
- fromref
- headername
- headervalue
- keyinit
- method
- nonce
- origin
- osrng
- passwordhasher
- passwordverifier
- patch
- path
- phase6_schema_integration.rs
- post
- put
- ref:stylesheet:frontend/src/styles/index.css
- servedir
- servefile
- set_cookie
- sha256
- to_bytes
- scheduler.rs
- usePreferences
- SyncError
- phase7_full_sync_integration.rs
- graph/mod.rs
- .fmt
- AuthError
- phase9_scheduler_queue_integration.rs
- Any
- append_with_actor_type
- FlowTests
- RedactionTests
- ClassificationTests
- sync/mod.rs
- PreferencesProvider.tsx
- tailwindcss
- AuthProvider.tsx
- AddListWizard.tsx
- health.ts
- data/mod.rs
- phase5_graph_integration.rs
- health/mod.rs
- ConnectionDetail.tsx
- ConnectionData.tsx
- phase4_security_integration.rs
- Sync
- json

## God Nodes (most connected - your core abstractions)
1. `AppState` - 56 edges
2. `SyncError` - 52 edges
3. `AuthUser` - 47 edges
4. `require_permission()` - 35 edges
5. `AuthError` - 34 edges
6. `SchemaError` - 31 edges
7. `apiRequest()` - 31 edges
8. `usePreferences()` - 27 edges
9. `build_plan()` - 25 edges
10. `useAuth()` - 25 edges

## Surprising Connections (you probably didn't know these)
- `ListBridge Security Review Skill` --implements--> `Security and Credential Encryption Model`  [INFERRED]
  .opencode/skills/listbridge-security-review/SKILL.md → BLUEPRINT.md
- `ListBridge README` --references--> `ListBridge Product`  [INFERRED]
  README.md → BLUEPRINT.md
- `ListBridge Reviewer Agent` --references--> `ListBridge Blueprint`  [INFERRED]
  .opencode/agents/listbridge-reviewer.md → BLUEPRINT.md
- `Phase 0 Evidence Template` --references--> `ROPC Auth Risk and Provider Gate`  [INFERRED]
  spikes/phase-0/EVIDENCE_TEMPLATE.md → BLUEPRINT.md
- `Phase 0 Spike Harness` --references--> `ROPC Auth Risk and Provider Gate`  [INFERRED]
  spikes/phase-0/README.md → BLUEPRINT.md

## Import Cycles
- 2-file cycle: `backend/src/schema/manager.rs -> backend/src/schema/mod.rs -> backend/src/schema/manager.rs`
- 2-file cycle: `backend/src/graph/mod.rs -> backend/src/graph/ropc.rs -> backend/src/graph/mod.rs`
- 3-file cycle: `backend/src/schema/identifier.rs -> backend/src/schema/mod.rs -> backend/src/schema/manager.rs -> backend/src/schema/identifier.rs`
- 3-file cycle: `backend/src/schema/manager.rs -> backend/src/schema/types.rs -> backend/src/schema/mod.rs -> backend/src/schema/manager.rs`

## Hyperedges (group relationships)
- **Phase 0 authentication feasibility gate** — adr_phase0_hard_gate, p0s_passed [EXTRACTED 1.00]
- **Phase 2 internal data foundation** — p2p_migrations, p2s_migrations, p2p_secrets_bootstrap, p2s_config_bootstrap [EXTRACTED 1.00]
- **ROPC optional pilot decision** — adr_ropc_decision, adr_tenant_owned_public_client, p0s_sanitized_evidence [EXTRACTED 1.00]
- **ListBridge Agent Workflow Guardrails** — _opencode_skills_listbridge_workflow_skill_listbridge_workflow_skill, _opencode_skills_listbridge_docker_verification_skill_listbridge_docker_verification_skill, _opencode_skills_listbridge_security_review_skill_listbridge_security_review_skill, _opencode_agents_listbridge_implementer_listbridge_implementer_agent, _opencode_agents_listbridge_reviewer_listbridge_reviewer_agent [INFERRED 0.85]

## Communities (119 total, 63 thin omitted)

### Community 0 - "test_graph_spike.py"
Cohesion: 0.14
Nodes (8): contextlib, io, os, pathlib, UrlTests, tempfile, unittest, unittest_mock

### Community 1 - "EncryptionKey"
Cohesion: 0.16
Nodes (22): Aes256Gcm, decode_hex(), decode_key(), decrypt_credential(), encrypt_credential(), encrypted_credential_debug_has_no_plaintext(), EncryptedCredential, EncryptionKey (+14 more)

### Community 2 - "AppState"
Cohesion: 0.08
Nodes (82): assign_role(), AssignRoleRequest, bad_request(), conflict(), create_role(), create_user(), CreateRoleRequest, CreateUserRequest (+74 more)

### Community 3 - "devDependencies"
Cohesion: 0.13
Nodes (15): eslint, @eslint/js, devDependencies, eslint, @eslint/js, globals, prettier, @types/react-dom (+7 more)

### Community 4 - "connections/mod.rs"
Cohesion: 0.15
Nodes (37): require_csrf(), bad_request(), build_stored_credential(), build_stored_credential_rejects_partial_credentials(), create_connection(), CreateConnectionRequest, delete_connection(), error() (+29 more)

### Community 5 - "security/mod.rs"
Cohesion: 0.09
Nodes (27): argon2, AsRef, BootstrapResult, PgConnection, Result, SecretString, String, Uuid (+19 more)

### Community 6 - "client.rs"
Cohesion: 0.12
Nodes (24): ColumnResponse, ColumnsResponse, encode_path_segment(), GraphClient, GraphErrorBody, GraphErrorEnvelope, ItemResponse, ItemsResponse (+16 more)

### Community 7 - "Schema.tsx"
Cohesion: 0.17
Nodes (17): ALLOWED_TARGET_TYPES, buildPlanRequest(), ColumnDraft, ColumnOverride, ColumnPlan, ConnectionSummary, DdlStep, fetchConnections() (+9 more)

### Community 8 - "phase3_auth_integration.rs"
Cohesion: 0.27
Nodes (16): arc, body_json(), login(), request(), Option, PgPool, Response, Router (+8 more)

### Community 9 - "users.rs"
Cohesion: 0.13
Nodes (41): ConnectionSummary, create(), create_with_credential(), CredentialRow, get(), list(), load_credential(), NewConnection (+33 more)

### Community 10 - "Config"
Cohesion: 0.13
Nodes (28): acquire, Config, debug_output_redacts_database_url(), parse_addr(), parses_valid_address(), Option, PathBuf, Result (+20 more)

### Community 11 - "rbac.rs"
Cohesion: 0.29
Nodes (22): ensure_system_rbac(), find_role_by_id(), insert_role(), list_permissions(), list_roles(), permission_count(), PermissionRecord, replace_role_permissions() (+14 more)

### Community 12 - "compilerOptions"
Cohesion: 0.08
Nodes (24): compilerOptions, isolatedModules, jsx, lib, module, moduleDetection, moduleResolution, noEmit (+16 more)

### Community 13 - "ListBridge Blueprint"
Cohesion: 0.27
Nodes (16): ListBridge Implementer Agent, ListBridge Reviewer Agent, Docker-Only Verification Policy, ListBridge Docker Verification Skill, ListBridge Security Review Skill, Graphify-First Navigation, ListBridge Workflow Skill, ListBridge Blueprint (+8 more)

### Community 14 - "SchemaError"
Cohesion: 0.06
Nodes (82): GraphColumn, identifier_rules(), IdentifierRules, is_internal_table(), is_reserved(), is_system_column(), is_valid_identifier(), normalize_column_name() (+74 more)

### Community 15 - "graph_spike.py"
Cohesion: 0.15
Nodes (19): argparse, datetime, Exception, hashlib, re, assert_no_secrets(), finalize_evidence(), load_config() (+11 more)

### Community 16 - "ropc.rs"
Cohesion: 0.12
Nodes (16): classify_aadsts_error(), classify_reqwest_error(), redact_description(), redaction_truncates(), RopcAuthProvider, RopcConfig, Client, Error (+8 more)

### Community 17 - "sync.rs"
Cohesion: 0.30
Nodes (15): enqueue_job(), ensure_state(), get_state(), job_count(), DateTime, Error, Option, PgConnection (+7 more)

### Community 18 - "sessions.rs"
Cohesion: 0.29
Nodes (16): create_session(), find_active_by_token(), hash_token(), revoke(), revoke_by_token(), DateTime, Error, Option (+8 more)

### Community 19 - "phase8_incremental_sync_integration.rs"
Cohesion: 0.15
Nodes (39): body_bytes(), body_json(), body_json_status(), column(), cursor(), delta_supported(), fixture_delta_commits_tombstones_and_recovers_invalid_cursor(), fixture_delta_unsupported_falls_back_to_reconciliation() (+31 more)

### Community 20 - "dependencies"
Cohesion: 0.22
Nodes (9): dependencies, react, react-dom, react-router-dom, @tanstack/react-query, react, react-dom, react-router-dom (+1 more)

### Community 21 - "ADR 0001 — Microsoft 365 authentication provider"
Cohesion: 0.40
Nodes (5): ADR 0001 — Microsoft 365 authentication provider, Microsoft Graph permission model (ADR reference), Microsoft ROPC flow warning (ADR reference), Microsoft username/password deprecated (ADR reference), Phase 0 summary

### Community 22 - "get_setting"
Cohesion: 0.46
Nodes (7): get_setting(), Error, Option, PgConnection, Result, Value, set_setting()

### Community 23 - "opencode.json"
Cohesion: 0.29
Nodes (6): instructions, $schema, skills, paths, AGENTS.md, .opencode/skills

### Community 24 - "Phase 2 plan — Database internal and configuration"
Cohesion: 0.40
Nodes (5): Phase 1 summary, Phase 2 plan — Database internal and configuration, Phase 2 summary, Phase 2 environment blockers and next step Phase 3, Phase 3 plan — Application authentication, session, and RBAC

### Community 25 - "ADR decision: ROPC optional and tenant-specific for pilot"
Cohesion: 0.50
Nodes (4): OAuth Authorization Code + PKCE and app-only client credentials alternatives, AuthProvider interface decision, ADR decision: ROPC optional and tenant-specific for pilot, Tenant-owned public client requirement

### Community 26 - "api.ts"
Cohesion: 0.10
Nodes (36): ApiErrorBody, apiRequest(), assignRole(), buildConnectionDataPath(), ConnectionDataPage, ConnectionSummary, CreateConnectionInput, createRole() (+28 more)

### Community 48 - "scripts"
Cohesion: 0.25
Nodes (8): scripts, build, dev, format, format:check, lint, test, typecheck

### Community 49 - "record"
Cohesion: 0.43
Nodes (6): recent_failures(), record(), Error, Option, PgConnection, Result

### Community 50 - "package.json"
Cohesion: 0.40
Nodes (4): name, private, type, version

### Community 53 - "queue.rs"
Cohesion: 0.11
Nodes (35): connect(), migrate(), Error, PgPool, Result, SecretString, claim_next_job(), complete_job() (+27 more)

### Community 83 - "phase6_schema_integration.rs"
Cohesion: 0.20
Nodes (26): body_bytes(), body_json(), column(), column_data_type(), create_connection(), fixture_schema_apply_add_rename_and_drop_with_validated_metadata(), fixture_schema_rejects_unmapped_columns_and_unvalidated_metadata(), login() (+18 more)

### Community 92 - "scheduler.rs"
Cohesion: 0.16
Nodes (35): dispatch_due_schedules(), DispatchOutcome, ensure_schedule(), get_maintenance(), get_schedule(), get_schedule_conn(), get_schedule_handler(), maintenance_state() (+27 more)

### Community 93 - "usePreferences"
Cohesion: 0.21
Nodes (15): App(), useAuth(), Layout(), usePreferences(), RequireAuth(), DeleteConnectionDialog(), PreferenceControls(), fetchLive() (+7 more)

### Community 94 - "SyncError"
Cohesion: 0.08
Nodes (82): GraphConnector, GraphListItem, Value, MetadataContext, Vec, all_column_names(), apply_batch(), bounded_options_clamp_to_safe_limits() (+74 more)

### Community 95 - "phase7_full_sync_integration.rs"
Cohesion: 0.18
Nodes (29): body_bytes(), body_json(), body_json_status(), column(), fixture_full_sync_batch_failure_marks_run_failed_without_false_success(), fixture_full_sync_paginates_upserts_idempotently_and_logs_progress(), item(), login() (+21 more)

### Community 96 - "graph/mod.rs"
Cohesion: 0.11
Nodes (19): AccessToken, actionable_block_flags(), AuthErrorKind, classify_graph_status(), GraphList, GraphSite, PagedResult, DateTime (+11 more)

### Community 98 - "AuthError"
Cohesion: 0.24
Nodes (12): delta_sync_collects_pages_and_replays_without_duplicates(), GraphClient<P>, pagination_collects_all_items_without_duplicates(), parse_sharepoint_site_path(), rejects_graph_url_host_mismatch(), rejects_graph_url_userinfo_and_http(), Result, Self (+4 more)

### Community 99 - "phase9_scheduler_queue_integration.rs"
Cohesion: 0.20
Nodes (32): body_bytes(), body_json(), body_json_status(), column(), connection_job_ids(), fixture_dynamic_interval_and_overlap_scheduling(), fixture_expired_lease_recovers_and_retry_backoff(), fixture_maintenance_stops_dispatch_and_manual_sync() (+24 more)

### Community 100 - "Any"
Cohesion: 0.34
Nodes (14): Any, acquire_token_ropc(), classify_auth_error(), classify_graph_error(), collect_columns(), collect_items(), collect_lists(), fingerprint() (+6 more)

### Community 101 - "append_with_actor_type"
Cohesion: 0.56
Nodes (9): append(), append_system(), append_with_actor_type(), Error, Option, PgConnection, Result, Uuid (+1 more)

### Community 105 - "sync/mod.rs"
Cohesion: 0.14
Nodes (39): get_sync_run(), get_sync_state(), list_sync_jobs(), list_sync_runs(), load_run_errors(), maintenance_blocked(), parse_options(), prepare_context_client() (+31 more)

### Community 106 - "PreferencesProvider.tsx"
Cohesion: 0.27
Nodes (12): loadPreferences(), PreferencesContext, PreferencesContextValue, PreferencesProvider(), StoredPreferences, dictionaries, en, id (+4 more)

### Community 108 - "AuthProvider.tsx"
Cohesion: 0.38
Nodes (9): AuthContext, AuthContextValue, AuthProvider(), LoginVariables, fetchMe(), loginRequest(), logoutRequest(), MeResponse (+1 more)

### Community 109 - "AddListWizard.tsx"
Cohesion: 0.21
Nodes (9): AddListWizard(), entityLabel(), Step, ConnectionPreviewResult, ConnectionTestResult, createConnection(), previewConnectionSample(), ParsedSharePointListUrl (+1 more)

### Community 111 - "data/mod.rs"
Cohesion: 0.16
Nodes (32): build_where(), builds_parameterized_search_and_filters(), cast_for(), column(), DataColumn, DataFilter, DataPage, DataQuery (+24 more)

### Community 112 - "phase5_graph_integration.rs"
Cohesion: 0.18
Nodes (25): AtomicBool, AtomicUsize, body_bytes(), body_json(), create_connection_and_saved_preview_keep_password_encrypted_and_use_env_defaults(), fixture_test_connection_preview_and_pagination_prove_auth_list_and_no_duplicates(), login(), mfa_and_conditional_access_errors_are_reported_as_blocked() (+17 more)

### Community 113 - "health/mod.rs"
Cohesion: 0.16
Nodes (20): api_not_found(), live_endpoint_returns_ok(), ready(), routes(), routes_with_graph_base(), Arc, AuthState, IntoResponse (+12 more)

### Community 114 - "ConnectionDetail.tsx"
Cohesion: 0.21
Nodes (12): ApiError, fetchSavedPreview(), fetchSchedule(), fetchSyncJobs(), fetchSyncRuns(), fetchSyncState(), runSync(), SyncMode (+4 more)

### Community 115 - "ConnectionData.tsx"
Cohesion: 0.22
Nodes (10): ConnectionDataColumn, ConnectionDataFilter, ConnectionDataParams, fetchConnectionData(), fetchConnections(), ConnectionData(), FilterRow, operatorsFor() (+2 more)

### Community 116 - "phase4_security_integration.rs"
Cohesion: 0.35
Nodes (9): cors_allows_only_configured_origin(), credentials_are_encrypted_at_rest_and_decryptable(), preflight(), Arc, PgPool, Response, Router, setup() (+1 more)

### Community 117 - "Sync"
Cohesion: 0.50
Nodes (4): AuthProvider, Debug, Send, Sync

## Knowledge Gaps
- **101 isolated node(s):** `name`, `private`, `version`, `type`, `dev` (+96 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **63 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppState` connect `AppState` to `EncryptionKey`, `phase9_scheduler_queue_integration.rs`, `connections/mod.rs`, `sync/mod.rs`, `SchemaError`, `data/mod.rs`, `queue.rs`, `scheduler.rs`?**
  _High betweenness centrality (0.117) - this node is a cross-community bridge._
- **Why does `EncryptionKey` connect `EncryptionKey` to `AppState`, `security/mod.rs`, `health/mod.rs`, `phase4_security_integration.rs`, `queue.rs`?**
  _High betweenness centrality (0.033) - this node is a cross-community bridge._
- **Why does `SyncError` connect `SyncError` to `scheduler.rs`, `queue.rs`, `SchemaError`?**
  _High betweenness centrality (0.031) - this node is a cross-community bridge._
- **Are the 27 inferred relationships involving `require_permission()` (e.g. with `get_role_permissions()` and `get_user_roles()`) actually correct?**
  _`require_permission()` has 27 INFERRED edges - model-reasoned connections that need verification._
- **What connects `name`, `private`, `version` to the rest of the system?**
  _101 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `test_graph_spike.py` be split into smaller, more focused modules?**
  _Cohesion score 0.14285714285714285 - nodes in this community are weakly interconnected._
- **Should `AppState` be split into smaller, more focused modules?**
  _Cohesion score 0.07675070028011205 - nodes in this community are weakly interconnected._
# Graph Report - ListBridge  (2026-12-22)

## Corpus Check
- 96 files · ~55,353 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 1380 nodes · 3558 edges · 111 communities (49 shown, 62 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 121 edges (avg confidence: 0.8)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `2c7b217b`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- test_graph_spike.py
- health/mod.rs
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
- connections.rs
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
- App.tsx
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
- .new
- PreferencesProvider.tsx
- tailwindcss
- AuthProvider.tsx
- Connections.tsx
- health.ts

## God Nodes (most connected - your core abstractions)
1. `AppState` - 53 edges
2. `SyncError` - 52 edges
3. `AuthUser` - 45 edges
4. `AuthError` - 34 edges
5. `require_permission()` - 33 edges
6. `SchemaError` - 31 edges
7. `apiRequest()` - 29 edges
8. `build_plan()` - 25 edges
9. `reconcile_core()` - 23 edges
10. `run_incremental()` - 21 edges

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
- 3-file cycle: `backend/src/schema/manager.rs -> backend/src/schema/types.rs -> backend/src/schema/mod.rs -> backend/src/schema/manager.rs`
- 3-file cycle: `backend/src/schema/identifier.rs -> backend/src/schema/mod.rs -> backend/src/schema/manager.rs -> backend/src/schema/identifier.rs`

## Hyperedges (group relationships)
- **Phase 0 authentication feasibility gate** — adr_phase0_hard_gate, p0s_passed [EXTRACTED 1.00]
- **Phase 2 internal data foundation** — p2p_migrations, p2s_migrations, p2p_secrets_bootstrap, p2s_config_bootstrap [EXTRACTED 1.00]
- **ROPC optional pilot decision** — adr_ropc_decision, adr_tenant_owned_public_client, p0s_sanitized_evidence [EXTRACTED 1.00]
- **ListBridge Agent Workflow Guardrails** — _opencode_skills_listbridge_workflow_skill_listbridge_workflow_skill, _opencode_skills_listbridge_docker_verification_skill_listbridge_docker_verification_skill, _opencode_skills_listbridge_security_review_skill_listbridge_security_review_skill, _opencode_agents_listbridge_implementer_listbridge_implementer_agent, _opencode_agents_listbridge_reviewer_listbridge_reviewer_agent [INFERRED 0.85]

## Communities (111 total, 62 thin omitted)

### Community 0 - "test_graph_spike.py"
Cohesion: 0.14
Nodes (8): contextlib, io, os, pathlib, UrlTests, tempfile, unittest, unittest_mock

### Community 1 - "health/mod.rs"
Cohesion: 0.07
Nodes (48): Aes256Gcm, connect(), migrate(), Error, PgPool, Result, SecretString, api_not_found() (+40 more)

### Community 2 - "AppState"
Cohesion: 0.05
Nodes (123): assign_role(), AssignRoleRequest, bad_request(), conflict(), create_role(), create_user(), CreateRoleRequest, CreateUserRequest (+115 more)

### Community 3 - "devDependencies"
Cohesion: 0.13
Nodes (15): eslint, @eslint/js, devDependencies, eslint, @eslint/js, globals, prettier, @types/react-dom (+7 more)

### Community 4 - "connections/mod.rs"
Cohesion: 0.14
Nodes (35): bad_request(), build_stored_credential(), build_stored_credential_rejects_partial_credentials(), create_connection(), CreateConnectionRequest, error(), graph_client_for_connection(), graph_defaults() (+27 more)

### Community 5 - "security/mod.rs"
Cohesion: 0.09
Nodes (27): argon2, AsRef, BootstrapResult, PgConnection, Result, SecretString, String, Uuid (+19 more)

### Community 6 - "client.rs"
Cohesion: 0.14
Nodes (23): ColumnResponse, ColumnsResponse, encode_path_segment(), GraphClient, GraphErrorBody, GraphErrorEnvelope, ItemResponse, ItemsResponse (+15 more)

### Community 7 - "Schema.tsx"
Cohesion: 0.17
Nodes (17): ALLOWED_TARGET_TYPES, buildPlanRequest(), ColumnDraft, ColumnOverride, ColumnPlan, ConnectionSummary, DdlStep, fetchConnections() (+9 more)

### Community 8 - "phase3_auth_integration.rs"
Cohesion: 0.27
Nodes (16): arc, body_json(), login(), request(), Option, PgPool, Response, Router (+8 more)

### Community 9 - "users.rs"
Cohesion: 0.28
Nodes (21): assign_role(), count_active_superadmins(), find_auth_by_email(), find_by_id(), find_user_by_email(), insert_user(), list_users(), remove_role() (+13 more)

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

### Community 17 - "connections.rs"
Cohesion: 0.13
Nodes (35): ConnectionSummary, create(), create_with_credential(), CredentialRow, get(), list(), load_credential(), NewConnection (+27 more)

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
Cohesion: 0.09
Nodes (41): ApiErrorBody, apiRequest(), assignRole(), ConnectionSummary, CreateConnectionInput, createRole(), createUser(), fetchPermissions() (+33 more)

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
Cohesion: 0.17
Nodes (26): claim_next_job(), complete_job(), execute_job(), fail_job(), JobOutcome, map_response(), prepare_error(), process_job() (+18 more)

### Community 83 - "phase6_schema_integration.rs"
Cohesion: 0.06
Nodes (69): AtomicBool, AtomicUsize, AuthProvider, Debug, cors_allows_only_configured_origin(), credentials_are_encrypted_at_rest_and_decryptable(), preflight(), Arc (+61 more)

### Community 92 - "scheduler.rs"
Cohesion: 0.16
Nodes (35): dispatch_due_schedules(), DispatchOutcome, ensure_schedule(), get_maintenance(), get_schedule(), get_schedule_conn(), get_schedule_handler(), maintenance_state() (+27 more)

### Community 93 - "App.tsx"
Cohesion: 0.24
Nodes (15): App(), useAuth(), Layout(), usePreferences(), RequireAuth(), PreferenceControls(), fetchConnections(), fetchLive() (+7 more)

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
Cohesion: 0.35
Nodes (6): GraphClient<P>, Result, T, AuthError, Error, Display

### Community 99 - "phase9_scheduler_queue_integration.rs"
Cohesion: 0.20
Nodes (32): body_bytes(), body_json(), body_json_status(), column(), connection_job_ids(), fixture_dynamic_interval_and_overlap_scheduling(), fixture_expired_lease_recovers_and_retry_backoff(), fixture_maintenance_stops_dispatch_and_manual_sync() (+24 more)

### Community 100 - "Any"
Cohesion: 0.34
Nodes (14): Any, acquire_token_ropc(), classify_auth_error(), classify_graph_error(), collect_columns(), collect_items(), collect_lists(), fingerprint() (+6 more)

### Community 101 - "append_with_actor_type"
Cohesion: 0.56
Nodes (9): append(), append_system(), append_with_actor_type(), Error, Option, PgConnection, Result, Uuid (+1 more)

### Community 105 - ".new"
Cohesion: 0.44
Nodes (6): delta_sync_collects_pages_and_replays_without_duplicates(), pagination_collects_all_items_without_duplicates(), rejects_graph_url_host_mismatch(), rejects_graph_url_userinfo_and_http(), Self, P

### Community 106 - "PreferencesProvider.tsx"
Cohesion: 0.27
Nodes (12): loadPreferences(), PreferencesContext, PreferencesContextValue, PreferencesProvider(), StoredPreferences, dictionaries, en, id (+4 more)

### Community 108 - "AuthProvider.tsx"
Cohesion: 0.38
Nodes (9): AuthContext, AuthContextValue, AuthProvider(), LoginVariables, fetchMe(), loginRequest(), logoutRequest(), MeResponse (+1 more)

### Community 109 - "Connections.tsx"
Cohesion: 0.25
Nodes (6): ConnectionPreviewResult, ConnectionTestResult, createConnection(), previewConnectionSample(), RopcInput, entityLabel()

## Knowledge Gaps
- **95 isolated node(s):** `name`, `private`, `version`, `type`, `dev` (+90 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **62 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppState` connect `AppState` to `health/mod.rs`, `phase9_scheduler_queue_integration.rs`, `connections/mod.rs`, `SchemaError`, `queue.rs`, `scheduler.rs`?**
  _High betweenness centrality (0.100) - this node is a cross-community bridge._
- **Why does `SyncError` connect `SyncError` to `scheduler.rs`, `queue.rs`, `SchemaError`?**
  _High betweenness centrality (0.046) - this node is a cross-community bridge._
- **Why does `EncryptedCredential` connect `health/mod.rs` to `connections.rs`, `connections/mod.rs`, `SyncError`?**
  _High betweenness centrality (0.042) - this node is a cross-community bridge._
- **Are the 25 inferred relationships involving `require_permission()` (e.g. with `get_role_permissions()` and `get_user_roles()`) actually correct?**
  _`require_permission()` has 25 INFERRED edges - model-reasoned connections that need verification._
- **What connects `name`, `private`, `version` to the rest of the system?**
  _95 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `test_graph_spike.py` be split into smaller, more focused modules?**
  _Cohesion score 0.14285714285714285 - nodes in this community are weakly interconnected._
- **Should `health/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07017543859649122 - nodes in this community are weakly interconnected._
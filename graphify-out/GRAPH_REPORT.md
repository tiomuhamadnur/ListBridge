# Graph Report - ListBridge  (2026-12-23)

## Corpus Check
- 124 files · ~86,925 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 1820 nodes · 4943 edges · 121 communities (63 shown, 58 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 167 edges (avg confidence: 0.8)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `239132e9`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- test_graph_spike.py
- EncryptionKey
- AppState
- devDependencies
- sync/mod.rs
- security/mod.rs
- client.rs
- AddListWizard.tsx
- notifications/mod.rs
- users.rs
- config/mod.rs
- audit/mod.rs
- compilerOptions
- ListBridge Blueprint
- manager.rs
- graph_spike.py
- ropc.rs
- audit.rs
- sync.rs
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
- AccessToken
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
- backup/mod.rs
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
- phase11_notifications_housekeeping_integration.rs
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
- AuthError
- Settings.tsx
- .new
- phase9_scheduler_queue_integration.rs
- Any
- phase3_auth_integration.rs
- FlowTests
- RedactionTests
- ClassificationTests
- json
- PreferencesProvider.tsx
- tailwindcss
- useAuth
- RetentionSettings.tsx
- health.ts
- data/mod.rs
- phase5_graph_integration.rs
- eslint-plugin-react-hooks
- phase4_security_integration.rs
- release/mod.rs
- NotificationChannels.tsx
- housekeeping/mod.rs
- phase13_audit_logs_integration.rs
- Logs.tsx
- AuthProvider.tsx

## God Nodes (most connected - your core abstractions)
1. `AppState` - 77 edges
2. `AuthUser` - 62 edges
3. `SyncError` - 53 edges
4. `require_permission()` - 48 edges
5. `apiRequest()` - 47 edges
6. `usePreferences()` - 45 edges
7. `useAuth()` - 35 edges
8. `AuthError` - 34 edges
9. `SchemaError` - 31 edges
10. `require_csrf()` - 26 edges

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

## Communities (121 total, 58 thin omitted)

### Community 0 - "test_graph_spike.py"
Cohesion: 0.14
Nodes (8): contextlib, io, os, pathlib, UrlTests, tempfile, unittest, unittest_mock

### Community 1 - "EncryptionKey"
Cohesion: 0.06
Nodes (68): Aes256Gcm, connect(), migrate(), Error, PgPool, Result, SecretString, api_not_found() (+60 more)

### Community 2 - "AppState"
Cohesion: 0.05
Nodes (125): assign_role(), AssignRoleRequest, bad_request(), conflict(), create_role(), create_user(), CreateRoleRequest, CreateUserRequest (+117 more)

### Community 3 - "devDependencies"
Cohesion: 0.13
Nodes (15): eslint, @eslint/js, devDependencies, eslint, @eslint/js, globals, prettier, @types/react-dom (+7 more)

### Community 4 - "sync/mod.rs"
Cohesion: 0.14
Nodes (40): connection_exists(), get_sync_run(), get_sync_state(), list_sync_jobs(), list_sync_runs(), load_run_errors(), maintenance_blocked(), parse_options() (+32 more)

### Community 5 - "security/mod.rs"
Cohesion: 0.09
Nodes (26): argon2, AsRef, BootstrapResult, PgConnection, Result, SecretString, String, Uuid (+18 more)

### Community 6 - "client.rs"
Cohesion: 0.15
Nodes (23): ColumnResponse, ColumnsResponse, encode_path_segment(), graph_message_truncation_is_utf8_safe(), GraphClient, GraphErrorBody, GraphErrorEnvelope, ItemResponse (+15 more)

### Community 7 - "AddListWizard.tsx"
Cohesion: 0.09
Nodes (33): AddListWizard(), entityLabel(), sampleValue(), Step, suggestedTargetTable(), ColumnMappingEditor(), displayRaw(), ConnectionPreviewResult (+25 more)

### Community 8 - "notifications/mod.rs"
Cohesion: 0.10
Nodes (64): ChannelRow, ChannelSummary, claim_next(), config_summary(), create_channel(), CreateChannelInput, decrypt_config(), default_tls() (+56 more)

### Community 9 - "users.rs"
Cohesion: 0.28
Nodes (21): assign_role(), count_active_superadmins(), find_auth_by_email(), find_by_id(), find_user_by_email(), insert_user(), list_users(), remove_role() (+13 more)

### Community 10 - "config/mod.rs"
Cohesion: 0.12
Nodes (32): acquire, Config, debug_output_redacts_database_url(), parse_addr(), parses_valid_address(), resolved_timezone(), Option, PathBuf (+24 more)

### Community 11 - "audit/mod.rs"
Cohesion: 0.18
Nodes (22): error(), get_log_detail(), list_logs(), LogQuery, LogRow, non_empty(), parse_cursor(), parse_datetime() (+14 more)

### Community 12 - "compilerOptions"
Cohesion: 0.08
Nodes (24): compilerOptions, isolatedModules, jsx, lib, module, moduleDetection, moduleResolution, noEmit (+16 more)

### Community 13 - "ListBridge Blueprint"
Cohesion: 0.27
Nodes (16): ListBridge Implementer Agent, ListBridge Reviewer Agent, Docker-Only Verification Policy, ListBridge Docker Verification Skill, ListBridge Security Review Skill, Graphify-First Navigation, ListBridge Workflow Skill, ListBridge Blueprint (+8 more)

### Community 14 - "manager.rs"
Cohesion: 0.06
Nodes (83): GraphColumn, identifier_rules(), IdentifierRules, is_internal_table(), is_reserved(), is_system_column(), is_valid_identifier(), normalize_column_name() (+75 more)

### Community 15 - "graph_spike.py"
Cohesion: 0.15
Nodes (19): argparse, datetime, Exception, hashlib, re, assert_no_secrets(), finalize_evidence(), load_config() (+11 more)

### Community 16 - "ropc.rs"
Cohesion: 0.12
Nodes (17): classify_aadsts_error(), classify_reqwest_error(), redact_description(), redaction_truncates(), redaction_truncates_multibyte_text_safely(), RopcAuthProvider, RopcConfig, Client (+9 more)

### Community 17 - "audit.rs"
Cohesion: 0.60
Nodes (10): append(), append_anonymous(), append_system(), append_with_actor_type(), Error, Option, PgConnection, Result (+2 more)

### Community 18 - "sync.rs"
Cohesion: 0.14
Nodes (32): create_session(), find_active_by_token(), hash_token(), revoke(), revoke_by_token(), DateTime, Error, Option (+24 more)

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
Cohesion: 0.07
Nodes (55): ApiErrorBody, apiRequest(), assignRole(), buildConnectionDataPath(), ConnectionDataPage, ConnectionSummary, createBackup(), CreateConnectionInput (+47 more)

### Community 48 - "scripts"
Cohesion: 0.25
Nodes (8): scripts, build, dev, format, format:check, lint, test, typecheck

### Community 49 - "record"
Cohesion: 0.46
Nodes (7): recent_failures(), recent_failures_by_ip(), record(), Error, Option, PgConnection, Result

### Community 50 - "package.json"
Cohesion: 0.40
Nodes (4): name, private, type, version

### Community 51 - "telemetry/mod.rs"
Cohesion: 0.10
Nodes (25): CapturedLog, CaptureLayer, FieldVisitor, is_sensitive_key(), DateTime, Debug, Error, Map (+17 more)

### Community 52 - "AccessToken"
Cohesion: 0.20
Nodes (8): StaticProvider, AccessToken, actionable_block_flags(), DateTime, Default, Utc, token_cache_returns_only_valid_token(), TokenCache

### Community 53 - "queue.rs"
Cohesion: 0.10
Nodes (50): ensure_system_rbac(), find_role_by_id(), insert_role(), list_permissions(), list_roles(), permission_count(), PermissionRecord, replace_role_permissions() (+42 more)

### Community 68 - "backup/mod.rs"
Cohesion: 0.11
Nodes (44): AxumPath, audit_backup(), backup_dir(), BackupError, BackupRow, BackupSummary, cleanup_stale_backups(), create_backup() (+36 more)

### Community 83 - "phase6_schema_integration.rs"
Cohesion: 0.20
Nodes (26): body_bytes(), body_json(), column(), column_data_type(), create_connection(), fixture_schema_apply_add_rename_and_drop_with_validated_metadata(), fixture_schema_rejects_unmapped_columns_and_unvalidated_metadata(), login() (+18 more)

### Community 84 - "phase11_notifications_housekeeping_integration.rs"
Cohesion: 0.15
Nodes (25): body_bytes(), body_json(), login(), notifications_retry_dedupe_and_housekeeping_preserve_sync_data(), request(), Arc, AtomicUsize, Bytes (+17 more)

### Community 92 - "scheduler.rs"
Cohesion: 0.16
Nodes (35): dispatch_due_schedules(), DispatchOutcome, ensure_schedule(), get_maintenance(), get_schedule(), get_schedule_conn(), get_schedule_handler(), maintenance_state() (+27 more)

### Community 93 - "usePreferences"
Cohesion: 0.14
Nodes (23): Layout(), NavigationItem, usePreferences(), ToastContext, ToastContextValue, ToastItem, ToastKind, ToastProvider() (+15 more)

### Community 94 - "SyncError"
Cohesion: 0.07
Nodes (92): AuthProvider, GraphConnector, GraphListItem, Debug, Value, MetadataContext, Vec, all_column_names() (+84 more)

### Community 95 - "phase7_full_sync_integration.rs"
Cohesion: 0.18
Nodes (29): body_bytes(), body_json(), body_json_status(), column(), fixture_full_sync_batch_failure_marks_run_failed_without_false_success(), fixture_full_sync_paginates_upserts_idempotently_and_logs_progress(), item(), login() (+21 more)

### Community 96 - "AuthError"
Cohesion: 0.13
Nodes (17): AuthError, AuthErrorKind, classify_graph_status(), GraphList, GraphSite, PagedResult, Error, Formatter (+9 more)

### Community 97 - "Settings.tsx"
Cohesion: 0.36
Nodes (8): fetchLive(), fetchMaintenance(), fetchReady(), fetchVersion(), updateMaintenance(), Home(), errorMessage(), Settings()

### Community 98 - ".new"
Cohesion: 0.28
Nodes (10): columns_pagination_collects_all_columns(), delta_sync_collects_pages_and_replays_without_duplicates(), GraphClient<P>, pagination_collects_all_items_without_duplicates(), rejects_graph_url_host_mismatch(), rejects_graph_url_userinfo_and_http(), Result, Self (+2 more)

### Community 99 - "phase9_scheduler_queue_integration.rs"
Cohesion: 0.20
Nodes (34): body_bytes(), body_json(), body_json_status(), column(), connection_job_ids(), fixture_dynamic_interval_and_overlap_scheduling(), fixture_expired_lease_recovers_and_retry_backoff(), fixture_expired_worker_run_is_recovered_and_exhausted_job_fails() (+26 more)

### Community 100 - "Any"
Cohesion: 0.34
Nodes (14): Any, acquire_token_ropc(), classify_auth_error(), classify_graph_error(), collect_columns(), collect_items(), collect_lists(), fingerprint() (+6 more)

### Community 101 - "phase3_auth_integration.rs"
Cohesion: 0.30
Nodes (15): body_json(), login(), request(), Option, PgPool, Response, Router, String (+7 more)

### Community 105 - "json"
Cohesion: 0.15
Nodes (12): arc, body_json(), request(), Option, Response, Router, Value, header (+4 more)

### Community 106 - "PreferencesProvider.tsx"
Cohesion: 0.27
Nodes (12): loadPreferences(), PreferencesContext, PreferencesContextValue, PreferencesProvider(), StoredPreferences, dictionaries, en, id (+4 more)

### Community 108 - "useAuth"
Cohesion: 0.14
Nodes (15): App(), useAuth(), RequireAuth(), ApiError, ConnectionDataColumn, ConnectionDataFilter, ConnectionDataParams, fetchConnections() (+7 more)

### Community 109 - "RetentionSettings.tsx"
Cohesion: 0.28
Nodes (8): defaults, errorMessage(), RetentionSettings(), fetchRetention(), HousekeepingReport, RetentionSettings, runHousekeeping(), updateRetention()

### Community 111 - "data/mod.rs"
Cohesion: 0.16
Nodes (32): build_where(), builds_parameterized_search_and_filters(), cast_for(), column(), DataColumn, DataFilter, DataPage, DataQuery (+24 more)

### Community 112 - "phase5_graph_integration.rs"
Cohesion: 0.19
Nodes (24): AtomicBool, body_bytes(), body_json(), create_connection_and_saved_preview_keep_password_encrypted_and_use_env_defaults(), fixture_test_connection_preview_and_pagination_prove_auth_list_and_no_duplicates(), login(), mfa_and_conditional_access_errors_are_reported_as_blocked(), MockFixture (+16 more)

### Community 114 - "phase4_security_integration.rs"
Cohesion: 0.27
Nodes (11): cors_allows_only_configured_origin(), credentials_are_encrypted_at_rest_and_decryptable(), preflight(), Arc, PgPool, Response, Router, setup() (+3 more)

### Community 115 - "release/mod.rs"
Cohesion: 0.19
Nodes (11): current_version(), is_newer(), parse_version(), routes(), Json, Option, Router, String (+3 more)

### Community 116 - "NotificationChannels.tsx"
Cohesion: 0.25
Nodes (10): errorMessage(), NotificationChannels(), summaryText(), createNotificationChannel(), deleteNotificationChannel(), fetchNotificationChannels(), fetchNotificationEvents(), NotificationChannel (+2 more)

### Community 117 - "housekeeping/mod.rs"
Cohesion: 0.14
Nodes (29): default_system_log_days(), error(), get_retention(), HousekeepingReport, internal(), load_retention(), retention_defaults_and_bounds_are_safe(), RetentionSettings (+21 more)

### Community 118 - "phase13_audit_logs_integration.rs"
Cohesion: 0.29
Nodes (14): audit_and_technical_logs_are_split_filterable_and_detailed(), body_bytes(), body_json(), login(), request(), Bytes, Option, PgPool (+6 more)

### Community 119 - "Logs.tsx"
Cohesion: 0.20
Nodes (13): fetchLogDetail(), fetchLogs(), LogDetail, LogEntry, LogQueryParams, emptyFilters, errorMessage(), FilterDraft (+5 more)

### Community 120 - "AuthProvider.tsx"
Cohesion: 0.38
Nodes (9): AuthContext, AuthContextValue, AuthProvider(), LoginVariables, fetchMe(), loginRequest(), logoutRequest(), MeResponse (+1 more)

## Knowledge Gaps
- **117 isolated node(s):** `name`, `private`, `version`, `type`, `dev` (+112 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **58 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppState` connect `AppState` to `EncryptionKey`, `phase9_scheduler_queue_integration.rs`, `backup/mod.rs`, `sync/mod.rs`, `notifications/mod.rs`, `audit/mod.rs`, `manager.rs`, `data/mod.rs`, `release/mod.rs`, `housekeeping/mod.rs`, `queue.rs`, `scheduler.rs`?**
  _High betweenness centrality (0.156) - this node is a cross-community bridge._
- **Why does `AuthUser` connect `AppState` to `backup/mod.rs`, `sync/mod.rs`, `notifications/mod.rs`, `audit/mod.rs`, `manager.rs`, `data/mod.rs`, `housekeeping/mod.rs`, `scheduler.rs`?**
  _High betweenness centrality (0.037) - this node is a cross-community bridge._
- **Why does `EncryptionKey` connect `EncryptionKey` to `AppState`, `security/mod.rs`, `notifications/mod.rs`, `phase4_security_integration.rs`, `phase11_notifications_housekeeping_integration.rs`, `queue.rs`?**
  _High betweenness centrality (0.031) - this node is a cross-community bridge._
- **Are the 40 inferred relationships involving `require_permission()` (e.g. with `get_role_permissions()` and `get_user_roles()`) actually correct?**
  _`require_permission()` has 40 INFERRED edges - model-reasoned connections that need verification._
- **What connects `name`, `private`, `version` to the rest of the system?**
  _117 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `test_graph_spike.py` be split into smaller, more focused modules?**
  _Cohesion score 0.14285714285714285 - nodes in this community are weakly interconnected._
- **Should `EncryptionKey` be split into smaller, more focused modules?**
  _Cohesion score 0.057124310288867254 - nodes in this community are weakly interconnected._
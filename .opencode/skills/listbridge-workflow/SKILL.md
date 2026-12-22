---
name: listbridge-workflow
description: "Use when implementing any ListBridge phase, choosing next work, updating BLUEPRINT.md or README.md, or deciding whether work is done. Enforces graphify-first navigation, phase order, Docker-only verification, and no unsolicited new docs."
---

# ListBridge Workflow

Use this skill for every ListBridge implementation or planning task.

1. If `graphify-out/graph.json` exists, answer codebase questions with `graphify query "<question>"`; use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. Read `graphify-out/wiki/index.md` when present for broad navigation. Read `graphify-out/GRAPH_REPORT.md` only for broad architecture review.
2. Respect the phase order in `BLUEPRINT.md`. Phase 0-3 are complete; Phase 4 security primitives are complete; Phase 5 Microsoft Graph connector is next.
3. Development and verification run in Docker only. Never run host `cargo`; it fails with linker errors on this machine.
4. Use the `listbridge-docker-verification` skill for the exact verification commands.
5. Use the `listbridge-security-review` skill for any auth, secret, credential, CORS, SSRF, or redaction work.
6. Update existing docs only. Do not create new documentation files unless the user explicitly asks.
7. Keep `README.md` and `BLUEPRINT.md` status accurate. Do not mark a phase complete before Docker verification passes.
8. After modifying code, run `graphify update .` to keep the graph current.
9. Ask before destructive operations such as `docker compose down -v`.

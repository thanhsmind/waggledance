---
type: bee.area
title: Verification is derived by WD from a bee.result, never taken from Bee's own verification field
description: "bee.result/v1 evaluation: WD re-derives verified, unverified or rejected in a pure function; Bee's verification value is only a claim; self_reported evidence never verifies; unknown schema is unverified"
tags: [verification, bee-result, protocol]
timestamp: 2026-12-18
bee:
  id: goal-verification
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance-core/src/bee_result.rs, crates/waggledance-core/tests/bee_result_fixtures.rs, crates/waggledance/src/verification.rs, crates/waggledance-core/src/repository.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/paseo.rs, crates/waggledance/src/delivery.rs, crates/waggledance-core/src/project_settings.rs, crates/waggledance-core/src/config.rs]
  sources: [docs/history/wd-goal-verification/CONTEXT.md, docs/history/wd-goal-verification/protocol-v1.md]
---

# Verification is derived by WD from a bee.result

Read when: a run shows the wrong verification, a result is stored as unverified with a reason you do not expect, or Beehive changes the bee.result field names.

- The rules are CONTEXT D4. `evaluate` in `bee_result.rs` is pure and total: it never spawns a process and never reads a clock.
- Bee's `verification` field is a claim. A disagreement is recorded as a `ClaimMismatch` reason only when WD derives unverified or rejected; a derived `Verified` carries no reasons, so a lagging claim there is not logged by this function. Guess: wg-4 may want to log it at ingest.
- Rejected wins over unverified: a failing required criterion or a failed or cancelled required CI. All reasons are kept in the list.
- `bee.result/v1`, `v1.x` and `1.x` all parse as major 1. Any other major is `UnknownSchema`: `parse_value` returns the typed error, `evaluate_raw` turns it into an unverified verdict.
- `content_digest` canonicalizes key order itself because the workspace enables serde_json `preserve_order`, which makes a plain `Value` print in input order.
- The fixtures under `tests/fixtures/bee-result-v1/` are WD-authored placeholders until Beehive's real CLI output replaces them. Find the expected verdict per file in the fixture README.

## Storage and display (record-only, D14)

- `verification.rs` ingests a result and never writes run status: a result for a terminal run is stored with `late=1` and the run stays terminal. Run state, verification and acceptance are three separate reads; `done` is not verified.
- The expectation comes from the run row (`expected_revision`, `criteria`). When a run has no stored criteria, ingest requires every criterion id the result itself lists. Guess: a result listing none then verifies on project and request match alone; dispatch should store criteria (wd.request/v1) so this fallback stops mattering.
- `run_acceptance.actor` has a CHECK of `human`, so no auto path can write acceptance. `task accept` refuses unverified runs unless `--override-unverified`; the override is kept in the note. Adding any acceptance caller means passing through `verification::accept`.
- Fetching runs one fixed argv built from `BEE_RESULT_ARGV` plus the request id, validated to `[A-Za-z0-9._:-]{1,128}`. The verb name is unconfirmed by Beehive; change it only in that const.
- The claim-mismatch logging gap above is still open: ingest stores `bee_claim` beside the derived verdict, so a lagging claim is comparable from the row.

## Leader mode and permissions (D5)

- Read when: a leader starts in an unexpected mode, a dispatch is refused for its mode, or a permission answer seems to have granted something.
- Bypass is the global default. `leader_mode` in `paseo.rs` swaps it for `[paseo] safe_mode` only for a project id in `safe_mode_pilot` with no explicit project mode; a file mode always wins, so a pilot project can still opt back in by writing it. The pilot list is the owner's choice, never set by code.
- A run keeps the requested mode (resolved, not just a dispatch override) and the effective mode in two columns, because `leader_mode` is the override column and rewriting it would break follow-up routing. Effective comes from the Paseo runtime-mode read: `AgentState` carries no mode. A skipped check (empty mode) records no effective mode.
- A mode outside `[permissions] allowed_modes` is refused at dispatch and again before delivery starts a leader; it is never swapped for an allowed one. An empty mode passes, since it sends no flag.
- WD passes the leader only its three `WAGGLEDANCE_*` env vars through `--env`, never the daemon's environment. `env_allow` filters those three, so a list that omits `WAGGLEDANCE_ROLE` removes it from the leader.
- Every permit failure, timeout included, returns an error and leaves the request unanswered, which is deny: nothing in `waggledance_task` grants on failure. `waggledance_bee_upgrade` raises no permission request; its only approval is `apply: true` with a non-empty `projects` list, and any malformed approval errors before anything runs.

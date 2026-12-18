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
  anchors: [crates/waggledance-core/src/bee_result.rs, crates/waggledance-core/tests/bee_result_fixtures.rs]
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

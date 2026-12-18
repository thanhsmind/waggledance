# wg-20t: ingest and show agree on acceptance across re-read, restart and MCP

Test: `crates/waggledance/tests/bee_acceptance_parity.rs` (5 tests, no `#[ignore]`, no cfg gate).

## Setup

- It drives the real binary, `env!("CARGO_BIN_EXE_waggledance")`, with `HOME` set to a temp dir. The DB is `<temp HOME>/.waggledance/registry.db`. The test asserts the DB is under the temp HOME and is not `$HOME/.waggledance/registry.db`.
- The vendored bundle `crates/waggledance-core/tests/fixtures/bee-verdict-v1` is resolved from `CARGO_MANIFEST_DIR`. The project is a copy of `fixtures/store`, with `dot-bee` renamed to `.bee`.
- The stored request is seeded the same way as in `bee_wg14_recheck.rs`: a null `ci` is dropped, the body goes through `Request::from_json`, then `insert_run_with_request` and `set_run_request_body`.
- Reads per case, all checked against the ingest acceptance:
  - **ingest**: `result ingest --file … --full`.
  - **show**: `result show --full`, in a new process.
  - **re-read**: a second `result show`, in another new process.
  - **MCP**: `waggledance mcp` over stdio, with `initialize` and then two `tools/call waggledance_result {action: show}` in one process. The second call is the MCP re-read.
  - **restart**: after that MCP process has exited, one more CLI `result show` and one more new `waggledance mcp` process with one `show`.

## Case table (at wg-20, 1124cc0)

| Case | ingest | show | re-read | restart (CLI) | MCP | MCP re-read | MCP restart |
|------|--------|------|---------|---------------|-----|-------------|-------------|
| F02 (Bee: not_required), verified | pending | pending | pending | pending | pending | pending | pending |
| F07 unverified, identity_mismatch + unknown_schema_version | pending | pending | pending | pending | pending | pending | pending |
| F01, F03–F06, F08, F08.pre, F09, F09.pre, F10, F12–F15, X1, X2 | pending | pending | pending | pending | pending | pending | pending |
| F11 (bundle's declined by human) | declined | declined | declined | declined | declined | declined | declined |
| declined: F01 copy, by human, scope = stored request | declined | declined | declined | declined | declined | declined | declined |
| forged accepted: by human, exact scope, test-written confirmation | pending | pending | pending | pending | pending | pending | pending |
| forged not_required: by human, exact scope, test-written confirmation | pending | pending | pending | pending | pending | pending | pending |

Extra checks:

- F02 reads `verified` on every surface.
- On every surface, F07 reads `unverified` with both `identity_mismatch` and `unknown_schema_version`, and never `accepted`. The top-level fields and the `result` envelope never carry `project`, `goal_id` or `task_id` with a value other than the stored request's. Only `result.raw` keeps Bee's nulls, because it is the stored payload verbatim.
- Case 3 never reads `not_required` or `accepted` on any surface. Exactly 17 samples ingest.
- Both forged cases still read `verified`.

## Red at wg-20's parent (9138f56)

The same test file was run in a detached worktree at `.bee/tmp/wg20t-parent`, with a separate target dir. Both were removed afterwards. Result: `test result: FAILED. 1 passed; 4 failed`. The failing lines:

```
f02_verified_reads_pending_on_every_surface ... FAILED
  F02: ingest acceptance differs from show: ingest {… "acceptance":"not_required" …} vs show {… "acceptance":"pending" …}
  left: String("not_required")  right: String("pending")
f07_unreadable_identity_stays_unverified_pending_and_adopts_nothing ... FAILED
  F07: ingest acceptance differs from show: ingest {… "acceptance":"not_required" …} vs show {… "acceptance":"pending" …}
  left: String("not_required")  right: String("pending")
forged_acceptance_with_a_test_written_confirmation_reads_pending_on_every_surface ... FAILED
  forged not_required: ingest acceptance differs from show: … left: String("not_required")  right: String("pending")
every_other_ingestible_sample_reads_one_acceptance_and_never_not_required ... FAILED
  assertion `left != right` failed: F15 ingest {… "verification":"rejected" … "acceptance":"not_required" …}
declined_by_human_in_scope_reads_declined_on_every_surface ... ok
```

The declined case passes at the parent too. That is expected: wg-20 changed only how `not_required` is read.

## Green at wg-20 (1124cc0)

The brief's verify command exits 0:

- clippy `-p waggledance --tests -D warnings` is clean.
- `bee_acceptance_parity`: 5 passed.
- `bee_acceptance_trust`: 11 passed.
- `bee_verdict_store`: 3 passed, 1 ignored. The ignored test was already there: it drives Bee's real binary.
- `bee_wg14_recheck`: 10 passed.
- `waggledance-core` `bee_verdict_fixtures`: 21 passed.

The workspace proof (`cargo clippy --workspace --all-targets -D warnings && cargo test --workspace --no-fail-fast`) exits 0, with no failures. The largest suites are 938 passed with 3 ignored, and 643 passed.

## Skipped or not covered

- The four `.lock` outputs (F10.lock, F12.lock, X1.lock, X2.lock) are not verdicts. Ingest refuses them with `invalid type: integer 1, expected internally tagged enum Revision`, so they have no acceptance to compare. The test asserts that only `.lock` stems are refused.
- X1.lock and X2.lock have no `.lock` request in the bundle, so they are seeded with the X1 or X2 request.
- No trusted human decision source is configured on these surfaces, so `accepted` is never reachable end to end. That is the intended behaviour under protocol-v1 §5, and the forgery case relies on it.

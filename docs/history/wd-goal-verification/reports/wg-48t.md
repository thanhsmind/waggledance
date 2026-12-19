# wg-48t: independent probes of wg-48 (commit 0d94215)

What I read: `git show 0d94215`, the wg-48t truths, `reports/wg-47t.md` and the leader note. I did not read the implementer's transcript or report. No production code changed. No probe runs real `gh`, CI, the daemon or the Bee repo. Every cargo run used `TMPDIR=/var/tmp`.

## Probes added

All of them pass at HEAD.

`crates/waggledance/src/verification.rs`, tests module:

| Probe | What it pins |
|---|---|
| `wg48t_through_ingest_required_ci_is_never_met_by_a_non_ci_ref_for_any_executor` | Required CI, fixture payload with a resolving human confirmation. The CI criterion passes with each non-ci ref: a resolvable `bee-test-record:`, a resolvable `artifact:` (digest of the real file), a `confirmation:` ref, `CI:101@<sha>` (upper case), ` ci:101@<sha>` (leading space), and an https run URL. Each runs under every executor: `bee-test`, `ci:github`, `rerun:isolated-worktree`, `reviewer`, `self-reported`, `human` and an unknown one. Every case reads unverified with `ci_missing`, acceptance pending, and `facts` agrees. None of these refs reaches `gh`. |
| `wg48t_no_generated_at_spelling_hides_a_later_honest_verdict` | `zzzz`, `9999-12-31`, `9999-12-31T23:59:59`, `9999-12-31 23:59:59Z`, `…+07:00`, `9999-12-31t23:59:59z`, the leap second `…T23:59:60Z`, `…59.999999999Z`, `""` and `" "`. Each is stored stale. The honest verdict after it becomes latest. The same spelling again is stale, and a later honest verdict becomes latest. |
| `wg48t_a_valid_offset_spelling_inside_the_skew_is_not_stale_and_orders_by_instant` | Through ingest, at offsets +07:00 and -05:00: now+200 s is new and latest. The same instant in lower case (`t`/`z`) is new and latest. Now+400 s is stale. Ordering compares instants, not strings: after `00:00:09Z`, `06:59:59+07:00` (earlier instant, larger string) is stale and `07:00:10+07:00` is latest. |
| `wg48t_the_skew_boundary_holds_below_a_second_and_across_offsets` | Store level, with a fresh store for each case and `received_at` fixed. Exactly 300 s (`.900` to `.900`) is new. 300.001 s, 300.000000001 s and 300.1 s are stale. 299.9 s is new. The same boundaries hold with `received_at` at +07:00 or -05:00, and with `generated_at` at +07:00. |
| `wg48t_a_job_match_passes_only_when_that_job_succeeded` | `ci_run_accepted` with the workflow `release` and a job `CI` whose conclusion is `skipped`, `cancelled`, `failure`, `neutral`, `timed_out`, `""`, `null` or missing: each is rejected, alone and next to a successful `lint` job. Accepted: job `CI` with `success`. Rejected: a job success inside a run whose own conclusion is `failure`. |

`crates/waggledance-core/tests/bee_verdict_fixtures.rs`:

| Probe | What it pins |
|---|---|
| `wg48t_required_ci_is_met_only_by_a_ci_run_ref_for_every_executor` | Through `rederive` with the fixture CI runs file. The refs are a resolvable `bee-test-record:.bee/logs/test-results.json#<sha>`, a resolvable `artifact:audit/report.md@<sha256>`, `CI:101@<sha>`, ` ci:101@<sha>` and an https URL, each under all seven executors. Each reads unverified with `CiMissing`. Positive control: `ci:101@<sha>`, which the fake check accepts, reads verified. |

## Mutations

Each mutation was applied alone. With `--no-fail-fast` I then ran three suites: the `bee_verdict_fixtures` suite, `waggledance verification::` and `waggledance-core --lib bee_verdict:: repository::`. Afterwards I restored the files: `git checkout` for core files, and a byte copy for `verification.rs`, taken before the mutation. After the last restore, `git diff --stat` showed only insertions in the two test files.

| Mutation | Change | Goes red |
|---|---|---|
| M1 ci-run-ref only | `bee_verdict.rs` filter `is_ci_run_ref(r)` widened to `evidence_is_wellformed(Some(r)) \|\| is_ci_run_ref(r)` (the pre-wg-48 door) | `wg48t_required_ci_is_met_only_by_a_ci_run_ref_for_every_executor`, `wg48t_through_ingest_required_ci_is_never_met_by_a_non_ci_ref_for_any_executor`; implementer's `a_required_ci_is_met_only_by_a_ci_run_ref` |
| M2 unparseable stale | `repository.rs` `\|\| unparseable` changed to `\|\| (unparseable && false)` | `wg48t_no_generated_at_spelling_hides_a_later_honest_verdict`; implementer's `a_generated_at_that_is_not_rfc3339_never_hides_a_later_honest_verdict` |
| M3 Duration skew | `repository.rs` back to `(generated - received).whole_seconds() > skew_secs` | `wg48t_the_skew_boundary_holds_below_a_second_and_across_offsets`; implementer's `the_future_skew_compares_below_a_second` |
| M4 job conclusion | `verification.rs` drops `&& job["conclusion"].as_str() == Some("success")` | `wg48t_a_job_match_passes_only_when_that_job_succeeded`; implementer's `a_skipped_cancelled_or_failed_job_of_the_check_name_does_not_pass` |

F01..F15, X1, X2 and every `wg47t_` probe stayed green under every mutation. The fixtures suite had 24 passing, or 23 under M1, where the only red was the new probe.

## Defects found (repro only, no failing or ignored test added)

No probe found a defect in wg-48's four fixes.

- **Observation (read from the code, not run): pre-existing junk rows keep the string fallback alive.** `is_older` (`repository.rs`) still falls back to comparing strings when either side fails to parse. New rows with a junk `generated_at` are now stale, so they never become `newest`. A store written before wg-48 can still hold a non-stale row with `generated_at = "zzzz"`. Every later honest verdict then compares as older (`"2026…" < "zzzz"`) and is stored stale. Repro: on a store from before wg-48, run `UPDATE` on a verdict row to set `generated_at='zzzz', stale=0`, then ingest `verdict_json("ev-honest", "2026-12-18T00:00:09Z")`. Expect `stale=true`. This is a guess about real data: whether any such row exists depends on what was ingested before wg-48. A possible fix, for the owner to decide: ignore unparseable rows when choosing `newest`, or migrate them to stale.
- Observation: a `workflowName` match keeps only the run conclusion. A run named `CI` whose own job `CI` was skipped still passes. This is the documented rule (knowledge area, rule 2 note), not a defect, and the probes do not pin it.

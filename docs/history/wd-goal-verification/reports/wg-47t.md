# wg-47t: independent probes of wg-47 (commit 3eceedd)

What I read: `git show 3eceedd`, the wg-47t truths and the leader note. I did not read the implementer's transcript or report. No production code changed. No probe runs real `gh`, CI, the daemon or the Bee repo. Every cargo run used `TMPDIR=/var/tmp`.

## Probes added

All of them pass at HEAD with the probes added.

`crates/waggledance/src/verification.rs`, tests module. Each probe runs through `ingest` on an in-memory `SqliteStore`:

| Probe | What it pins |
|---|---|
| `wg47t_fixture_ci_with_no_resolvable_ref_never_reads_verified_through_ingest` | Required CI with a CI pass whose ref is `null`, `""`, `ci:`, `ci:F01-fixture@<sha>`, `ci:@<sha>`, `ci:101` or `ci:101@<other sha>`. The payload has `evidence_mode: fixture`, `reasons: [fixture_evidence]` and `acceptance {accepted, human}` with a resolving confirmation. Every case reads unverified with `ci_missing` or `dangling_evidence`. Acceptance, `facts` and the latest row all read pending/unverified. None of these refs reaches `gh`. |
| `wg47t_fixture_payload_fields_alone_neither_verify_nor_block_a_run_without_required_ci` | Positive control: the same fixture payload with no required CI reads verified, with acceptance pending. |
| `wg47t_only_a_completed_success_of_the_named_check_at_the_sha_passes` | `ci_run_accepted` on fake gh JSON. Rejected: another workflow with no matching job, wrong `headSha`, `in_progress`, `failure`, `cancelled`, a prefix name (`CI-nightly`, `CI lint`), a padded name, null workflow and jobs, non-JSON. Accepted: matching workflow, matching job only, a workflow or job name that differs only in case. |
| `wg47t_a_duplicate_event_carrying_accepted_after_a_newer_verdict_changes_nothing` | `ev-1`, then the newer `ev-2`, then `ev-1` again carrying accepted and a later `generated_at`. The replay is a duplicate, latest stays `ev-2`, acceptance stays pending, and there are 2 rows. |
| `wg47t_an_older_generated_at_is_stale_even_after_a_stale_row` | 05, then 03 (stale), then 04 (stale: it is compared against the newest non-stale row, not the last row inserted), then 06 (new, latest). |
| `wg47t_the_future_skew_boundary_is_three_hundred_seconds_after_receipt` | Store level with a fixed `received_at`: +301 s is stale, +299 s is new and latest. |
| `wg47t_through_ingest_a_generated_at_just_inside_the_skew_is_latest_and_just_past_it_is_stale` | Through ingest with the real clock: +320 s is stale and there is no latest; +290 s is new and latest. The margin is there because `received_at` is taken after the probe reads the clock. |
| `wg47t_after_a_far_future_verdict_each_newer_honest_verdict_becomes_latest` | A `9999-12-31T23:59:59Z` verdict with a fixture payload is stale. Two honest verdicts in turn each become latest. A later-ingested but older one is stale. Acceptance stays pending. |
| `wg47t_an_empty_generated_at_never_hides_a_later_honest_verdict` | `""`, then honest (latest), then `""` again (stale). |
| `wg47t_a_legacy_result_before_a_verdict_is_not_stale_and_the_verdict_replaces_it` | A legacy result before any verdict is new. Re-ingesting the same legacy result is a duplicate and not stale. The verdict then becomes latest. The identical legacy result after the verdict is still a duplicate. A different legacy result after the verdict is stale. Latest stays the verdict and facts stay verified. |

`crates/waggledance-core/tests/bee_verdict_fixtures.rs`:

| Probe | What it pins |
|---|---|
| `wg47t_fixture_mode_ci_refs_the_check_cannot_find_never_read_verified` | Through `rederive` and `acceptance_state` with the fixture CI runs file. Fixture payload plus a human confirmation, with refs `null`, `""`, `ci:`, `ci:999999@<sha>` (not in the runs file), `ci:F01@<sha>` and `ci:fixture-101@<sha>`: each reads unverified, with acceptance pending. Positive control: `ci:101@<sha>`, which the fake check finds, reads verified. |
| `wg47t_the_criterion_id_reaches_the_ci_check_as_the_check_name` | A recording fake `CiCheck` that accepts only check `CI`. Criterion `CI` reads verified and every call saw `CI`. Criterion `Windows` (same ref) is not verified and every call saw `Windows`. |

## Mutations

Each mutation was applied alone and both suites were run with `--no-fail-fast`, plus `waggledance-core --lib bee_verdict:: repository::`. The mutated file was then restored: `git checkout` for core files, and for `verification.rs` a byte copy taken before the mutation, because that file also holds the uncommitted probes. After the last restore, `git diff --stat` showed only insertions in the two test files.

| Mutation | Change | Goes red |
|---|---|---|
| M1 ref-less pass reason | `bee_verdict.rs` `None => out.push(CiMissing)` changed to `None => {}` | `wg47t_fixture_ci_with_no_resolvable_ref_never_reads_verified_through_ingest`; implementer's `fixture_ci_evidence_with_no_ref_never_reads_verified_or_accepted` and `a_passing_ci_criterion_without_a_wellformed_ref_is_unverified_with_ci_missing`. The fixtures-file probe stays green under M1, because there the CI criterion is also in the request's criteria list and fails for its own reason. |
| M2 name match | `verification.rs` `&& named` changed to `&& (named \|\| !named)` | `wg47t_only_a_completed_success_of_the_named_check_at_the_sha_passes`; implementer's `a_completed_success_of_another_workflow_does_not_pass_the_ci_check` |
| M3 future generated_at | `repository.rs` `from_the_future = false && …` | `wg47t_the_future_skew_boundary_…`, `wg47t_through_ingest_a_generated_at_just_inside_…`, `wg47t_after_a_far_future_verdict_…`; implementer's `a_far_future_generated_at_…` and `a_generated_at_past_the_skew_…` |
| M4 legacy after verdict | `repository.rs` `has_verdict` query gets `AND 0` | `wg47t_a_legacy_result_before_a_verdict_…`; implementer's `a_legacy_result_after_a_verdict_never_becomes_latest` and `a_legacy_row_after_a_verdict_row_is_stale_…` |
| M5 check-name threading (extra) | `bee_verdict.rs` `(self.ci)(run_id, sha, "")` | `wg47t_the_criterion_id_reaches_the_ci_check_as_the_check_name`. No implementer test goes red, so this probe is the only guard for that part of the fix. |

F01..F15, X1 and X2 stayed green under every mutation: the fixtures suite had 23 passing (22 under M5, where the only red was the new probe).

## Defects found (repro only, no failing or ignored test added)

The scratch probes below ran in a throwaway test that was removed before the commit.

- **D1 (major): a non-RFC3339 `generated_at` hides every later honest verdict.** `is_past_receipt` returns false when parsing fails. `is_older` then falls back to comparing strings. Repro through `ingest` with `engine_with_request("working")`: ingest `verdict_json("ev-junk", "zzzz")` (also tried `"9999-12-31T00:00:00"` and `"9999-12-31"`), then `verdict_json("ev-honest", "2026-12-18T00:00:09Z")`. Observed: junk `stale=false`, honest `stale=true`, latest is the junk row. This is the far-future attack in a form rule 3 does not catch. It breaks "latest is always the newest honest verdict" for this input. `parse_verdict` accepts any string for `generated_at`. Likely fix (owner's call): treat an unparseable `generated_at` as stale, or reject the verdict as malformed.
- **D2 (major): required CI is met by a non-CI ref.** Repro: `engine_with_required_ci()`, then a fixture-mode `ci_verdict` whose CI criterion (executor `ci:github`) passes with `evidence_ref = "bee-test-record:.bee/tests/c1.json#<sha>"`. Observed: `verification: verified`, reasons `[fixture_evidence]`. The result is the same with executor `bee-test`. `ci_reasons` only asks for a well-formed ref of any kind, and the resolver accepts a local test record, so no CI run is consulted. Rule 1 says "the ref is the only door", but the door is not limited to `ci:` refs.
- **D3 (minor): the skew is measured in whole seconds.** `(generated - received).whole_seconds() > 300` truncates. Repro at store level: `received_at = 2026-12-18T00:00:00.900Z`, `generated_at = 2026-12-18T00:05:01Z` (300.1 s) is stored `New`. "More than 300 s" in the knowledge rule actually means "at least 301 s" whenever `received_at` has a fractional second, and `now_rfc3339` always writes one.
- **D4 (minor, read from the code, not run): the job-name match ignores the job's own conclusion.** `ci_run_accepted` accepts a matching job name when the run as a whole has `conclusion: success`. A job of that name that was `skipped` therefore still passes. Repro input: `{"headSha":<sha>,"status":"completed","conclusion":"success","workflowName":"release","jobs":[{"name":"CI","conclusion":"skipped"}]}` with check `CI` returns `Ok`.
- Observation, not a defect: a legacy result after a verdict whose only row is stale (for example far-future) is also stale, so the run has no latest row. Observed through ingest: `stale=true latest=None`.
- Observation: with a trusted `HumanDecisions` source returning accepted, `acceptance_state` ignores verification, so an unverified verdict could read accepted. Production passes `NoTrustedSource`, so this cannot happen today.

## Proof

Cell verify (`TMPDIR=/var/tmp`) exit 0: fmt check, clippy on both crates with `-D warnings`, `bee_verdict_fixtures` 23 passed, `verification::` 50 passed.

Workspace proof (`cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --no-fail-fast`): clippy finished with no warnings, cargo test exit 0, 16 test binaries, 1918 passed, 0 failed.

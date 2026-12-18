# wg-34t — routed delivery against the benchmark order (WD-09, D11)

The old registry DB shows 0 fallbacks. That number only says no provider failed there, so it cannot prove WD-09. These probes build the failures in a sandbox and drive the real `Delivery` tick:

- a file-backed SQLite store in a tempdir (`rig_on(SqliteStore::open(db_of(home)))`);
- a fake Paseo (`Offered` in `crates/waggledance/src/delivery.rs` tests). It offers every policy provider plus `outsider`, which is not in the policy. A spawn failure is set per provider (`PaseoError::Spawn`, "`<p>` binary missing") and a turn failure per provider (`failing_providers`, `PaseoError::Reported`, "`<p>` is down");
- `report_rows` and `crate::report::build`, the function behind `waggledance report` and the MCP report tool, read from the same DB.

The test computes each expected order on its own from the policy table (`expected_order`). Enabled entries rank by `order`, or by list position when `order` is unset, then by score descending, then by cost ascending, then by position. Each scenario also checks that derivation against a literal list. In every benchmark scenario, every provider except the last expected one fails its turn. The picked sequence is therefore the full ranked order, and the last provider delivers the run.

## Per-scenario table

| # | Policy (provider: score, order, enabled) | Expected order | Picked order | Fallback reason (recorded on the run) | Final status | Test |
|---|---|---|---|---|---|---|
| 1 | p90: 0.9 · p70: 0.7 · p50: 0.5 · p20: 0.2, listed by score, no order | p90, p70, p50, p20 | p90, p70, p50, p20 | `p90 failed to start the leader: … p90 is down; fell back to p70 (…)`, then the same for p70→p50 and p50→p20 | done, provider p20 | `benchmark_without_an_order_listed_by_score_picks_descending_score` |
| 2 | p20: 0.2 · p70: 0.7 · p90: 0.9 · p50: 0.5, listed out of score order, no order | p20, p70, p90, p50 (list position) | p20, p70, p90, p50 | chain p20→p70→p90→p50, each `… is down` | done, provider p50 | `benchmark_without_an_order_ranks_list_position_before_score` |
| 3 | p90 order 4 · p70 order 3 · p50 order 1 · p20 order 2 | p50, p20, p70, p90 | p50, p20, p70, p90 | chain p50→p20→p70→p90 | done, provider p90 | `benchmark_a_set_order_overrides_score` |
| 4 | scenario 1 with p70 disabled | p90, p50, p20 | p90, p50, p20 | chain p90→p50→p20; p70 never tried | done, provider p20 | `benchmark_a_disabled_provider_is_skipped` |
| 5 | scenario 1, p90 fails to spawn | p90, p70 | p90, p70 | `p90 failed to start the leader: … p90 binary missing; fell back to p70 (policy entry 2 of 4 …)` | done, provider p70; `report_rows` shows provider p70 and the same reason; report json `total.providers = {"p70": 1}`, `total.fallbacks = 1` | `first_provider_down_is_delivered_by_the_next_and_the_report_shows_both` |
| 6 | scenario 1, all four fail to spawn | p90, p70, p50, p20 on each attempt | p90, p70, p50, p20 on each of 4 attempts (3 requeues + the capped one), 16 tries, `outsider` never tried | ends `p20 failed to start the leader: … p20 binary missing; no provider left in the policy` | lost, transition reason `requeue cap reached`, provider p20; `report_rows` matches | `every_provider_down_tries_each_once_per_attempt_and_ends_lost_naming_the_last` |
| 7 | no `[routing]` section | claude (the configured `[paseo]` default) | claude | none (null) | done, provider claude; report json `providers = {"claude": 1}`, `fallbacks = 0` | `baseline_without_routing_keeps_the_configured_provider_and_reports_no_fallback` |

In every routed scenario the reason never names `outsider`, and the picked sequence never contains it.

The existing tests in `delivery.rs` (`a_failing_first_provider_falls_back_…`, `fallback_never_leaves_the_policy_…`, `three_providers_each_reporting_failure_…`, `every_provider_failing_to_spawn_…`, `without_a_routing_section_…`) already cover a single fallback, a single exhausted provider, three turn failures ending lost, and a one-provider spawn cap. The new probes add what those tests do not cover: four-provider benchmark orders, comparison against the derived order, `report_rows` and report json in the same check, the requeue cap with several providers per attempt, and a file-backed DB.

## Mutation check

`pick`'s rank was replaced by a constant, so ranking fell to score, then cost, then position, and `order` and list position were ignored. Under that change scenarios 2 and 3 failed and scenarios 1 and 4 passed (`FAILED. 2 passed; 2 failed`). The probes therefore catch a ranking change. The change was reverted with `git checkout crates/waggledance/src/routing.rs`; it is not in the commit.

## Finding: the cell's "no order picks them in descending score" holds only when the list follows score

When `order` is unset, `routing::pick` uses list position as the order. Score and cost break ties only between entries that share an explicit `order`. `docs/knowledge/areas/goal-verification.md` documents this (Provider routing), and the existing `routing::tests::policy_order_wins_over_score` locks it. So a policy listed 0.2, 0.7, 0.9, 0.5 with no order picks p20 first (scenario 2), not p90. Scenario 1 passes because its list is already sorted by score.

This was not changed: D11 says "an ordered provider policy with benchmark score", which supports either reading, and changing it would mean editing production code. If the owner wants score to rank when `order` is unset, the change goes in the `rank` closure in `routing.rs`. Scenario 2's expected list would then become p90, p70, p50, p20, and `policy_order_wins_over_score` would be inverted.

## Limits

- The provider is fake. Failures are injected Paseo errors (`Spawn`, `Reported`), not a real CLI, model or network. No real provider, registry, daemon or queue was used.
- Scores are fixed policy inputs. No real model benchmark was run (out of scope), so this proves only that routing follows the table, not that the table's scores are right.
- `waggledance report` json carries per-provider counts and a fallback count, not the reason text. The reason is checked through `report_rows` (the rows the report aggregates) and `engine.run_route`.
- The exclusion list lives only for one delivery attempt, so a requeued run starts the policy over (scenario 6 shows four full rounds). That matches the documented design and is not a defect.

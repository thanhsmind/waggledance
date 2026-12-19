# wg-32t: daily budget with known and unknown run cost, through the real delivery tick

Cell: wg-32t. Base: b929292 (wg-32). Independent tester: I read only the wg-32 commit. The change is test code in `crates/waggledance/src/delivery.rs` (`mod tests`, the `wg32t_*` tests and their helpers) plus a one-line `rusqlite.workspace = true` dev-dependency in `crates/waggledance/Cargo.toml`. No production code changed.

## Rig

Each case runs on a fresh tempdir with a file-backed `registry.db` (`SqliteStore::open(db_of(&home))`). It uses two real `Delivery` instances in a row on the same DB file:

1. **Earlier today.** A `Delivery` with no limits and temp agent homes (`homes_in(tempdir)`, never `~/.paseo`, `~/.pi` or `~/.waggledance`). For each earlier run the test writes a Paseo agent record `paseo/agents/wg32t/agent-N.json` (`provider`, `persistence.sessionId = sess-N`). It queues the run and ticks once, and while `FakePaseo` holds the run open for 400 ms, the test writes the pi session `pi/agent/sessions/wg32t/sess-N.jsonl`. The session has one priced event inside the window, plus a 40.0 event one hour before and an 80.0 event one hour after. The run ends through the real end path, and `record_cost` stores the cost from the transcript. The test asserts that each earlier run is `done` on pane `paseo:agent-N`.
2. **The budget tick.** A new `Delivery` on the same DB with `[limits] daily_budget_usd = <b>`. The test queues 3 upkeep runs (`run-up-0..2`, request `upkeep-proj-1-wg32tN-1`) and 2 owner runs: `run-owner-lead` (proj-1, caller `lead`) and `run-owner-cli` (proj-2, no caller). It reads spend once before the tick, then runs one `Delivery::tick`.

The warning count comes from a `tracing_subscriber::fmt` writer captured for the test thread. It counts the exact delivery log line `daily_budget_usd is set but run cost is unknown: not enforced`.

## Cases

Earlier runs: pi 1.0 and pi 2.0 (known sum 3.0). For the unknown cases, a claude run is added. Its agent record is claude and it sits beside a pi session with a 0.5 cost, so it is stored NULL.

| Case | Budget | Earlier runs (stored cost) | Spend read by the tick | Upkeep (3) | Owner (2) | Header on each held upkeep run | Not-enforced log | Test |
|---|---|---|---|---|---|---|---|---|
| under | 4.0 | pi 1.0, pi 2.0 | `Known(3.0)` | sent | sent | none | 0 | `wg32t_under_a_known_spend_of_three_a_budget_of_four_sends_upkeep_and_owner_work` |
| equal | 3.0 | pi 1.0, pi 2.0 | `Known(3.0)` | held, queued | sent (2 tasks started, both owner) | `[waggledance] queued: daily_budget_usd = 3 reached (3 spent today)` | 0 | `wg32t_a_known_spend_equal_to_the_budget_holds_every_upkeep_run_and_sends_owner_work` |
| over | 2.0 | pi 1.0, pi 2.0 | `Known(3.0)` | held, queued | sent | `[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)` | 0 | `wg32t_a_known_spend_over_the_budget_holds_every_upkeep_run_and_sends_owner_work` |
| unknown (known part below) | 2.0 | pi 1.0, claude NULL | `AtLeast(1.0)` | sent; a 4th upkeep run on a second tick is also sent | sent | none | exactly 1 after two ticks; `status` warning `... budget not enforced`, `spent_today_usd = None` | `wg32t_a_partly_unknown_spend_below_the_budget_sends_upkeep_and_warns_once` |
| at-least over | 2.0 | pi 1.0, pi 2.0, claude NULL | `AtLeast(3.0)` | held, queued | sent | `[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)` | 0 | `wg32t_a_partly_unknown_spend_whose_known_part_is_over_the_budget_holds_upkeep` |
| negative (noise) | 4.0 | pi 1.0, pi 2.0 + noise | `Known(3.0)` | sent | sent | none | 0 | `wg32t_a_payload_cost_a_mail_body_cost_and_a_policy_cost_never_change_the_spend` |

In the negative case, each earlier run also has a `run_results` row whose raw payload carries `cost_usd`, `usage.cost.total` and `budget.spent_usd` = 5.0. It also has a leader inbox mail with the body `done. cost_usd: 5.0, total cost 5.00 USD spent today`, and the tick config sets `[routing] providers = [{ provider = "claude", cost_per_run_usd = 5.0 }]`. If any of these counted, spend would be at least 4.0 and upkeep would be held. Spend stays `Known(3.0)`, the stored costs stay 1.0 and 2.0, and every upkeep run is sent.

After the tick, the runs sent in step 2 end with no agent record in that rig's homes, so their cost is NULL. In the under and negative cases, the spend after the tick is therefore `AtLeast(3.0)`, which the test asserts. This is the intended partial-sum behaviour, not a defect.

## WD-05 reconcile

For every case: each `report_rows` row's `cost` equals `SELECT cost_usd FROM runs WHERE id = ?`, read through a separate `rusqlite` connection on the DB file. In `report::build(engine, 1, now)`, `total.cost` equals `SELECT SUM(cost_usd)` over the same scope (`created_at >= since OR updated_at >= since`). `total.cost_unknown_runs` equals the SQL count of rows in that scope with `cost_usd IS NULL`, a pane `paseo:%` other than `paseo:pending`, and a status not in queued/working/blocked.

| Case | rows | SQL SUM | report cost | SQL unknown count | report `cost_unknown_runs` |
|---|---|---|---|---|---|
| under | 7 | 3.0 | 3.0 | 5 | 5 |
| equal | 7 | 3.0 | 3.0 | 2 | 2 |
| over | 7 | 3.0 | 3.0 | 2 | 2 |
| unknown | 8 | 1.0 | 1.0 | 7 | 7 |
| at-least over | 8 | 3.0 | 3.0 | 3 | 3 |
| negative | 7 | 3.0 | 3.0 | 5 | 5 |

The unknown counts are the claude run (where present) plus the step-2 runs that were sent and ended without a transcript. Held upkeep runs keep their old `created_at`/`updated_at` and are outside the scope in both the SQL and the report.

## Limits

- claude and codex runs (and herdr panes, `paseo:pending`, unknown providers) always store NULL. With a budget set, any such run ended today makes spend `AtLeast`, so upkeep is held only once the pi/opencode part alone reaches the budget. Below that, the budget is not enforced and a warning is logged once per `Delivery`. Out of scope here.
- The cost is as trustworthy as the runner transcript: a local file the runner writes, which a bypass-mode leader could edit. The test writes that file itself.
- opencode was not driven. Only pi transcripts are exercised.
- The "earlier today" runs are produced by a separate `Delivery` without limits on the same DB file, because limits are fixed on the `Engine` config at construction.
- Timing: the transcript is written 100 ms into a 400 ms fake run. Three consecutive runs of the six tests were green.

No defect found.

## Commands

```
cargo test -p waggledance wg32t -- --nocapture   (3 runs)
  -> 6 passed, 0 failed each run; reconcile lines as in the table above
```

The full verify command output is in the cell's handback.

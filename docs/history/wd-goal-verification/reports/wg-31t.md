# wg-31t — daily budget through the real delivery tick

Cell: wg-31t. Base: cf17bc8. Change: test code only, in `crates/waggledance/src/delivery.rs` (`mod tests`). No production code and no cost integration were added.

## 1. Every path to a known spend

The delivery tick reads spend in one place: `Delivery::capacity` (`crates/waggledance/src/delivery.rs:672-682`) calls `Engine::spend_since(day_start)` only when `[limits] daily_budget_usd` is set. `upkeep::limits_view` (`crates/waggledance/src/upkeep.rs:1050-1057`) makes the same call for `status`.

`Engine::spend_since` (`crates/waggledance-core/src/engine.rs:813-824`) returns `Spend::Known(sum)` only when at least one row from `SqliteStore::report_rows` has `cost = Some(_)` (`engine.rs:818`, `:823`). In all other cases it returns `Spend::Unknown`.

| Candidate source | Where | Can it make spend known? |
|---|---|---|
| `ReportRun.cost` from `report_rows` | field `crates/waggledance-core/src/repository.rs:54`, set at `repository.rs:1425` | **No.** `report_rows` (`repository.rs:1401`) hard-codes `cost: None`, and its SELECT (`:1404-1410`) reads no cost column. This is the only production place that builds a `ReportRun` (`repository.rs:1414`). |
| `runs` table | schema `repository.rs:2794`, plus migrations | No cost column. `provider` and `fallback_reason` are written by `set_run_route` (`repository.rs:386`), but they never turn into a cost. |
| `run_results` table | schema `repository.rs:2387` | No cost column. `raw` stores the verdict JSON. `report_rows` reads only `verification` from this table (`repository.rs:1406`). Unknown JSON fields are ignored. |
| Usage rows | `crates/waggledance-core/src/usage_rows.rs:36-41` (`cost`, `cost_source`), `build` at `:91` | No. Usage rows are built in memory from agent transcripts and have no table. `usage_rows::build` has no caller outside its own module, and nothing joins usage cost to a run id. `delivery.rs:191` uses `usage_rows` only for the day-start clock. |
| Routing `cost_per_run_usd` | `crates/waggledance-core/src/config.rs:185`; read only at `crates/waggledance/src/routing.rs:23` (tie-break) and `:30-34` (reason text) | No. It is a policy input for ordering providers. It is never multiplied by a run count or summed into spend. |
| `Spend::Known` constructors | `engine.rs:823` (the path above); `config.rs:1889` and test code in `delivery.rs:5872/5875` | Only `engine.rs:823` is production code, and it is reachable only through the always-`None` cost above. |

**Exact limit:** no shipped data can make spend known. Whatever is in `runs`, `run_results`, usage transcripts or `[routing]`, `report_rows` yields `cost: None` for every row (`repository.rs:1425`). So `spend_since` is always `Spend::Unknown`, and the budget branch of `LimitsConfig::refusal` (`config.rs:302-311`, `Spend::Known(spent)` at `:303`) is unreachable from the delivery tick. This matches Decision 7a06316b. Because (1) found no shipped path, no under/equal/over assertion was built through a known spend. Building one would mean joining a cost source to runs, which is out of scope. The test `a_known_spend_at_or_over_the_budget_would_hold_upkeep` pins only the pure refusal as a positive control: with `Spend::Known(1.0)`, upkeep is held at budgets 0.5 and 1.0, passes at 2.0, and owner work is never held.

## 2. Budget cases through the real tick

Rig: the `delivery.rs` test rig with `FakePaseo`, a file-backed SQLite `registry.db` in a fresh tempdir (`SqliteStore::open(&db_of(&home))`), and `[limits] daily_budget_usd` set in the rig `Config`. Helpers are `budget_tick` and `seed_paid_runs` (`delivery.rs:5778`, `:5820`).

Sample cost data, seeded wherever the schema can hold it:
- `[routing] providers = [{ provider = "claude", score = 1.0, cost_per_run_usd = 0.5 }]`. The fake Paseo only knows `claude`: a made-up provider name requeued every run, so the real provider name is used.
- Two `done` runs created today (`run-paid-0`, `run-paid-1`, request `upkeep-proj-1-run-paid-N-1`) with `provider = claude` recorded through `set_run_route`.
- One `run_results` row per paid run (`bee-verdict/1`, verified), whose `raw` carries `cost_usd`, `usage.cost.total` and `budget.spent_usd` = 0.5.
- Usage rows: none can be seeded. There is no usage table (see 1).
- Known per-run cost sum, if any source were joined: 2 × 0.5 = **1.0 USD**.

Each tick queues 3 upkeep runs (`run-up-0..2`, request `upkeep-proj-1-kN-1`) and 2 owner runs side by side: `run-owner-lead` (proj-1, caller `lead`) and `run-owner-cli` (proj-2, no caller). One `Delivery::tick` then runs.

| Case | `daily_budget_usd` | Cost data | spend (`spend_since`) | `status.spent_today_usd` | Sent | Stayed queued (header) | Warning |
|---|---|---|---|---|---|---|---|
| under | 0.5 | seeded | `Unknown` | `None` | run-up-0, run-up-1, run-up-2, run-owner-lead, run-owner-cli (5) | none | `daily_budget_usd is set but run cost is unknown: budget not enforced`; `budget_warned = true` |
| equal | 1.0 | seeded | `Unknown` | `None` | same 5 | none | same |
| over | 2.0 | seeded | `Unknown` | `None` | same 5 | none | same |
| no-data | 1.0 | none | `Unknown` | `None` | same 5 | none | same |

Asserted in `every_budget_against_seeded_or_absent_cost_sends_owner_and_upkeep_and_warns` (`delivery.rs:5896`):
- spend is `Unknown`, no run stays queued, 5 sent, and FakePaseo started 5 tasks;
- `budget_warned` is set, and the `status` view shows the budget with `spent_today_usd = None` and the exact warning above.

`seeded_cost_data_never_makes_spend_known_through_the_report_rows` (`delivery.rs:5882`) asserts that the seeded paid runs reach `report_rows` with `provider = claude` and `verification = verified`, yet `cost = None`. `spend_since` stays `Unknown`.

Observed behaviour: owner runs are always sent. Upkeep is never held by cost while spend is unknown.

## 3. Over the concurrency cap on the same rig

`over_the_upkeep_cap_with_a_spent_budget_the_header_names_the_cap_and_owners_start` (`delivery.rs:5923`): `max_active_upkeep = 1`, `daily_budget_usd = 0.5`, seeded cost data, one working upkeep run already occupying the cap (`run-busy`, `upkeep-proj-1-z-1`).

| spend | Sent | Stayed queued | Header on each queued run | Warning |
|---|---|---|---|---|
| `Unknown` | run-owner-lead, run-owner-cli | run-up-0, run-up-1, run-up-2 | `[waggledance] queued: max_active_upkeep = 1 reached (1 active)` | budget not enforced (as above) |

The header names the cap key `max_active_upkeep` and never `daily_budget_usd`. Owner work still starts (D10).

## Commands and counts

```
cargo test -p waggledance budget -- --nocapture
  -> 6 passed (4 new tests match "budget"); per-case lines printed as in the tables above
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo fmt --all --check \
 && PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo clippy -p waggledance --all-targets -- -D warnings \
 && PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance delivery::
  -> fmt clean; clippy clean; delivery:: 143 passed, 0 failed, 1 ignored
```

New tests (4): `a_known_spend_at_or_over_the_budget_would_hold_upkeep`, `seeded_cost_data_never_makes_spend_known_through_the_report_rows`, `every_budget_against_seeded_or_absent_cost_sends_owner_and_upkeep_and_warns`, `over_the_upkeep_cap_with_a_spent_budget_the_header_names_the_cap_and_owners_start`.

Not touched: real `~/.waggledance` data, the daemon and real Paseo. Every DB is a tempdir file, and Paseo is `FakePaseo`.

# wg-38t: daily budget with OpenCode-format run cost, through the real delivery tick

Cell: wg-38t. Base: 30dd0f6 (wg-36t2). Test-only. The change is in `crates/waggledance/src/delivery.rs` (`mod tests`): the `wg38t_*` tests, their OpenCode helpers (`oc_store`, `oc_message`, `end_opencode_runs`, `oc_case`), and one extraction from the wg-32t rig: the budget tick half of `budget_case` is now `budget_tick_after`, which both rigs call. No production code changed. The pi-only wg32t cases were not re-proved; they still pass inside the `delivery::` verify run.

## Rig

It mirrors wg-32t. Each case uses a fresh tempdir with a file-backed `registry.db` and two real `Delivery` instances in a row on that file.

1. **Earlier today.** The first `Delivery` has no limits and uses sandbox homes (`homes_in(tempdir)`). The test creates `homes.opencode/opencode.db` with the `session`/`message`/`part` schema that `agent_usage::read_opencode` reads. Session rows come first: the `directory` is the rig's `proj-1` root, or `/elsewhere/other-project` for the foreign probe. `parent_id` is set for the child case. Each run gets a Paseo record `paseo/agents/wg32t/agent-N.json` with `provider = opencode` and `persistence.sessionId = ses_X`, then is queued and ticked. FakePaseo holds the run open for 400 ms. 100 ms in, the test inserts assistant messages: a `data` JSON with `role`, `providerID`, `modelID`, large `tokens`, `time.created`, and `cost` only when the case gives one. Each message also gets a `tool` part. Messages sit at offsets from that instant: `0`, `+1 ms`, or `±1 h` (outside the window). The run ends through the real end path, and `record_cost` → `paseo_window_cost` → `AgentLogCache::runs` → `opencode_runs` → `read_opencode` stores the cost.
2. **The budget tick.** This is the wg-32t `budget_tick_after`: a new `Delivery` on the same DB with `[limits] daily_budget_usd`, 3 upkeep runs, the owner runs `run-owner-lead` (proj-1) and `run-owner-cli` (proj-2), spend read once, and one `tick`. The not-enforced count is the captured log line `daily_budget_usd is set but run cost is unknown: not enforced`.

No real `~/.local/share/opencode`, `~/.pi`, `~/.paseo`, daemon, registry, queue or Paseo is touched. No price table is used. Every message without `cost` carries 90k/40k/700k tokens, so a run priced from tokens would show up as a non-NULL cost.

## Cases

| Case | Budget | Earlier runs → stored `cost_usd` (SELECT cost_usd FROM runs) | Spend at tick | Upkeep (3) | Owner (2) | Held header | Not-enforced log | Test |
|---|---|---|---|---|---|---|---|---|
| (1) under | 4.0 | ses_1 → 1.0, ses_2 → 2.0 (each session also has 40.0 at −1 h and 80.0 at +1 h) | `Known(3.0)` | sent | sent | none | 0 | `wg38t_two_opencode_runs_under_a_budget_of_four_store_their_own_session_cost_and_send_all` |
| (1) equal | 3.0 | same | `Known(3.0)` | held, queued | sent (exactly the 2 owner tasks started) | `[waggledance] queued: daily_budget_usd = 3 reached (3 spent today)` | 0 | `wg38t_an_opencode_spend_equal_to_the_budget_holds_upkeep_and_sends_owner_work` |
| (1) over | 2.0 | same | `Known(3.0)` | held, queued | sent | `[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)` | 0 | `wg38t_an_opencode_spend_over_the_budget_holds_upkeep_and_sends_owner_work` |
| (2) follow-up reuse | 4.0 | run A ses_1 → 1.0; run B, later, same ses_1 → 2.0 (plus 80.0 at +1 h) | `Known(3.0)` = 1.0 + 2.0 once | sent | sent | none | 0 | `wg38t_a_follow_up_run_on_the_same_session_counts_only_its_own_window` |
| (2) concurrent reuse | 4.0 | two runs in one tick (proj-1, proj-2), both on ses_1, messages 1.0 and 2.0 inside both windows → one run 3.0, the other NULL | `AtLeast(3.0)` | sent | sent | none | 1 | `wg38t_two_concurrent_runs_on_one_session_count_its_cost_once` |
| (3) missing / out of window | 2.0 | ses_1 → 1.0; record → `ses_none` (no session row; a 9.0 message lands on ses_2 in that window) → NULL; ses_2 with only ±1 h messages → NULL | `AtLeast(1.0)` | sent | sent | none | 1; `status` warning `... budget not enforced`, `spent_today_usd = None` | `wg38t_missing_and_out_of_window_sessions_read_unknown_and_the_budget_warns_once` |
| (3) at-least over | 2.0 | ses_1 → 1.0, ses_2 → 2.0, `ses_none` → NULL | `AtLeast(3.0)` | held, queued | sent | `[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)` | 0 | `wg38t_an_unknown_opencode_run_beside_a_known_part_over_the_budget_holds_upkeep` |
| (3) foreign session | 2.0 | ses_far (directory `/elsewhere/other-project`) → **2.0**, expected NULL | `Known(3.0)` | — | — | — | — | not committed, see Defects |
| (4) no cost | 4.0 | ses_1 with 1.0 + one cost-less message → NULL; ses_2 with only a cost-less message → NULL (not 0); ses_3 → 2.0 | `AtLeast(2.0)` | sent | sent | none | 1 | `wg38t_a_message_without_cost_reads_unknown_never_zero_or_priced_from_tokens` |
| (5) child session | 2.0 | ses_1 → 1.0; child ses_c (`parent_id = ses_1`) has 5.0 inside the parent run's window | `Known(1.0)` | sent | sent | none | 0 | `wg38t_a_child_session_cost_is_not_counted_on_its_parent_run` |

### (2) Session reuse: how it is counted

- A follow-up run reads only messages inside its own `[sent_ms, ended_at]` window, so the earlier run's message is not re-read. The day total is the message sum, counted once.
- When two runs on one session overlap in time, `record_run_cost` (repository `cost_source = key@from..to`) gives the cost to the run recorded first. That cost is the whole window sum, 3.0, which includes the other run's 2.0 message. The second run sees an overlapping source and stores NULL. The total is counted once and never doubled, but the split is per window, not per run. The first run's stored 3.0 is not "its own" 1.0, because the store has no way to tell which run wrote a message on a shared session. A NULL on the overlapping run makes spend `AtLeast`, which is the conservative reading. This is recorded as a limit, not a defect.

### (5) Child session attribution (as the code intends)

`read_opencode` keys every event by its own session (`opencode:<id>`) and gives a child only `parent_key`/`subagent`. `paseo_window_cost` filters on the parent agent's exact key. So a subagent child session's cost is never added to the parent run, and no run row holds it. In the case above, 5.0 of real spend is invisible to the budget (`Known(1.0)` under a 2.0 budget sends upkeep). The code intends this: exact-session join, never inferred. The effect is that the budget under-counts OpenCode runs that fan out to subagents. This is recorded as a limit for the leader to weigh, not as a test failure.

## Defects

### D-38t-1: a foreign OpenCode session (other directory/project) is costed as the run's own

The Paseo record's `persistence.sessionId` is trusted on its own. `read_opencode` selects `s.directory` only to fill `cwd`. Nothing compares the session's `directory` (or `project_id`) with the run's project root. A run whose agent record points at a session from another directory or project therefore stores that session's in-window cost as known. The cell's truth "an overlapping or foreign session reads unknown" does not hold for the foreign half.

Repro: add this test to `delivery.rs` `mod tests`, on top of this commit's helpers, and run `TMPDIR=/var/tmp cargo test -p waggledance wg38t_probe_foreign_session`:

```rust
    #[tokio::test]
    async fn wg38t_probe_foreign_session() {
        let (logs, _guard) = capture_logs();
        let sessions = [("ses_1", None, false), ("ses_far", None, true)];
        let groups = vec![
            vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
            vec![oc_run("ses_far", &[("ses_far", 0, Some(2.0))])],
        ];
        let t = oc_case(2.0, &sessions, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), None);
        assert_eq!(t.before, Spend::AtLeast(1.0));
        assert_all_sent(&t, "oc-foreign");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
    }
```

Output:

```
running 1 test
test delivery::tests::wg38t_probe_foreign_session ... FAILED

---- delivery::tests::wg38t_probe_foreign_session stdout ----

thread 'delivery::tests::wg38t_probe_foreign_session' panicked at crates/waggledance/src/delivery.rs:7281:9:
assertion `left == right` failed
  left: Some(2.0)
 right: None
```

`left` is the stored `cost_usd` of the run on `ses_far`. Spend at the tick reads `Known(3.0)` instead of `AtLeast(1.0)`, so under a 2.0 budget upkeep is held on spend that belongs to another project. A possible fix, which is out of scope here: compare the session's `directory` (folded through `fold_worktree`/`project_for`) with the run's project root in `paseo_window_cost`, and return `total = None` on a mismatch.

## WD-05 reconcile

For every committed case, each `report_rows` row's `cost` equals `SELECT cost_usd FROM runs WHERE id = ?`, read through a separate `rusqlite` connection. `report::build(engine, 1, now)`'s `total.cost` equals the SQL `SUM(cost_usd)` over the same scope, and `total.cost_unknown_runs` equals the SQL count of NULL-cost, sent, ended rows. These definitions are the same as in wg-32t.

| Case | rows | SQL SUM | report cost | SQL unknown | report `cost_unknown_runs` |
|---|---|---|---|---|---|
| oc-under | 7 | 3.0 | 3.0 | 5 | 5 |
| oc-equal | 7 | 3.0 | 3.0 | 2 | 2 |
| oc-over | 7 | 3.0 | 3.0 | 2 | 2 |
| oc-reuse | 7 | 3.0 | 3.0 | 5 | 5 |
| oc-overlap | 7 | 3.0 | 3.0 | 6 | 6 |
| oc-unknown | 8 | 1.0 | 1.0 | 7 | 7 |
| oc-at-least-over | 8 | 3.0 | 3.0 | 3 | 3 |
| oc-no-cost | 8 | 2.0 | 2.0 | 7 | 7 |
| oc-child | 6 | 1.0 | 1.0 | 5 | 5 |

The unknown counts include the step-2 runs that were sent and ended with no agent record in the second rig's homes. As in wg-32t, this is the intended partial-sum behaviour.

## Limits

- The foreign-session check is D-38t-1 above. The child-session cost is never budgeted (5). Overlapping runs on one session give the whole window sum to the first recorded run (2).
- The cost is only as trustworthy as the local `opencode.db`, which a bypass-mode leader could write to. The test writes it itself.
- An explicit `"cost": 0` is read as a known 0.0. Only a missing `cost` reads unknown. This was not probed further.
- Timing: messages are written 100 ms into a 400 ms fake run. Three consecutive runs of the nine tests were green.

## Commands

```
TMPDIR=/var/tmp cargo test -p waggledance wg38t -- --nocapture   (3 runs)
  -> 9 passed, 0 failed each run; reconcile lines as in the table above
cell verify (fmt --check, clippy -p waggledance -D warnings, cargo test -p waggledance delivery::)
  -> fmt ok, clippy ok, 190 passed; 0 failed; 1 ignored (pre-existing, none added)
```

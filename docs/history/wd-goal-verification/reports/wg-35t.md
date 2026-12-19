# wg-35t: the requeued-run hold release and the instant ordering of mail and run times

Cell: wg-35t, test role. Independent tester for wg-35 (9bf9703). I did not reuse the wg-35 tests (`corr_z_on_the_shared_pane` and the core `result_mail_since_*` test). Those write a `queued` status straight into the DB. These probes reach the requeue through delivery itself.

## What changed

- Test code only, at the end of the `delivery.rs` test module. No production code changed.
- New helpers: `queue_p`, `held`, `requeued_behind_a_held_leader`, `resent_once_and_done` and `live_on_a_held_leader`.
- Every probe runs on a file-backed SQLite DB in a tempdir, with the fake Paseo and real `Delivery::tick` calls. Every mail for `corr-Y` or `corr-P` goes through the real `crate::mail::run` path, via the `result_mail_child` subprocess.
- The requeue is real. A tick with `no_providers` sends the run through `presend_failed`, so it ends `queued` with `attempts = 1`.
- A blocked run is real too. Its first turn ends in `TurnEnd::Permission` while the leader has a pending permission.

## Verdicts per probe

| # | Probe | Test | Verdict |
|---|-------|------|---------|
| a | Leader A holds. corr-P's run is requeued after a failed attempt, and corr-Y's run is working on `paseo:A`. A result mail for corr-Y arrives, then providers come back. | `probe_a_requeued_run_is_resent_once_with_its_criteria_after_another_corrs_mail_frees_its_leader` | PASS. The mail releases A's hold. P is then started exactly once (`started_tasks == [P_TASK + "criteria to report on: C1, C2"]`) and ends `done`. Its expectation still holds C1 and C2. Both variants pass: P on `paseo:pending`, which is the state delivery really leaves, and P on `paseo:A`, the reviewer's hypothetical state. |
| b | P is working (held after a completed turn) or blocked (pending permission) on held leader `agent-1`. corr-Y's run is also on `agent-1`. A mail for corr-Y arrives, then a mail for corr-P. | `probe_a_working_or_blocked_run_keeps_its_leaders_hold_until_its_own_result_mail` | PASS for both. After the corr-Y mail the hold stays, and P stays `working` or `blocked` for 100 ms. After the corr-P mail the hold is gone. P ends `done` with one start (for the blocked case, once the permission clears). |
| c | Same as (a), but a fresh `Delivery` is built on the same DB between the requeue and the mail. Its first tick runs `recover`, which picks up corr-Y's working run on A, while providers are still down. | `probe_a_restart_between_the_requeue_and_the_mail_resends_the_run_once_with_its_criteria` | PASS for both pane variants. After the restart P is `queued` and the hold is live. The corr-Y mail releases it, and the recovered corr-Y run ends `done`. P is started once, ends `done` and keeps C1 and C2. This is the same outcome as (a). |
| d | P's `created_at` and P's own earlier result mail differ only in fraction length, in both directions, plus an equal instant written two ways. The mail for corr-Y then decides the release. | `probe_mail_and_run_times_that_differ_only_in_fraction_length_order_as_instants` | PASS for all five pairs. Run `05.3Z` with mail `05Z`: not reported, the hold stays. Run `05Z` with mail `05.3Z`: reported, released. Run `05.12Z` with mail `05.1Z`: stays. Run `05.1Z` with mail `05.12Z`: released. Run `05.3Z` with mail `05.300Z`: released. |
| open unknown | Does delivery hold back a requeued run's resend while its former leader is held? | `probe_delivery_resends_a_requeued_run_while_its_former_leader_is_still_held` | Answered: **no**. With A's hold still live and no mail sent, the next tick resends P once and P ends `done`, while A stays held. That holds for both pane variants. |

## Answer to the reviewer's open unknown (rev16 P2-1)

- Delivery never reads a leader's hold before it sends a queued run. `tick`, `deliverable` and `deliver` do not call `held_work`. The hold is read only after a turn ends, in `wait_out_hold`, which checks the leader that ran the turn, and in the idle sweep.
- `presend_failed` (`delivery.rs`) sets the run's pane to `paseo:pending` before it calls `requeue_run`, and it is the only caller of `requeue_run`. `recover` requeues only runs that are `working` on `paseo:pending`. So delivery never leaves a `queued` run on `paseo:<leader>`, and P2-1's state (queued, pane kept) cannot be reached through delivery.
- A turn that fails after the send ends `lost` or `gone`. It is never requeued.
- Even before wg-35, a requeued run would not have stalled. The stall P2-1 describes needs the state above, and that state comes only from a direct DB write. The wg-35 predicate is still correct, because it closes that state if some other writer ever produces it.

## The probes bite (mutation checks, reverted, not committed)

- I restored the pre-wg-35 `mail.rs` predicate (any open run counts as waiting). Probes a and c fail on the `paseo:A` variant (`p_on_a=true`, `!held(LEAD_A)` at delivery.rs:8111 and :8140). The `paseo:pending` variant stays green, as the analysis above predicts.
- I restored text comparison in `result_mail_since` (`created_at>=?2`). Probe d fails on its first pair (`run 05.3Z, mail 05Z`: held left false, right true). With sqlite3, text ordering is also wrong the other way: `'…05.3Z' >= '…05Z'` gives 0, and `julianday` gives 1.
- After both checks, `git status` shows only `delivery.rs` modified. Both production files are back at HEAD.

## Defects and residuals

- No defect found in wg-35's scope.
- Residual (P3, not fixed): `julianday` keeps only millisecond precision, and `now_rfc3339` writes nanosecond fractions. A mail that is less than 1 ms *before* a run can read as reported. `sqlite3 :memory: "select julianday('2026-10-14T14:00:05.1231Z') >= julianday('2026-10-14T14:00:05.1234Z')"` printed `1`. This would need a mail on a corr less than 1 ms before a run of that same corr is created. I did not add a test for it, because a test that asserts the wrong behaviour would lock it in.
- Environment note: with `TMPDIR` inside the worktree (needed because /tmp is full), `board::tests::a_project_whose_git_probe_fails_is_skipped_on_the_board` fails. Its tempdir sits inside the git checkout, so the git probe succeeds. This is outside `delivery::` and `mail::` and is not caused by this change.

# wg-30t: probing the result-mail hold release and the handoff note

Cell: wg-30t, test role. Builds on wg-30 (6b652ff) and the wg-29 release in `crates/waggledance/src/mail.rs` (`send`, `kind == "result"` branch).

What was tested: a `result` mail on a corr releases the hold of the task's leader. It also releases the hold of every started Paseo leader (pane `paseo:<id>`, not `paseo:pending`) of the corr's `queued`, `working` or `blocked` runs. `runs_for_corr` matches the run id, the request id, or a request id that starts with `<corr>:`.

## What changed

- Test code only, in the `delivery.rs` test module. No production code changed.
- `mail_result` is now built on a new `mail_as(home, corr, kind, body)`. The child `result_mail_child` reads the mail kind from `WAGGLEDANCE_TEST_DELIVERY_MAIL_KIND`; when unset it uses `result`. This lets a probe send refused or non-result mail through the real `crate::mail::run` on the file-backed temp DB.
- New helpers: `corr_follow`, `open_on`, `parent_criteria_kept`, `stays` and `family_shape`.
- Seven new tests, all named `probe_*`. Every case runs on a file-backed SQLite DB in a tempdir, with the fake Paseo. It never touches `~/.waggledance`, the daemon or the real Paseo.

## Commands and counts

```
cargo fmt --all --check                                   -> ok
cargo clippy -p waggledance --all-targets -- -D warnings  -> exit 0
cargo test -p waggledance delivery::                      -> 139 passed, 0 failed, 1 ignored (result_mail_child)
cargo test -p waggledance mail::                          -> 15 passed, 0 failed
cargo test -p waggledance delivery::tests::probe_         -> 7 passed, 0 failed
```

## Verdicts per case

| # | Case | Test | Verdict |
|---|------|------|---------|
| 1 | Late or duplicate result mail for corr-P after successor B holds for its own corr-Q | `probe_a_late_duplicate_result_mail_for_the_parent_keeps_the_successors_own_hold` | PASS. B's hold stays, run-q (corr-Q, on B) stays `working` across the duplicate mail and 3 more ticks. F was sent once (to B), A got 0 sends, and no new leader started. A later corr-Q mail releases B and run-q goes `done`. |
| 2a | Two corrs on one leader, reached through delivery: Y (own corr-Y, follow-up of P) waits behind held A | `probe_two_corrs_on_one_leader_a_follow_up_corr_waits_queued_and_its_mail_keeps_the_hold` | PASS. Delivery keeps Y `queued` (pane `paseo:pending`) while A holds. A corr-Y result mail does not release A, so P stays `working` and F stays `queued`. After the corr-P mail, F is sent exactly once and Y at most once. Nothing is delivered twice. |
| 2b | Two corrs whose open runs both sit on started pane A (written straight to the DB) | uncommitted repro, see Defects | DEFECT. A corr-Y result mail releases A's hold, and P (corr-P) ends `done` while its handed-out work has not reported. Run-y stays `working`. No double delivery: F was sent once, to B. |
| 3 | Blocked run of the corr with an open question | `probe_a_result_mail_frees_a_blocked_runs_leader_but_keeps_it_blocked_with_its_question` | PASS. The release frees the blocked run's leader hold, which is the designed behaviour. The run stays `blocked` through 3 ticks, and its question is still in `unanswered_questions`. The leader got 0 sends and no leader started. The recovery watcher keeps polling the leader. Criteria are kept. |
| 4 | Invalid mail | `probe_an_invalid_mail_releases_nothing_and_criteria_reach_the_fresh_follow_up` | PASS. Each of these exits 2 with its error and releases nothing: kind `bogus`, an empty body, a result missing its done-report parts, and an unknown corr. A valid `progress` mail is accepted and releases nothing. P stays `working` and F stays `queued`. |
| 5 | Result mail while the corr's run is in its first turn (pane still `paseo:pending`) | `probe_a_result_mail_during_the_first_turn_releases_nothing_and_the_later_hold_still_waits` | PASS. The fake holds the first turn open for 1.5 s; the run is `working` on `paseo:pending`. The mail leaves the hold of agent-1, the leader the run is about to land on. After the turn, the run is held on agent-1 and stays `working`. The next result mail releases it and the run goes `done`. Its prompt carried its criteria once. |
| 6 | Parent criteria survive | asserted inside cases 1, 2a, 3, 4, 5 | PASS. The stored expectation of run-p stays `C1, C2` after every mail. In case 4, B is archived, so F opens a fresh leader. F's prompt carries `[waggledance] criteria to report on: C1, C2`, and F's stored expectation is `C1, C2`. |
| 7 | Handoff note on the observed P/G shape | `probe_the_handoff_note_names_the_started_parents_own_leader_over_its_caller`, `probe_the_handoff_note_of_a_pending_parent_with_no_paseo_caller_names_no_family_leader`, plus wg-30's `a_handoff_note_names_the_handed_off_runs_own_leader_not_an_older_family_leader` | PASS. Started P: the note names P's own leader `lead-p`, never G's `lead-g` and never H's caller `lead-x`. Pending P with a Paseo caller: the note names the caller (wg-30's test). Pending P with no caller, or with caller `openclaw:wd`: the note reads `takes over from run run-p (its leader is not recorded yet)` and names no family leader. |

## Defects

### D-1 (medium): a result mail for one corr ends another corr's wait when their open runs share a started leader pane

A hold is a per-leader row. `mail.rs` releases the hold of every started leader of the mailed corr's open runs. If the open runs of corr-P and corr-Y both sit on `paseo:A`, a result mail for corr-Y clears A's hold. Delivery's watcher for P then sees no hold and finishes P as `done`, even though the work P handed out has not reported. P's follow-up F is then routed, and it is delivered only once.

Can this happen in practice? Not proven. Through delivery's own routing, a second corr's run waits `queued` on `paseo:pending` behind a held leader (case 2a), so it is not released. The shape needs two open runs of different corrs on the same started pane. The repro writes that state straight to the DB. Whether `dispatch --pane-id` or recovery can produce it was not checked.

The test was not committed, because it fails today. Body (appended to the `delivery.rs` test module):

```rust
#[tokio::test]
async fn repro_two_working_corrs_on_one_pane_a_mail_for_one_ends_the_others_wait() {
    let mut o = observed().await;
    let r = &o.r;
    open_on(
        r,
        "run-y",
        "corr-Y",
        &format!("{PASEO_PANE_PREFIX}{}", o.a),
        "working",
        "2026-10-14T14:00:07Z",
    );
    assert_eq!(r.status("run-p"), "working");
    mail_result(&o.home, "corr-Y");
    let hold_after = r.engine.live_hold(&o.a, &now_rfc3339()).unwrap();
    finish(&mut o.set).await;
    let r = &o.r;
    eprintln!("REPRO hold of A after corr-Y mail: {hold_after:?}");
    eprintln!("REPRO run-p status: {}", r.status("run-p"));
    eprintln!("REPRO run-y status: {}", r.status("run-y"));
    ticks(r, 4).await;
    eprintln!("REPRO run-f status: {} f_sends {:?}", r.status("run-f"), f_sends(r));
    eprintln!("REPRO started {:?}", r.started_tasks());
    assert!(hold_after.is_some(), "the corr-P run lost its wait");
}
```

Command: `target/debug/deps/waggledance-<hash> delivery::tests::repro_two_working --nocapture`

Output:

```
REPRO hold of A after corr-Y mail: None
REPRO run-p status: done
REPRO run-y status: working
REPRO run-f status: done f_sends ["agent-b"]
REPRO started ["build the parent goal\n\n[waggledance] criteria to report on: C1, C2"]
thread '...repro_two_working_corrs_on_one_pane_a_mail_for_one_ends_the_others_wait' panicked at crates/waggledance/src/delivery.rs:6557:9:
the corr-P run lost its wait
test result: FAILED. 0 passed; 1 failed
```

Double delivery: none seen in any case. Lost criteria: none seen in any case.

## Notes

- Case 3 needed a non-joining tick. The recovery watcher of a blocked run polls its leader and never ends on its own, so joining the tick's tasks would hang. This is existing behaviour, not a defect.
- A first attempt at case 5 wrote a `working` row on `paseo:pending` by hand. The first tick sent it, because a row with no in-memory send record looks like an unsent run after a restart. The committed case 5 instead holds a real first turn open with the fake's `run_after`.

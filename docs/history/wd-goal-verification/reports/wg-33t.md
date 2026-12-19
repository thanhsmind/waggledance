# wg-33t: a result mail never stands in for a human decision

Cell: wg-33t, test role. Independent tester for wg-33 (e2c0208) and for owner case 3 (WD-01/02/07).

What was tested: a valid `result` mail on the corr of a run with an open question. The mail must not answer the question, write acceptance, close the task, write verification or release a dependent. This must hold both while the run is blocked and after it is already done.

## What changed

- Test code only, at the end of the `delivery.rs` test module. No production code changed.
- New neutral helpers: `blocked_on_a_permission`, `ask`, `open_question_corrs` and `a_result_mail_decides_nothing`. The removed `probe_a_result_mail_frees_a_blocked_runs_leader_but_keeps_it_blocked_with_its_question` and `open_on` are not used.
- Each probe uses a file-backed SQLite DB in a tempdir and the fake Paseo. The run is delivered by real `Delivery::tick` calls. Each mail goes through the real `crate::mail::run`, via the `result_mail_child` subprocess. No real registry, daemon or queue is touched.
- The run gets blocked through delivery's own path: a first turn that ends in `TurnEnd::Permission` while the leader has a pending permission. The question is a real `mail send --kind question` on the run's corr.

## Verdicts per probe

| # | Probe | Test | Verdict |
|---|-------|------|---------|
| a | Blocked run (pending permission) with an open question, then a valid result mail on its own corr | `a_result_mail_on_a_blocked_run_with_an_open_question_stands_in_for_no_human_decision` | PASS. After the mail and 5 more ticks: the run is in {blocked, done}; `unanswered_questions` still lists `corr-ask`; `run_acceptance` is None; the task is not `closed`; `latest_run_result` is None; `dependency_gate` for `run-next` (depends_on the run) is not Ready and `run-next` is `queued` or `blocked`; the leader's send count is unchanged; no leader was started. |
| b | Same, but the run is already `done` (permission cleared, delivery finished it) before the question and the mail | `a_result_mail_on_a_done_run_with_an_open_question_stands_in_for_no_human_decision` | PASS. The same assertions hold, with status exactly `done`. |
| c | A dependent whose dependency is `done` with no verified result, plus a result mail on the dependency's corr | `a_dependent_of_a_done_run_with_no_verified_result_stays_queued_after_its_mail` | PASS. After 5 ticks, `run-next` stays `queued`. The gate is exactly `Waiting`, and no `run_results` row exists. Only the dependency's task was ever started. |
| d | wg-33 negative D-1 test, its restart variant and its task-leader variant (run, not copied) | `a_result_mail_for_one_corr_keeps_another_corrs_wait_on_a_shared_leader`, `after_a_restart_a_mail_for_one_corr_keeps_the_hold_until_the_other_corr_reports`, `a_result_mail_keeps_the_hold_when_its_task_leader_is_the_one_another_corr_waits_on` | PASS. 3 passed, 0 failed. |

## The probes bite (mutation check, reverted, not committed)

- `mail.rs`, result branch, adds `engine.answer_questions(corr, now)?`: probes a and b fail (`unanswered_questions` left `[]`, right `["corr-ask"]`).
- `mail.rs`, result branch, adds `engine.close_task(corr, now)?`: probes a and b fail. The closed task hides the question from `unanswered_questions`, so the question assertion fires before the task assertion.
- `domain.rs` `dependency_gate` treats `done` as Ready: probe c fails (`run-next` went `done`), and probe b fails (`gate` was `Ready`). Probe a stays green, which is correct: its dependency is `blocked`, not `done`.

## Anchors

- `crates/waggledance/src/verification.rs:26` `const HUMAN`, used at `:624` as the only acceptance actor and at `:549` as the only honoured verdict actor. A mail has no path to it.
- `crates/waggledance-core/src/repository.rs:2485` `actor TEXT NOT NULL CHECK (actor = 'human')` on the acceptance table.
- `crates/waggledance-core/src/domain.rs:87` `dependency_gate`. Ready only when every dependency's verification is `verified`. Done alone gives Waiting.
- `crates/waggledance/src/mail.rs` `send`, `kind == "result"` branch. It writes an inbox row, the task's mail stamp and the run's signal, and may release holds. Nothing else.

## PRD branch (`origin/feat/wd-goal-verification`, 0b46c88)

- The test diff was applied to an exported copy of that branch (`git archive` into /tmp; no ref or worktree created). The three new probes ran 10 times there: 10/10 `3 passed; 0 failed`.
- No assertion differs on the PRD branch. The probes never assert whether the blocked run's leader is held, so main's open-ask-holds-leader feature is not involved. In probe b, the question is asked after the run is done, so an open question cannot hold the run open on either branch.
- Probe d cannot run on the PRD branch: the three wg-33 tests and the wg-33 fix in `mail.rs` exist only on this branch.

## Limits

- The fake Paseo stands in for Paseo. There is no live leader and no daemon.
- Probe a allows {blocked, done} as the brief asks. On this branch the run stays `blocked`, because the permission is never cleared.
- "No send" counts `Send` and `SendAndWait` to the run's leader, plus new `Run` starts. A notice to a caller is not in scope; these runs have no caller.
- Acceptance and verification are checked by reading `run_acceptance` and `latest_run_result` for the run. Other runs' rows are not scanned.

## Pitfall found (test rig, not production)

`FakePaseo::set_permissions` (`crates/waggledance/src/paseo.rs:1514`) does nothing for an agent that does not exist yet. A test that sets permissions on `agent-1` before delivery starts that leader only catches a transient `blocked`: `hold_for_permission` sees 0 pending permissions after one `permission_poll`, and the run goes `done`. My first version of the setup failed about 1 run in 2 for this reason. The fix: hold the first turn open with `run_after`, wait for `agent-1` to exist, set the permission, then assert `blocked` stays put (`stays`). After that, 15/15 runs here and 10/10 on the PRD copy passed. The existing `delivery_marks_a_permission_blocked_then_done_once_idle` (`delivery.rs:2325`) sets permissions in the same order. It passes only because it polls for `blocked` every 1 ms. It was not changed: it is outside this cell.

## Defects

None. Every invariant held on both branches.

## Commands

```
cargo test -p waggledance --bin waggledance -- delivery::tests::a_result_mail_on delivery::tests::a_dependent_of_a_done   (x15)  -> 3 passed each
PRD copy, same filter, CARGO_TARGET_DIR=/tmp/wg33t-prd-target                                                             (x10)  -> 3 passed each
cargo test -p waggledance --bin waggledance -- <the three wg-33 tests>                                                          -> 3 passed
cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings
  && cargo test -p waggledance delivery:: && cargo test -p waggledance mail::                                                   -> exit 0; delivery:: 162 passed, 1 ignored; mail:: 15 passed
cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --no-fail-fast                                     -> exit 0; waggledance bin 991 passed, 4 ignored; no failures in any crate
```

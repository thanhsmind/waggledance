# wg-29t — independent proof of the observed handoff case

Tester cell for wg-29 (commit 1a56b5f). I wrote these tests without reading the implementer's reasoning. I only read the cell action, the code paths and the existing test rig.

## The modelled case

These tests run on a file-backed SQLite DB (`<tempdir>/registry.db`) and the delivery.rs fake Paseo:

- **P `run-p`**: owner-dispatched. Caller none, request_id `corr-P`, criteria `C1, C2`, and no wd `tasks` row (asserted). It is delivered by the real delivery tick to leader A `agent-1`, which holds (`set_hold`, 120 min) when its turn ends. The run stays in `wait_out_hold`.
- **C `run-c`**: the handoff child (handoff flag, `follow_up_of` P). It is done on leader B `agent-b`, and B is idle.
- **F `run-f`**: a follow-up of P with no criteria of its own, queued.

The result mail goes through `crate::mail` for real. A child process re-runs the test binary (`delivery::tests::result_mail_child`, `#[ignore]`) with `WAGGLEDANCE_HOME=<tempdir>`, and that child calls the public `crate::mail::run(MailAction::Send { kind: "result", corr: "corr-P" })`. `run` opens the same temp registry.db through `build_engine()`. This is the pattern `mcp.rs` `route_token_ingress_runs_in_a_child_with_its_own_env` already uses.

The departure: `mail::send` is private, and the prohibition on non-test code rules out widening it. The child process keeps the call on the real CLI entry point, so nothing in the process environment is mutated. The real `~/.waggledance`, the daemon and Paseo are never touched: `HOME` and `WAGGLEDANCE_HOME` both point at the tempdir.

## Tests added (crates/waggledance/src/delivery.rs, test module)

| # | Test | What it proves |
|---|------|----------------|
| 1 | `observed_handoff_case_before_the_result_mail_keeps_the_follow_up_queued_behind_the_held_parent` | Before any mail, A's hold is live, P stays `working` and F stays `queued` after 3 ticks with no send. Only P's leader was started. F's attempts stay 0 (a routing wait, not a requeue). F has no `[waggledance] queued:` capacity header and no capacity `held` entry. |
| 2 | `observed_handoff_case_a_result_mail_frees_the_parent_and_the_follow_up_reaches_the_successor_once` | After the result mail A's hold is gone, P ends `done`, and over 4 ticks F is sent exactly once to B (`f_sends == [agent-b]`) with continuation `resume`. A gets 0 sends, and the only leader ever started is P's. |
| 3 | `observed_handoff_case_across_two_delivery_restarts_sends_the_follow_up_exactly_once` | **Restart 1** (new `Delivery` over a reopened store, before the mail): recovery picks P up, and after the mail P ends `done` and F reaches B once. B is given a hold so F stays `working` on B. **Restart 2**, with F in flight: recovery watches B (`Wait(agent-b)`) and does not resend. After the hold clears, F ends `done` and the total number of sends of F is still 1, all to B. A gets 0 sends, and P's leader is the only one started. |
| 4a | `observed_handoff_case_with_the_successor_archived_opens_a_leader_carrying_the_parents_criteria` | With B archived, F opens a fresh leader (neither A nor B) with continuation `recover`. Its prompt carries P's task, F's text and `[waggledance] criteria to report on: C1, C2`, and F's stored expectation inherits `C1, C2`. |
| 4b | `observed_handoff_case_a_reviewer_follow_up_never_reuses_the_parent_or_the_successor` | With A and B both live and idle, a `reviewer`-labelled follow-up of P gets a fresh leader (neither A nor B), continuation `fresh`, no send to an existing leader, and its prompt carries `C1, C2`. |
| 5 | `observed_handoff_case_a_pre_send_failure_on_the_follow_up_stops_at_the_requeue_cap` | With B archived and workspaces failing, F is requeued with attempts 1, 2, 3, then goes `lost` with reason `requeue cap reached` and attempts stay at `MAX_RUN_ATTEMPTS` (≤ 3). After the workspace recovers it stays lost, is never sent, and no leader beyond P's starts. |

Test-only helpers added: `rig_on(store, config)` (`rig_with` now delegates to it), `reopened`, `family_run`, `observed`, `mail_result`, `result_mail_child`, `sends_to`, `f_sends`, `p_prompt`, `ticks`. Every test with the mail asserts A's hold is released before it waits on P's in-flight task. That makes a regression fail fast instead of hanging on a 120-minute hold. An earlier draft hung on the old mail.rs for exactly this reason.

## (6) No code path sets context_exhausted true

```
$ rg -n "context_exhausted" crates
crates/waggledance/src/continuation.rs:31:    pub context_exhausted: bool,
crates/waggledance/src/continuation.rs:73:    if facts.context_exhausted {
crates/waggledance/src/continuation.rs:169:                    context_exhausted: true,
crates/waggledance/src/continuation.rs:288:                context_exhausted: true,
crates/waggledance/src/continuation.rs:322:                    context_exhausted: true,
crates/waggledance/src/delivery.rs:502:            context_exhausted: false,
$ rg -n "mod tests|#\[cfg\(test\)\]" crates/waggledance/src/continuation.rs
97:#[cfg(test)]
98:mod tests {
```

All three `true` sites sit inside continuation.rs's `#[cfg(test)] mod tests` (line 97 onward). The only production constructor of `Facts` is `delivery.rs:502`, which sets `false`.

## Red on the pre-wg-29 mail.rs

I swapped in `git show 1a56b5f^:crates/waggledance/src/mail.rs` as a scratch copy and restored it with `git checkout` from a trap. It was not committed, and `git status` afterwards shows only delivery.rs modified.

```
$ timeout 400 cargo test -p waggledance --bin waggledance -- --exact delivery::tests::observed_handoff_case_a_result_mail_frees_the_parent_and_the_follow_up_reaches_the_successor_once
test delivery::tests::observed_handoff_case_a_result_mail_frees_the_parent_and_the_follow_up_reaches_the_successor_once ... FAILED
panicked at crates/waggledance/src/delivery.rs:5878:9:
assertion failed: o.r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_none()
test result: FAILED. 0 passed; 1 failed; ...
```

The whole set on the old mail.rs: `1 passed; 5 failed` in 0.04s. Case 1 asserts the state before any mail, so it is green on both versions. Cases 2, 3, 4a, 4b and 5 each fail on the hold-release assertion. On the current mail.rs all 6 pass, in three consecutive runs.

## Commands and counts

- `cargo test -p waggledance --bin waggledance observed_handoff_case` (×3): `6 passed; 0 failed` each time.
- Cell verify: `cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings && cargo test -p waggledance delivery:: && cargo test -p waggledance mail::` exits 0. `delivery::` gives 131 passed, 0 failed, 1 ignored (the mail child); `mail::` gives 15 passed, 0 failed.
- Brief proof: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --no-fail-fast` exits 0, with 1771 passed, 0 failed, 7 ignored summed over every test binary.

## Verdict

**Confirmed.** On a temp file DB, the observed owner-dispatched handoff case behaves as wg-29 claims:

- The result mail for a corr with no task row frees the held parent leader.
- The parent ends and its queued follow-up reaches the successor exactly once, also across two delivery restarts.
- Criteria carry to a fresh leader, and a reviewer never reuses the old or the successor leader.
- A pre-send failure stops at the requeue cap.
- No production path sets `context_exhausted`.

Case (2) is red on the pre-fix mail.rs for the reported reason.

# wg-25t — independent test of wg-25 (WD-04 cycles, WD-09 final status)

Tested at base 6b8807c (wg-25). Only the cell's three files were changed. engine.rs was edited for the red check only and then put back; `git diff` on it is empty.

## Surfaces exercised

- `crates/waggledance/tests/dependency_cycles.rs` runs the real `waggledance` binary (`CARGO_BIN_EXE_waggledance`). Each test gets a temp HOME with `WAGGLEDANCE_HOME` pinned inside it (`<tmp>/home/wd-data`), and `config.toml` sets `[paseo] enabled = true`. Leader dispatch only queues a row and never execs Paseo, so no Paseo binary is needed and none runs. The tests use the verbs `register`, `dispatch --leader --request-id --depends-on`, `runs --project` and `runs show`. Run rows and edges are read back through `runs` and `runs show` (`depends_on`).
- `crates/waggledance/src/delivery.rs` adds the test `three_providers_each_reporting_failure_end_the_run_lost_naming_the_last`. It runs on the existing delivery rig. The fake Paseo offers only claude and codex, so a test-only wrapper `ThreeOffered` advertises gemini too and passes every call through to the fake.

## Tests (4 + 1)

| Test | Asserts |
|------|---------|
| a_four_hop_cycle_by_request_id_is_refused_and_writes_no_run_or_edge | A, B→A, C→B, D→C accepted. Replaying req-a with depends_on req-d exits 1, and stderr contains "cycle". The run set is unchanged (4 rows). A has no edge, and B/C/D keep only their original single edges. |
| a_replay_whose_depends_on_closes_a_cycle_is_refused_even_beside_a_valid_dependency | Replaying req-a with [req-x, req-b] is refused with "cycle", so the valid req-x does not let it through. Replaying req-a with b's run id is refused too. No new row is written, and no edge is added to A. |
| an_identical_replay_returns_the_same_run_id | The second identical dispatch of req-b answers `duplicate: true` with the same run_id and no `depends_on_ignored`. No new row is written. |
| a_diamond_is_accepted_with_both_edges | A, B→A, C→A, D→{B,C} are accepted, and D holds both edges. E→{D,A} is also accepted. |
| delivery::tests::three_providers_each_reporting_failure_end_the_run_lost_naming_the_last | codex/claude/gemini (scores 3/2/1) each fail with `PaseoError::Reported`. The providers tried are exactly [codex, claude, gemini], once each. Status is `lost`, and the last transition is `lost` and applied. The route provider is gemini, and the route reason contains "fell back to claude", "fell back to gemini" and "gemini failed to start the leader", ending in "no provider left in the policy". Two more ticks leave the status `lost` and add no provider call. The transcript names "gemini is down". |

## Commands and counts

```
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings   # clean, no warnings
PATH=... cargo test -p waggledance --test dependency_cycles   # 4 passed; 0 failed
PATH=... cargo test -p waggledance delivery::                  # 125 passed; 0 failed (includes the new test)
```

## Red check

Scratch edit in `crates/waggledance-core/src/engine.rs` `resolve_dependencies`: changed `if let Some(owner) = &owner {` to `if let Some(owner) = owner.as_ref().filter(|_| false) {`. This turns off the transitive walk `dependency_path_reaches`. Then ran `cargo test -p waggledance --test dependency_cycles`:

```
test a_replay_whose_depends_on_closes_a_cycle_is_refused_even_beside_a_valid_dependency ... FAILED
test an_identical_replay_returns_the_same_run_id ... ok
test a_four_hop_cycle_by_request_id_is_refused_and_writes_no_run_or_edge ... FAILED
test a_diamond_is_accepted_with_both_edges ... ok
panicked at crates/waggledance/tests/dependency_cycles.rs:94:9   (expected a refusal)
test result: FAILED. 2 passed; 2 failed
```

Both cycle tests go red for the expected reason: without the walk, the replay is accepted. The diamond and identical-replay tests stay green, which is correct because they do not depend on the walk. engine.rs was restored from a copy, and `git diff --stat` on it prints nothing.

## Findings

- The `lost` transition written when every provider fails has `reason = None` in `run_transitions`. The reason ("... no provider left in the policy") is stored only as the run's route reason (`run_route`). That meets D11 ("record the reason on the run"), but a reader of `run_transitions` alone does not see why the run was lost. The test asserts the route reason and does not invent a transition reason.
- A fresh request cannot close a cycle, because a new run has no incoming edges yet. So the four-hop cycle by request_id can only be reached by replay, and that is what the test does.

Verdict: CONFIRM — the real binary refuses transitive (four-hop) and replay cycles with "cycle" and writes no row or edge; identical replays return the same run; diamonds are accepted; a run whose three providers all fail ends `lost` with the last provider and "no provider left in the policy" in its reason, each provider tried once; the cycle tests go red without the transitive walk.

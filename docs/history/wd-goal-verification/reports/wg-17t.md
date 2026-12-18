# wg-17t — The Windows fixture fixes keep every assertion and the Linux suite unchanged

- wg-17 under test: `9dc83ff48c6b022ae70d2fc1447fbcd099c8b15a` (the rework on top of `b1bced3`).
- wg-17's parent: `d1f8e8ea376fbf6e7f55f375f2cdc564c07a8495`. The diff under review is `d1f8e8e..9dc83ff`.
- This check read the diff and the test bodies only. It did not read wg-17's report or reasoning.
- Windows cannot be compiled or run on this Linux host. Nothing here proves the 11 tests pass on Windows. The CI `test-windows` job at the pushed SHA is the leader's to run.

## Verdict

| Truth | Result |
|---|---|
| every assertion in the 11 tests is kept | yes. 10 tests have the same assert lines. In `setup` one assert's expected value changes from `PathBuf::from("/srv/main")` to `main_ws`. On non-Windows `main_ws` is `PathBuf::from("/srv/main")`, so the assert is unchanged on Linux. On Windows it is `<tmp>/srv/main`, an absolute path written into the same config, so the check still runs there and is not weakened |
| Linux suite counts equal at wg-17 and its parent | yes, for every binary present at both commits (table below) |
| only test code and the test-windows step changed | yes |

## Scope of the diff

`git diff --stat d1f8e8e..9dc83ff`: `.github/workflows/ci.yml` (+1/-1), and `agent_cli.rs`, `board.rs`, `mcp.rs`, `reply.rs`, `setup.rs`, `wake.rs` under `crates/waggledance/src/`.

- Every `.rs` hunk is inside the file's `#[cfg(test)] mod tests`. The hunks start at lines 1224, 886, 3435, 527, 740 and 710. The `mod tests` lines are 754, 452, 3093, 270, 635 and 347.
- Two `.rs` changes add a helper: `plain_canonical` in `agent_cli` and `board`, and `test_sh` in `reply` and `wake`. The rest change fixture inputs: paths, argv and a JSON literal.
- The diff adds or removes no `#[ignore]`, no `#[cfg(...)]` and no `cfg_attr`. Every changed `.rs` line is test code; the `cfg!(windows)` checks are runtime `if`/`match` conditions inside test helpers and fixtures. They pick a value, and the test still compiles and runs on both platforms.
- `ci.yml`: the only change is the `test-windows` job's `Test` step: `cargo test --workspace` becomes `cargo test --workspace --no-fail-fast`. The Linux `test` job (`ubuntu-latest`: Format check, Clippy, `Test` = `cargo test --workspace`) is the same at `9dc83ff` as at `d1f8e8e`.
- The diff removes exactly one `.rs` line that contains an assert: the `setup` line in the table below.

### A test outside the 11

`reply::tests::command_runner_caps_stderr_at_300_chars` is not in the cell's list of 11, but wg-17 changed it too: its argv `"/bin/sh"` becomes `test_sh()`. Its single assert line is the same before and after (listed last below). It passes at both commits.

## Assert lines per test, before and after

The table lists each line of the test body that contains `assert`, in order. A multi-line `assert_eq!(` shows only its first line. The `-` lines in the `.rs` diff (section above) show that no argument line of any multi-line assert changed. Every test keeps its `#[test]` or `#[tokio::test]` attribute, with nothing added.

### `agent_cli::tests::one_project_state_lists_worktree_rows_and_the_rollup_counts_them`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(one["worktrees"][0]["verdict"], json!("unpromoted"));` | `assert_eq!(one["worktrees"][0]["verdict"], json!("unpromoted"));` | yes |
| 2 | `assert_eq!(one["worktrees"][0]["ahead"], json!(1));` | `assert_eq!(one["worktrees"][0]["ahead"], json!(1));` | yes |
| 3 | `assert!(one["worktrees"][0].get("path").is_none());` | `assert!(one["worktrees"][0].get("path").is_none());` | yes |
| 4 | `assert!(full["project"]["worktrees"][0].get("path").is_some());` | `assert!(full["project"]["worktrees"][0].get("path").is_some());` | yes |
| 5 | `assert_eq!(` | `assert_eq!(` | yes |
| 6 | `assert_eq!(one["workload_tier"], json!("aggressive"));` | `assert_eq!(one["workload_tier"], json!("aggressive"));` | yes |
| 7 | `assert_eq!(` | `assert_eq!(` | yes |

### `board::tests::a_live_working_run_for_the_feature_makes_the_worktree_in_flight`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(rows[0].verdict, Verdict::InFlight);` | `assert_eq!(rows[0].verdict, Verdict::InFlight);` | yes |
| 2 | `assert_eq!(rows[0].runs[0].id, "r-live");` | `assert_eq!(rows[0].runs[0].id, "r-live");` | yes |

### `board::tests::an_elapsed_budget_stops_the_probe_and_flags_truncation`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(` | `assert_eq!(` | yes |

### `board::tests::the_supervisor_board_lists_unpromoted_worktrees_with_a_dispatch_answer`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(list.len(), 1);` | `assert_eq!(list.len(), 1);` | yes |
| 2 | `assert_eq!(list[0].verdict, Verdict::Unpromoted);` | `assert_eq!(list[0].verdict, Verdict::Unpromoted);` | yes |
| 3 | `assert_eq!(list[0].ahead, 1);` | `assert_eq!(list[0].ahead, 1);` | yes |
| 4 | `assert!(list[0].answer.starts_with(&format!(` | `assert!(list[0].answer.starts_with(&format!(` | yes |
| 5 | `assert!(!truncated);` | `assert!(!truncated);` | yes |
| 6 | `assert!(plain(&board).contains("Unpromoted worktrees (1)"));` | `assert!(plain(&board).contains("Unpromoted worktrees (1)"));` | yes |
| 7 | `assert_eq!(value["unpromoted"][0]["verdict"], "unpromoted");` | `assert_eq!(value["unpromoted"][0]["verdict"], "unpromoted");` | yes |
| 8 | `assert!(value.get("unpromoted_truncated").is_none());` | `assert!(value.get("unpromoted_truncated").is_none());` | yes |

### `mcp::tests::panes_keep_what_the_project_owns_and_publish_no_name_or_title`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(rows.len(), 2, "only the in-boundary panes survive: {value}");` | `assert_eq!(rows.len(), 2, "only the in-boundary panes survive: {value}");` | yes |
| 2 | `assert_eq!(` | `assert_eq!(` | yes |
| 3 | `assert_eq!(claimed["status"], "idle", "herdr's screen-derived reading");` | `assert_eq!(claimed["status"], "idle", "herdr's screen-derived reading");` | yes |
| 4 | `assert_eq!(claimed["bee_state"], "Blocked", "{claimed}");` | `assert_eq!(claimed["bee_state"], "Blocked", "{claimed}");` | yes |
| 5 | `assert_eq!(claimed["bee_feature"], "widget-polish", "{claimed}");` | `assert_eq!(claimed["bee_feature"], "widget-polish", "{claimed}");` | yes |
| 6 | `assert!(unclaimed["bee_state"].is_null(), "{unclaimed}");` | `assert!(unclaimed["bee_state"].is_null(), "{unclaimed}");` | yes |
| 7 | `assert!(unclaimed["bee_feature"].is_null(), "{unclaimed}");` | `assert!(unclaimed["bee_feature"].is_null(), "{unclaimed}");` | yes |
| 8 | `assert!(` | `assert!(` | yes |

### `reply::tests::command_runner_delivers_stdin_and_refuses_relative_argv0`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert!(err.contains("absolute path"), "unexpected err: {err}");` | `assert!(err.contains("absolute path"), "unexpected err: {err}");` | yes |
| 2 | `assert_eq!(std::fs::read(&out_file).unwrap(), payload);` | `assert_eq!(std::fs::read(&out_file).unwrap(), payload);` | yes |

### `reply::tests::dot_a_and_dot_b_fixture_commands_receive_only_their_own_events`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 3, 0, 0));` | `assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 3, 0, 0));` | yes |
| 2 | `assert_eq!(a.len(), 2);` | `assert_eq!(a.len(), 2);` | yes |
| 3 | `assert_eq!(b.len(), 1);` | `assert_eq!(b.len(), 1);` | yes |
| 4 | `assert!(a.iter().all(\|p\| p["route_id"] == "dot-a"));` | `assert!(a.iter().all(\|p\| p["route_id"] == "dot-a"));` | yes |
| 5 | `assert!(b.iter().all(\|p\| p["route_id"] == "dot-b"));` | `assert!(b.iter().all(\|p\| p["route_id"] == "dot-b"));` | yes |
| 6 | `assert_eq!(` | `assert_eq!(` | yes |
| 7 | `assert_eq!(` | `assert_eq!(` | yes |

### `reply::tests::timeout_counts_as_a_failure_and_kills_the_command`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(rows[0].state, DeliveryState::Pending);` | `assert_eq!(rows[0].state, DeliveryState::Pending);` | yes |
| 2 | `assert_eq!(rows[0].attempts, 1);` | `assert_eq!(rows[0].attempts, 1);` | yes |
| 3 | `assert_eq!(rows[0].next_at, "2026-11-28T12:00:31Z");` | `assert_eq!(rows[0].next_at, "2026-11-28T12:00:31Z");` | yes |
| 4 | `assert!(err.contains("timed out"), "unexpected err: {err}");` | `assert!(err.contains("timed out"), "unexpected err: {err}");` | yes |
| 5 | `assert_eq!(engine.reply_delivery_counts().unwrap(), (1, 0, 0, 0));` | `assert_eq!(engine.reply_delivery_counts().unwrap(), (1, 0, 0, 0));` | yes |
| 6 | `assert!(!late.exists(), "timed-out route command kept running");` | `assert!(!late.exists(), "timed-out route command kept running");` | yes |

### `setup::tests::openclaw_workspace_follows_the_configured_agent_id`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(agent_workspace(&home, ""), home.join("workspace-main"));` | `assert_eq!(agent_workspace(&home, ""), home.join("workspace-main"));` | yes |
| 2 | `assert_eq!(agent_workspace(&home, "wd"), home.join("workspace-wd"));` | `assert_eq!(agent_workspace(&home, "wd"), home.join("workspace-wd"));` | yes |
| 3 | `assert_eq!(agent_workspace(&home, "wd"), home.join("boxes/wd"));` | `assert_eq!(agent_workspace(&home, "wd"), home.join("boxes/wd"));` | yes |
| 4 | `assert_eq!(agent_workspace(&home, "main"), PathBuf::from("/srv/main"));` | `assert_eq!(agent_workspace(&home, "main"), main_ws);` | changed |
| 5 | `assert_eq!(agent_workspace(&home, "bare"), home.join("workspace-bare"));` | `assert_eq!(agent_workspace(&home, "bare"), home.join("workspace-bare"));` | yes |
| 6 | `assert_eq!(` | `assert_eq!(` | yes |

### `wake::tests::wake_cli_run_awaits_a_child_inside_the_running_runtime`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert_eq!(out.trim(), "hello");` | `assert_eq!(out.trim(), "hello");` | yes |
| 2 | `assert!(err.contains("boom"), "{err}");` | `assert!(err.contains("boom"), "{err}");` | yes |

### `reply::tests::command_runner_caps_stderr_at_300_chars`

| # | at d1f8e8e (parent) | at 9dc83ff (wg-17) | same |
|---|---|---|---|
| 1 | `assert!(` | `assert!(` | yes |

## The suite at both commits

Each commit got the same commands, in this order: `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test --workspace --no-fail-fast`. wg-17 ran in this worktree. The parent ran in a detached worktree at `.bee/tmp/wg17t-parent`, removed afterwards (`git worktree remove`, then `prune`).

- clippy: exit 0 at both.
- test: exit 0 at both. 0 failed at both.
- The 11 tests, and `command_runner_caps_stderr_at_300_chars`, report `ok` at both commits.
- The 3 unit tests marked ignored have the same names at both commits: `mcp::tests::route_token_ingress_child`, `paseo::tests::real_host_detects_a_paseo_cli` and `paseo::tests::real_paseo_cli_lists_workspaces_and_leaders`. The 4th ignored test is in `bee_verdict_store` at both commits.

Counts per binary, as passed/failed/ignored:

| binary | parent p/f/i | wg-17 p/f/i | equal |
|---|---|---|---|
| `doc waggledance_core` | 0/0/0 | 0/0/0 | yes |
| `tests/bee_acceptance_trust.rs bee_acceptance_trust` | 11/0/0 | 11/0/0 | yes |
| `tests/bee_global_config_cli.rs bee_global_config_cli` | 12/0/0 | 12/0/0 | yes |
| `tests/bee_result_fixtures.rs bee_result_fixtures` | 20/0/0 | 20/0/0 | yes |
| `tests/bee_verdict_fixtures.rs bee_verdict_fixtures` | 21/0/0 | 21/0/0 | yes |
| `tests/bee_verdict_store.rs bee_verdict_store` | 3/0/1 | 3/0/1 | yes |
| `tests/bee_wg14_recheck.rs bee_wg14_recheck` | absent | 10/0/0 | NO |
| `tests/e2e_daemon.rs e2e_daemon` | 7/0/0 | 7/0/0 | yes |
| `tests/release_check.rs release_check` | 1/0/0 | 1/0/0 | yes |
| `tests/worktree_ledger_surfaces.rs worktree_ledger_surfaces` | 4/0/0 | 4/0/0 | yes |
| `unittests waggledance` | 938/0/3 | 938/0/3 | yes |
| `unittests waggledance_core` | 643/0/0 | 643/0/0 | yes |
| `unittests xtask` | 6/0/0 | 6/0/0 | yes |

All binaries: the parent ran 12, with 1666 passed, 0 failed and 4 ignored. wg-17 ran 13, with 1676 passed, 0 failed and 4 ignored. The only gap is `tests/bee_wg14_recheck.rs` (10 passed). It is not in wg-17's diff. When the wg-17 run happened, the file sat untracked in this worktree. Sibling cell wg-14r then committed it as `7bcd269`, on top of `9dc83ff`. The 12 binaries that exist at both commits have equal passed, failed and ignored counts.

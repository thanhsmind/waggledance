# wg-15t — Every Unix-only test use is gated; the Linux suite is unchanged

- Checked at: `3ac7752c29215e82a58a21bc7adf8b3ce5521065` (wg-15's commit), against baseline `54700de`.
- Search: `rg -n 'std::os::unix|PermissionsExt|OpenOptionsExt|CommandExt|symlink|from_mode' crates/`. Hits that sit only in doc or line comments (`paths_boundary.rs` lines 13, 134, 144, 159, 168, 240) and test names that only contain the word `symlink` are not code uses and are left out.
- Read without the implementer's reasoning: only the code at each hit and `git diff 54700de 3ac7752`.

## Locations and the gate found

"Enclosing item" is the nearest item or block that carries a `cfg`. Every row is inside `#[cfg(test)]` unless marked prod.

| File:line | Use | Nearest enclosing item | Gate found |
|---|---|---|---|
| crates/waggledance-core/src/config.rs:870 | `OpenOptionsExt` (prod) | `pub fn write_owner_only` (867) | `#[cfg(unix)]`; `#[cfg(not(unix))]` twin at 880 |
| crates/waggledance-core/src/config.rs:1686, 1696, 1701 | `PermissionsExt`, `from_mode` | `fn a_save_that_cannot_write_reports_the_failure` (1683) | `#[cfg(unix)]` |
| crates/waggledance-core/src/config.rs:1815 | `PermissionsExt` | `fn credential_file_is_created_owner_only_on_unix` (1812) | `#[cfg(unix)]` |
| crates/waggledance-core/src/bee_verdict.rs:1553 | `symlink` | `fn parent_absolute_and_symlink_escapes_are_unverified` (1547) | `#[cfg(unix)]` (added by wg-15) |
| crates/waggledance-core/src/process.rs:11 | `unix::process::CommandExt` (prod) | block in `fn apply_detach` (9) | `#[cfg(unix)]`; line 29 uses the Windows `CommandExt` under `#[cfg(windows)]` |
| crates/waggledance-core/src/agent_usage.rs:1236 | `symlink` | `fn project_for_folds_worktrees_follows_symlinks_and_picks_the_longest_root` (1228) | `#[cfg(unix)]` (added by wg-15) |
| crates/waggledance-core/src/agent_usage.rs:1263 | `symlink` | `fn paseo_project_roots_keeps_live_projects_and_needs_the_store` (1255) | `#[cfg(unix)]` (added by wg-15) |
| crates/waggledance-core/src/bee_upgrade.rs:535 | `PermissionsExt` (prod) | block in `fn is_executable` (533) | `#[cfg(unix)]`; `#[cfg(not(unix))]` block at 539 |
| crates/waggledance-core/src/bee_upgrade.rs:605, 661, 760, 1223 | `PermissionsExt`, `from_mode` | `mod tests` (601) | `#[cfg(all(test, unix))]` |
| crates/waggledance-core/src/paths_boundary.rs:362, 369 | `symlink` | `fn symlink_planted_in_allowed_root_pointing_outside_is_refused` (359) | `#[cfg(unix)]` |
| crates/waggledance/src/verification.rs:1259, 1264 | `PermissionsExt`, `from_mode` | `fn fake_bee` (1257) | `#[cfg(unix)]`; each caller (1268, 1289, 1298, 1312) is `#[cfg(unix)]` |
| crates/waggledance/src/upkeep.rs:2688, 2695 | `PermissionsExt`, `from_mode` | `mod real_script` (2685) | `#[cfg(unix)]`; outside callers at 2579, 2588 sit in `mod real_git`, `#[cfg(unix)]` (2506) |
| crates/waggledance/src/setup.rs:283, 284 | `PermissionsExt`, `from_mode` (prod) | `fn make_executable` (281) | `#[cfg(unix)]`; `#[cfg(not(unix))]` twin at 288 |
| crates/waggledance/src/setup.rs:824 | `PermissionsExt` | `fn mode` (822) | `#[cfg(unix)]`; callers at 836, 867, 893 each `#[cfg(unix)]` |
| crates/waggledance/src/paseo.rs:1162 | `OpenOptionsExt` (prod) | block in `PromptFile::write` (1160) | `#[cfg(unix)]` |
| crates/waggledance/src/paseo.rs:2272, 2296 | `PermissionsExt`, `from_mode` | `async fn cli_parses_stdout_only_and_names_unparsable_output` (2269) | `#[cfg(unix)]` |
| crates/waggledance/src/paseo.rs:2379, 2382 | `PermissionsExt`, `from_mode` | `fn script` (2377) | `#[cfg(unix)]`; `LISTS` (2373) and every caller (2411, 2477, 2502, 2526, 2559, 2766, 2840, 2889, 2920) are `#[cfg(unix)]` |
| crates/waggledance/src/paseo.rs:2402 | `symlink` | `fn npm_cli` (2394) | `#[cfg(unix)]`; callers at 2411, 2477 are `#[cfg(unix)]` |
| crates/waggledance/src/mcp.rs:7434, 7446 | `PermissionsExt`, `from_mode` | `fn mcp_fetch_refuses_a_request_id_with_a_semicolon_or_space_before_spawning` (7431) | `#[cfg(unix)]` (added by wg-15) |
| crates/waggledance/src/doctor.rs:502 | `PermissionsExt` (prod) | block in `fn hook_bin_state` (500) | `#[cfg(unix)]` |
| crates/waggledance/src/doctor.rs:1981, 1982, 1984 | `PermissionsExt`, `from_mode` | block in `fn hook_bin_state_reads_the_file_mode` (1979) | `#[cfg(unix)]` |
| crates/waggledance/src/doctor.rs:2024, 2025 | `PermissionsExt`, `from_mode` | block in `fn project_with_bee_dir` (2022) | `#[cfg(unix)]` |
| crates/waggledance/src/agent_cli.rs:1044, 1058 | `PermissionsExt`, `from_mode` | `fn permit_rig` (1042) | `#[cfg(unix)]` (added by wg-15); callers at 1100, 1124 `#[cfg(unix)]` (added by wg-15) |
| crates/waggledance/tests/e2e_daemon.rs:313, 327 | `PermissionsExt`, `from_mode` | `fn upkeep_run_probes_a_real_bee_script_and_status_names_the_tick` (310) | `#[cfg(unix)]` |
| crates/waggledance/tests/bee_global_config_cli.rs:328, 329 | `PermissionsExt`, `from_mode` | `fn stub_project` (321) | `#[cfg(unix)]` (added by wg-15); `EXPLAIN_STUB`, `FAILING_STUB`, `explain_rows` and the callers at 352, 388, 443 are `#[cfg(unix)]` (added by wg-15) |

Result: no use above compiles on Windows without a gate. Every gated helper's callers checked here are also gated, so no Windows build loses an item that a non-gated caller still names. That caller check covers only the helpers in this table.

## wg-15's diff touches only test code

`git diff 54700de 3ac7752 -- crates/` adds 15 lines and removes none. Each added line is a `#[cfg(unix)]` attribute:

- `agent_usage.rs` 1228, 1255: inside `mod tests` behind `#[cfg(test)]` (924).
- `bee_verdict.rs` 1547: inside `mod tests` behind `#[cfg(test)]` (855).
- `agent_cli.rs` 1042, 1074, 1100, 1124: inside `mod tests` behind `#[cfg(test)]` (753).
- `mcp.rs` 7431: inside `mod tests` behind `#[cfg(test)]` (3092).
- `tests/bee_global_config_cli.rs` 321, 339, 341, 344, 352, 388, 443: an integration test file under `tests/`.

The only other file in the diff is `docs/history/wd-goal-verification/plan.md`. wg-15 changes no production code.

## Linux suite against the 54700de baseline

Command (run at `3ac7752`, exit 0):

```
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo clippy --workspace --all-targets -- -D warnings && PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test --workspace --no-fail-fast
```

Clippy reported no warnings or errors. Summing the 11 `test result:` lines gives:

| | passed | failed | ignored |
|---|---|---|---|
| baseline 54700de | 1651 | 0 | 4 |
| 3ac7752 (this run) | 1651 | 0 | 4 |

The counts match, so on Linux no test was dropped by the new gates.

## What this does not prove

Windows cannot be compiled on this host because it has no MinGW C compiler. So this report shows only that the gates are present and that Linux is unchanged. It does not show that the Windows target builds. The final proof is the `test-windows` job in `.github/workflows/ci.yml`. Running it is the leader's job. Windows runtime failures are out of scope.

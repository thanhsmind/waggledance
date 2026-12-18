# wg-19t: check of wg-19 (562d26b against parent 4203b48)

Verdict: wg-19 has no production hunk, removes or weakens no assertion, adds no `#[ignore]` or cfg gate, and the Linux per-binary passed/failed/ignored counts are equal at 562d26b and 4203b48. I did not read the implementer's reasoning.

Windows cannot be compiled or run on this Linux host. This check shows that wg-19 keeps every assertion and leaves Linux unchanged. It does not show that the 15 targets pass on Windows; only CI test-windows at the pushed SHA can show that.

## 1. Hunk check

| file | hunk | location | verdict |
|---|---|---|---|
| crates/waggledance-core/src/bee.rs | @@ -11674 (adds an escaped copy of the path, splices it into the state.json literal) | inside `#[cfg(test)] mod tests`, which spans lines 4873..11976 | test only |
| crates/waggledance-core/src/worktree_ledger.rs | @@ -297 (new `plain_canonical` helper) | inside `#[cfg(test)] mod tests`, which spans lines 207..479 | test only |
| crates/waggledance-core/src/worktree_ledger.rs | @@ -352 (`fleet()` uses `plain_canonical`) | same module | test only |
| crates/waggledance-core/src/worktree_ledger.rs | @@ -447 (`a_repo_without_linked_worktrees_has_an_empty_ledger` uses `plain_canonical`) | same module | test only |
| .gitattributes | appends `crates/waggledance-core/tests/fixtures/** -text` after line 9 | after `# BEE:END` (block spans lines 1..9) | outside the bee block |

The other three files changed are integration tests under `tests/`: bee_verdict_fixtures.rs, worktree_ledger_surfaces.rs and bee_global_config_cli.rs.

`git show 562d26b | rg '^[-+].*(assert|#\[ignore|cfg\()'` returns no lines: no added or removed line in the commit contains an assert, an ignore attribute or a cfg attribute. `cfg!(windows)` inside `plain_canonical` is an expression, not an attribute. It picks the path that gets built and never gates a test.

## 2. Assert table

I extracted each test body by brace matching at both revisions (`/tmp/wg19t-tools/asserts.py`) and compared the lines that match `assert!`/`assert_eq!`/`assert_ne!`/`starts_with_path(`/`panic!`, along with each test's attributes.

| test | asserts at parent | asserts at wg-19 | attrs at both | identical |
|---|---|---|---|---|
| bee_verdict_fixtures::bee_verdict_f01_and_f02_are_verified | 3 | 3 | #[test] | yes |
| bee_verdict_fixtures::bee_verdict_x1_and_x2_are_never_verified_and_run_no_payload_command | 3 | 3 | #[test] | yes |
| bee_verdict_fixtures::bee_verdict_every_sample_parses_through_the_wd_reader | 3 | 3 | #[test] | yes |
| bee::tests::state_json_waiting_on_subject_is_scrubbed_of_absolute_paths | 2 | 2 | #[test] | yes |
| worktree_ledger::tests::a_real_git_fleet_yields_each_of_the_four_verdicts | 11 | 11 | #[test] | yes |
| worktree_ledger::tests::only_a_lost_newest_run_is_named_in_the_reason | 5 | 5 | #[test] | yes |
| worktree_ledger::tests::the_main_checkout_never_appears_in_the_ledger | 2 | 2 | #[test] | yes |
| worktree_ledger::tests::a_worktree_whose_directory_is_gone_is_skipped | 2 | 2 | #[test] | yes |
| worktree_ledger::tests::a_repo_without_linked_worktrees_has_an_empty_ledger (also touched) | 1 | 1 | #[test] | yes |
| worktree_ledger_surfaces::one_project_ask_state_carries_a_worktree_row_per_linked_worktree | 7 | 7 | #[test] | yes |
| worktree_ledger_surfaces::the_rollup_counts_unfinished_worktrees_and_promoted_residue_only_as_prunable | 9 | 9 | #[test] | yes |
| worktree_ledger_surfaces::the_supervisor_board_lists_unpromoted_and_orphaned_worktrees_with_a_dispatch_answer | 5 | 5 | #[test] | yes |
| worktree_ledger_surfaces::a_leader_board_carries_no_worktree_list | 2 | 2 | #[test] | yes |
| bee_global_config_cli::path_honours_beehive_dir_then_xdg_then_home_with_empty_as_unset | 8 | 8 | #[test] | 4 changed, none weaker |

The cell names 13 tests in its list. The 14th row, `a_repo_without_linked_worktrees_has_an_empty_ledger`, is included because wg-19 also touched it.

The only assertion lines that changed are the four `starts_with_path` calls in the config test. The expected path changed from `xdg.join("beehive/config.json")` to `xdg.join("beehive").join("config.json")`, and from `home.join(".config/beehive/config.json")` to `home.join(".config").join("beehive").join("config.json")`. On Unix both forms produce the same PathBuf. `starts_with_path` is unchanged and still runs `assert!(line.starts_with(expected.display()))`. The assertion is just as strict as before.

The changed helpers (`request_value`, both `fleet()` and `plain_canonical`) add or remove no assertion. `plain_canonical` returns `fs::canonicalize` unchanged unless `cfg!(windows)` is true and the path carries the `\\?\` prefix.

## 3. The JSON-escape change keeps Unix behavior

`serde_json::to_string(path)[1..len-1]` equals the raw path whenever the path has no `"`, `\` or control character, which holds for every Unix temp path. Unchanged tests confirm it: `state_json_waiting_on_subject_is_scrubbed_of_absolute_paths` and the three bee_verdict_fixtures targets pass at both revisions, with the identical asserts shown above. Each of the 14 tests in the table shows `... ok` once in each log.

## 4. Attribute check

```
$ git check-attr text crates/waggledance-core/tests/fixtures/bee-verdict-v1/fixtures/store/audit/report.md
crates/waggledance-core/tests/fixtures/bee-verdict-v1/fixtures/store/audit/report.md: text: unset
$ git ls-files --eol crates/waggledance-core/tests/fixtures/bee-verdict-v1/fixtures/store/audit/report.md
i/lf    w/lf    attr/-text            	crates/waggledance-core/tests/fixtures/bee-verdict-v1/fixtures/store/audit/report.md
```

## 5. Linux counts at wg-19 and its parent

Each revision ran `cargo clippy --workspace --all-targets -- -D warnings` followed by `cargo test --workspace --no-fail-fast`. The parent ran in a detached worktree at `.bee/tmp/wg19t-parent` with its own target dir; I removed the worktree and the target dir afterwards. wg-19 ran in this worktree at HEAD 562d26b. Clippy exited 0 and the tests exited 0 at both revisions.

binaries parent=13 wg19=13
| binary | parent p/f/i | wg-19 p/f/i | equal |
|---|---|---|---|
| debug/waggledance | 938/0/3 | 938/0/3 | yes |
| debug/bee_acceptance_trust | 11/0/0 | 11/0/0 | yes |
| debug/bee_global_config_cli | 12/0/0 | 12/0/0 | yes |
| debug/bee_verdict_store | 3/0/1 | 3/0/1 | yes |
| debug/bee_wg14_recheck | 10/0/0 | 10/0/0 | yes |
| debug/e2e_daemon | 7/0/0 | 7/0/0 | yes |
| debug/worktree_ledger_surfaces | 4/0/0 | 4/0/0 | yes |
| debug/waggledance_core | 643/0/0 | 643/0/0 | yes |
| debug/bee_result_fixtures | 20/0/0 | 20/0/0 | yes |
| debug/bee_verdict_fixtures | 21/0/0 | 21/0/0 | yes |
| debug/xtask | 6/0/0 | 6/0/0 | yes |
| debug/release_check | 1/0/0 | 1/0/0 | yes |
| doc:waggledance_core | 0/0/0 | 0/0/0 | yes |
| total | 1676/0/4 | 1676/0/4 | yes |
ALL_EQUAL True

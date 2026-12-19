# wg-44t: independent probe of the dot-dot replay guard (wg-44, 02c7cd2) through delivery

Cell: wg-44t. Base: 02c7cd2 (wg-44). Test-only: `crates/waggledance/src/delivery.rs` (`mod tests`). No production code changed, no existing test assertion changed. I read the wg-44 diff, the wg-44t truths and the wg-43t report; not the implementer's report or transcript.

## Rig

The wg-43t rig and its `wg43tp_misreads` helper, unchanged: run 1 in the root (1.0), run 2 at the probed directory (2.0), one real `tick` with `daily_budget_usd = 2`, for OpenCode and then pi. Known means run 2 stores 2.0, spend `Known(3.0)`, upkeep held, no warning. Unknown means run 2 stores NULL, spend `AtLeast(1.0)`, all runs sent, one warning. Every misread is collected, so a mutation shows every red case at once.

Every fixture creates only what it names. The `gone` and `a/b` components never exist, so the kernel cannot walk the `..` and the replay is lexical.

## Every wg-43t case, re-run on 02c7cd2 plus this commit

`wg43tp_every_earlier_{portable,symlink}_{known,unknown}_case_…`, `wg43tp_an_unfollowable_or_foreign_symlink_…`, `wg43tp_a_root_named_with_a_worktree_suffix_…` and the wg-44 implementer's `wg44_a_dot_dot_replay_…`: all ok, for OpenCode and pi.

## New probes, 02c7cd2 plus this commit

Test: `wg44t_a_dot_dot_after_a_missing_component_reads_by_where_it_physically_lands` (unix), table `WG44T_DOT_DOT`. `<tmp>` is the rig dir, `<root>` = `<tmp>/proj-1`.

| Case | Session directory (run 2) | Setup | Expected | OpenCode | pi | Under M1 |
|---|---|---|---|---|---|---|
| DotDotSiblingLink | `<root>/gone/../../proj-1--wt--f` | `proj-1--wt--f` -> `<tmp>/proj-2` | unknown | unknown | unknown | known (red) |
| DotDotSiblingLinkSub | same `/x` | `proj-2/x` exists | unknown | unknown | unknown | known (red) |
| DdSiblingLinkGoneBelow | same `/gone-below` | `gone-below` absent | unknown | unknown | unknown | known (red) |
| DotDotLinkOutWorktree | `<root>/gone/../link-out--wt--g` | -> `<tmp>/proj-2` | unknown | unknown | unknown | known (red) |
| DdLinkOut | `<root>/gone/../link-out` | -> `<tmp>/proj-2` | unknown | unknown | unknown | unknown |
| DdLinkOutSub | same `/x` | `proj-2/x` exists | unknown | unknown | unknown | unknown |
| DdChain | `<root>/gone/../chain-1` | `chain-1` -> `<root>/chain-2` -> `<tmp>/proj-2` | unknown | unknown | unknown | unknown |
| DdChainWorktree | `<root>/gone/../chain-1--wt--c` | `chain-1--wt--c` -> `<root>/chain-2` -> `<tmp>/proj-2` | unknown | unknown | unknown | known (red) |
| DdDangling | `<root>/gone/../dangling` | -> `<tmp>/proj-2/gone` (missing) | unknown | unknown | unknown | unknown |
| DdDanglingWorktree | `<root>/gone/../dangling--wt--d` | -> `<tmp>/proj-2/gone` (missing) | unknown | unknown | unknown | known (red) |
| DdTwoUpLinkOutWorktree | `<root>/a/b/../../link-out--wt--g` | -> `<tmp>/proj-2` | unknown | unknown | unknown | known (red) |
| DdSub | `<root>/gone/../sub` | `sub` real dir | known | known | known | known |
| DdRealWorktreeSub | `<root>/gone/../../proj-1--wt--real/x` | `proj-1--wt--real` real dir, `x` absent | known | known | known | known |
| DdLinkBack | `<root>/gone/../link-back` | -> `<root>/sub` | known | known | known | known |

The first, second and fourth rows reuse the wg-44 implementer's fixtures (their setup matches the brief). The other eleven are new.

## Mutation M1: fold the single-resolve path as before wg-44

In `session_dir_is_local`, `resolve(cwd).and_then(|p| resolve(&p))` became `resolve(cwd)`. Command: `TMPDIR=/var/tmp cargo test -p waggledance --bin waggledance -- wg38t2 wg40t wg41t wg42t wg43t wg44`. Result: `31 passed; 2 failed`.

```
wg44_a_dot_dot_replay_that_lands_on_a_symlink_into_another_project_stores_null ... FAILED
wg44t_a_dot_dot_after_a_missing_component_reads_by_where_it_physically_lands ... FAILED
  opencode/pi DotDotSiblingLink, DotDotSiblingLinkSub, DdSiblingLinkGoneBelow,
  DotDotLinkOutWorktree, DdChainWorktree, DdDanglingWorktree, DdTwoUpLinkOutWorktree:
  known=true, expected false
```

Every wg-38t2…wg-43t test stayed green under M1, so no earlier case depends on the second resolve. Restored with `git checkout -- crates/waggledance-core/src/agent_usage.rs` before the commit.

Why the non-`--wt--` link cases (DdLinkOut, DdChain, DdDangling) stay unknown under M1: the final `resolve(&folded)` already follows a link whose name the fold leaves unchanged. The second resolve is needed only when the replay lands on a `--wt--` name, because folding that name would otherwise hide the link.

## Defects

None against the wg-44 truths.

## Verify

`cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings && cargo test -p waggledance delivery::` with `TMPDIR=/var/tmp`, exit 0: `test result: ok. 230 passed; 0 failed; 1 ignored` (the ignored test already existed).

## Scope notes

Not touched: production code, `docs/knowledge` (test-only cell, nothing new about the guard's why), real transcripts, daemon, registry, queue, Paseo.

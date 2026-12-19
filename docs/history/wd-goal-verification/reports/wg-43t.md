# wg-43t: independent probe of the physical-location session directory guard (wg-43, 2adcc95) through delivery

Cell: wg-43t. Base: 2adcc95 (wg-43). Test-only: `crates/waggledance/src/delivery.rs` (`mod tests`). No production code changed, no existing test assertion changed. I read the wg-43 diff, the wg-43 truths and the wg-42t report; not the implementer's report or transcript.

## Rig

The wg38t2 rig, unchanged: run 1 ends in the first directory (1.0), run 2 ends at the probed directory (2.0), one real `tick` with `daily_budget_usd = 2`. Each case runs for OpenCode and then for pi.

- **known**: run 2 stores 2.0, spend `Known(3.0)`, upkeep held, no warning (`assert_local`).
- **unknown**: run 2 stores NULL, spend `AtLeast(1.0)`, all runs sent, one warning (`assert_foreign`).

New helper `wg43tp_misreads(first, cases)`: it runs every case for both runners and collects each known/unknown misread rather than panicking at the first one. When a case reads the expected way, it also runs the full `assert_local` or `assert_foreign`. So a mutation shows every red case in one run.

## Every earlier table, re-run on 2adcc95 plus this commit

Tests: `wg43tp_every_earlier_portable_{known,unknown}_case_…` and `wg43tp_every_earlier_symlink_{known,unknown}_case_…`. Results: 61 cases × 2 runners, all green.

| Source | Known (OpenCode and pi) | Unknown (OpenCode and pi) |
|---|---|---|
| wg-38t2 | Root, Subdir, Worktree, WorktreeSubdir, Gone, GoneWorktree, LinkToRoot, LinkedRootReal, LinkedRootWorktree, LinkedRootGone | OtherProject, Sibling, Elsewhere, DotDotGone |
| wg-40t | LinkedRootGoneWorktree, DotDotInside, LinkInDotDotGone | DotDotDeeper, LinkedRootDotDot, LinkOutDotDotGone, LinkOutDotDotProject, LinkOut, LinkOutGone, Relative, Empty |
| wg-41t | RootSlash, SubdirSlash, WorktreeSlash, InsideNestedRoot, LinkedRootGoneWorktreeBare, LinkedRootGoneSlash | OtherProjectSlash, InOuterProject, LinkOutSlash, RelativeIntoRoot, LinkOutWorktree, LinkOutWorktreeGone (D-41t-1) |
| wg-42t | DoubleWorktree, DoubleWorktreeGone, WorktreeInWorktree, NestedInsideRoot (O-41t-1, limit), ChainBackInWorktree(+Gone), LinkInWorktree(+Gone), LinkBackInWorktree(+Gone) | DoubleWorktreeOfOther, DoubleWorktreeOtherFirst, WorktreeInOtherWorktree, ChainOut(+Gone), ChainOutWorktree(+Gone), ChainViaOutsideWorktree(+Gone) |
| wg-43 (the implementer's own cases, re-run) | — | SiblingWorktreeLink, SiblingWorktreeLinkSub, DanglingLink, DanglingLinkSub, LoopLink |

## New probes, 2adcc95 plus this commit

| Session directory (run 2) | Path | Expected | OpenCode | pi |
|---|---|---|---|---|
| sibling `--wt--` symlink, removed below | `<tmp>/proj-1--wt--f/gone` (-> `<tmp>/proj-2`) | unknown | unknown | unknown |
| dangling sibling `--wt--` symlink | `<tmp>/proj-1--wt--g` (-> `<tmp>/nowhere`), and `/x` | unknown | unknown | unknown |
| dangling symlink inside the root, target in the root | `<root>/dangling-in` (-> `<root>/missing`), and `/y` | unknown | unknown | unknown |
| unreadable target | `<root>/unreadable` (-> `<root>/locked/inner`, `locked` mode 000) | unknown | unknown | unknown |
| loop inside the root, below | `<root>/loop-a/z` | unknown | unknown | unknown |
| loop through a sibling `--wt--` name | `<tmp>/proj-1--wt--l/x` (`proj-1--wt--l` <-> `<tmp>/hop-l`) | unknown | unknown | unknown |
| bare removed `link-out--wt--f` | `<root>/link-out--wt--f` absent, link-out -> proj-2 | unknown | unknown | unknown |
| removed plain dir | `<root>/removed`, `<root>/removed/z` | known | known | known |
| root named `<tmp>/proj-1--wt--a` | the root itself, `/sub`, `/gone`, `/sub--wt--x` | known | known | known |
| same root, double-suffix sibling | `<tmp>/proj-1--wt--a--wt--b` | unknown | unknown | unknown |
| same root, old root and peer worktree | `<tmp>/proj-1`, `<tmp>/proj-1--wt--b` | unknown | unknown | unknown |

Tests: `wg43tp_an_unfollowable_or_foreign_symlink_stores_null_and_a_removed_plain_dir_keeps_its_cost` (unix) and `wg43tp_a_root_named_with_a_worktree_suffix_reads_by_physical_location` (every platform; in it run 1 is also in the `--wt--` root). All tests ran on Linux, as a non-root user. As root, the mode-000 directory is still readable, so `UnreadableLink` turns into a dangling-link probe. It reads unknown either way.

## Mutations (each restored with `git checkout -- crates/waggledance-core/src/agent_usage.rs`, not committed)

Command for each: `TMPDIR=/var/tmp cargo test -p waggledance -- wg38t2 wg40t wg41t wg42t wg43t`. The wg43tp table tests list every misread case. The older tests stop at their first red.

**M1: restore the fold-first branch.** Added `|| resolve(&fold_worktree(cwd)).is_some_and(|p| p.starts_with(canonical_root))` after the final check. `28 passed; 3 failed`:

```
wg43t_a_sibling_worktree_symlink_or_an_unfollowable_symlink_stores_null ... FAILED   (opencode SiblingWorktreeLink)
wg43tp_an_unfollowable_or_foreign_symlink_stores_null_and_a_removed_plain_dir_keeps_its_cost ... FAILED
    opencode/pi SiblingWorktreeLinkGone: known=true, expected false
wg43tp_every_earlier_symlink_unknown_case_reads_the_same_for_opencode_and_pi ... FAILED
    opencode/pi SiblingWorktreeLink, SiblingWorktreeLinkSub: known=true, expected false
```

Under M1 the dangling and looping sibling `--wt--` cases stay unknown. The reason: `resolve(cwd)` returning `None` already returns `false` before the restored branch runs.

**M2: let resolve climb past a dangling symlink.** In `resolve`, `Ok(_) => return None` became `Ok(_) => {}`. `28 passed; 3 failed`:

```
opencode/pi DanglingSiblingWorktree, DanglingSiblingWorktreeSub, DanglingInsideRoot, DanglingInsideRootSub,
DanglingLink, DanglingLinkSub: known=true, expected false
(plus wg43t_a_sibling_worktree_symlink_or_an_unfollowable_symlink_stores_null: opencode DanglingLink)
```

**M2b: `resolve` exactly as before wg-43**, where every canonicalize error climbs. `28 passed; 3 failed`. The M2 cases fail, plus `LoopLink`, `LoopLinkSub`, `LoopSiblingWorktree` and `UnreadableLink` (known=true, expected false) for both runners.

## Defects

None against the wg-43 truths.

## Findings (not defects; for the leader)

- **F-43t-1: truth 4 and the kept D-41t-1 test disagree in their wording.** Truth 4 says the guard "accepts resolve(cwd) under the canonical root or resolve(fold_worktree(resolve(cwd))) under it". Read that way, an existing real directory `<root>/link-out--wt--f` (link-out -> proj-2) would count as known. The code requires the resolved path, folded below the root, to resolve under the root again. So this case reads unknown, which matches the unchanged wg-41t assertion (`LinkOutWorktree`, D-41t-1). Repro: `wg41t_both(SessionDir::LinkOutWorktree, false)` passes on 2adcc95. The code follows the kept test; the truth text overstates the "or".
- **F-43t-2: double suffix on a `--wt--` root reads unknown (limit).** With proj-1 registered at `<tmp>/proj-1--wt--a`, the session `<tmp>/proj-1--wt--a--wt--b` reads unknown. Under git's naming it is a worktree of that root. Physically it is a sibling, and `fold_worktree` cuts at the first `--wt--`, so the conservative reading holds. Repro: `WtRootDoubled` in `wg43tp_a_root_named_with_a_worktree_suffix_reads_by_physical_location`.

## Verify

`cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings && cargo test -p waggledance delivery::` with `TMPDIR=/var/tmp`, exit 0: `test result: ok. 228 passed; 0 failed; 1 ignored` (the ignored test already existed).

## Scope notes

Not touched: production code, `docs/knowledge`, real transcripts, daemon, registry, queue, Paseo.

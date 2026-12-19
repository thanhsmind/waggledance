# wg-41t: independent probe of the resolved-only session directory guard (wg-41, efab2a1) through delivery

Cell: wg-41t. Base: efab2a1 (wg-41). Test-only. The change is in `crates/waggledance/src/delivery.rs` (`mod tests`). No production code changed and no existing test assertion changed. I read the wg-41 diff, the wg-41 truths and the wg-38t2 and wg-40t reports. I did not read the implementer's report or transcript.

## Rig

The rig is the wg38t2 one, unchanged: `wg38t2_opencode` / `wg38t2_pi` end run 1 in the project root (1.0) and run 2 at the probed directory (2.0). Then one real `tick` runs with `daily_budget_usd = 2`.

- **known** (`assert_local`): run 2 stores 2.0, spend `Known(3.0)`, upkeep held, no "not enforced" warning.
- **unknown** (`assert_foreign`): run 2 stores NULL, spend `AtLeast(1.0)`, all runs sent, one warning.

New helpers: `register_proj_2(r, root)` re-registers proj-2 at another root, and `wg41t_both(dir, local)` runs one directory for OpenCode and then pi.

## Earlier cases re-run (wg-38t2 and wg-40t tables), efab2a1 + this commit

Every row in both tables now runs for OpenCode **and** pi, through `wg38t2_*`, `wg40t_*` and the committed `wg40t_repro`. All of them read as the wg-41 truths say:

| Case | Expected | OpenCode | pi |
|---|---|---|---|
| other project, prefix sibling, `/elsewhere` | unknown | unknown | unknown |
| subdir, `--wt--` worktree, worktree subdir | known | known | known |
| removed dir, removed worktree, symlink to the root, real path under a symlink-registered root | known | known | known |
| worktree / removed dir / removed worktree `/x` of a symlink-registered root (D-38t2-1, -2) | known | known | known |
| `..` staying inside, `..` through a link that stays inside | known | known | known |
| removed `..` into proj-2, deeper `..`, `..` from the symlinked root, `link-out/../y`, `link-out/../proj-2/removed` (D-38t2-3) | unknown | unknown | unknown |
| relative `crates/x`, empty | unknown | unknown | unknown |
| `<root>/link-out/x` and `<root>/link-out/gone`, `link-out` → proj-2 (D-40t-1) | unknown | unknown | unknown |

## New probes (leader list), efab2a1 + this commit

| Session directory (run 2) | Path | Expected | OpenCode | pi | Committed in |
|---|---|---|---|---|---|
| root with trailing slash (control) | `<root>/` | known | known | known | `wg41t_a_trailing_slash_or_a_root_nested_in_another_project_keeps_its_cost` |
| subdir with trailing slash | `<root>/crates/x/` | known | known | known | same |
| worktree with trailing slash | `<tmp>/proj-1--wt--feat/` | known | known | known | same |
| root nested in another project; session in own root | proj-2 registered at `<tmp>`; `<root>/x` | known | known | known | same |
| plain root (control) | `<root>` | known | known | known | same |
| other project with trailing slash | `<tmp>/proj-2/` | unknown | unknown | unknown | `wg41t_a_trailing_slash_or_the_outer_project_of_a_nested_root_stores_null` |
| outer project of a nested root | proj-2 registered at `<tmp>`; `<tmp>/proj-2/x` | unknown | unknown | unknown | same |
| removed worktree of a symlink-registered root (bare) | `<tmp>/proj-1-link--wt--gone` | known | known | known | `wg41t_a_removed_worktree_or_a_slashed_removed_dir_of_a_symlinked_root_keeps_its_cost` |
| removed dir under a symlink-registered root, trailing slash | `<tmp>/proj-1-link/removed/` | known | known | known | same |
| symlink out of the root, trailing slash | `<root>/link-out/x/` | unknown | unknown | unknown | `wg41t_a_slashed_symlink_inside_the_root_into_another_project_stores_null` |
| relative cwd that resolves into the root from any process cwd | `../`×64 + `<root without leading />/x` | unknown | unknown | unknown | `wg41t_a_relative_session_directory_that_resolves_into_the_root_stores_null` |
| **worktree named after a symlink inside the root that points out** | `<root>/link-out--wt--f` (exists) | unknown | **known** | **known** | not committed: D-41t-1 |
| same, removed | `<root>/link-out--wt--f/x` | unknown | **known** | **known** | not committed: D-41t-1 |
| nested project inside the root | proj-2 registered at `<root>/nested`; `<root>/nested/x` | known (wg-41 truth: under the canonical root) | known | known | not committed: observation O-41t-1 |

The symlink, `..` and relative-into-root probes are `#[cfg(unix)]`. The trailing-slash and nested-root probes run on every platform. All ran on Linux only.

I added the relative-into-root probe because mutation M3 (below) survived the existing `crates/x` probe. That path resolves against the test process's working directory, which is outside the tempdir root, so the probe could not tell whether `is_absolute` was checked. With 64 `..` and then the absolute root spelling, the path lands in the root from any working directory. This covers the wg-41 truth "regardless of the daemon's working directory".

## Mutations (each restored with `git checkout HEAD -- crates/waggledance-core/src/agent_usage.rs`, none committed)

Command: `TMPDIR=/var/tmp cargo test -p waggledance -- wg38t2 wg40t wg41t`. Each loop stops at its first failing case.

| Mutation | Red |
|---|---|
| M1 restore the raw-spelling branch (`git checkout efab2a1^ -- agent_usage.rs`) | `wg40t_repro_a_symlink_inside_the_root_into_another_project_stores_null` (opencode LinkOut: left Some(2.0), right None), `wg41t_a_slashed_symlink_inside_the_root_into_another_project_stores_null` (opencode LinkOutSlash: Some(2.0) vs None). 14 passed, 2 failed |
| M2 drop the `resolve(&fold_worktree(cwd))` branch | `wg38t2_repro_a_worktree_of_a_symlinked_root_keeps_its_cost` (pi LinkedRootWorktree: None vs Some(2.0)), `wg40t_a_symlinked_root_or_a_dot_dot_spelling_that_stays_in_the_project_keeps_its_cost` (opencode LinkedRootWorktree), `wg41t_a_removed_worktree_or_a_slashed_removed_dir_of_a_symlinked_root_keeps_its_cost` (opencode LinkedRootGoneWorktreeBare). 13 passed, 3 failed |
| M3 replace `cwd.is_absolute()` with `true` | before the new probe: nothing red (16 passed). After it: `wg41t_a_relative_session_directory_that_resolves_into_the_root_stores_null` (opencode RelativeIntoRoot: Some(2.0) vs None). 16 passed, 1 failed |

## Defects

Neither entry is committed as a failing or ignored test.

### D-41t-1: a worktree named after a symlink inside the root that points out reads known

Setup: the root is `<tmp>/proj-1`, registered by its real path, and `<root>/link-out` is a symlink to `<tmp>/proj-2`. Run 2's cwd is `<root>/link-out--wt--f`. That is a real directory inside proj-1, and by the `--wt--` convention it is a worktree of `<root>/link-out`, which is proj-2. The `/x` variant does not exist.

- After efab2a1 it reads **known** for both providers and both variants: `stored=Some(2.0) before=Known(3.0) warn=0`.
- Cause: the first branch `fold_worktree(&resolve(cwd))` resolves first and folds afterwards, so it yields `<canonical root>/link-out`. That path is under the root lexically, and the symlink in it is never followed. The second branch, `resolve(&fold_worktree(cwd))`, does reject it correctly (it lands on `<tmp>/proj-2`).
- Fix guess, run but not committed: `resolve(&fold_worktree(&resolve(cwd)))` in the first branch. With it the repro below passes, and every wg38t2, wg40t and wg41t test stays green (18 passed). I did not run the agent_usage unit tests on it.
- Severity: an over-count, but it needs a `--wt--` directory inside a project that is named after a symlink in that project pointing at another project. I have no proof this happens in practice. You could argue the directory is physically inside proj-1, but the cell truth says unknown, and I hold to that.

Repro: on top of this commit, `git apply` the patch below, then run `TMPDIR=/var/tmp cargo test -p waggledance wg41t_repro`.

```
---- delivery::tests::wg41t_repro_a_worktree_named_after_a_symlink_out_of_the_root_stores_null stdout ----
assertion `left == right` failed: opencode LinkOutWorktree
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1053 filtered out
```

```diff
--- a/crates/waggledance/src/delivery.rs
+++ b/crates/waggledance/src/delivery.rs
@@ -7714,6 +7714,10 @@
         InOuterProject,
         #[cfg(unix)]
         RelativeIntoRoot,
+        #[cfg(unix)]
+        LinkOutWorktree,
+        #[cfg(unix)]
+        LinkOutWorktreeGone,
         Relative,
         Empty,
     }
@@ -7847,6 +7851,16 @@
                 (base.join("proj-2").join("x"), true)
             }
             #[cfg(unix)]
+            SessionDir::LinkOutWorktree => {
+                link_inside(r, "link-out", &base.join("proj-2"));
+                (root.join("link-out--wt--f"), true)
+            }
+            #[cfg(unix)]
+            SessionDir::LinkOutWorktreeGone => {
+                link_inside(r, "link-out", &base.join("proj-2"));
+                (root.join("link-out--wt--f").join("x"), false)
+            }
+            #[cfg(unix)]
             SessionDir::RelativeIntoRoot => {
                 let up: PathBuf = std::iter::repeat_n("..", 64).collect();
                 (up.join(root.strip_prefix("/").unwrap()).join("x"), true)
@@ -8158,6 +8172,14 @@
         wg41t_both(SessionDir::RelativeIntoRoot, false).await;
     }
 
+    #[cfg(unix)]
+    #[tokio::test]
+    async fn wg41t_repro_a_worktree_named_after_a_symlink_out_of_the_root_stores_null() {
+        for at_dir in [SessionDir::LinkOutWorktree, SessionDir::LinkOutWorktreeGone] {
+            wg41t_both(at_dir, false).await;
+        }
+    }
+
     const CORR_P: &str = "corr-P";
     const P_TASK: &str = "build the parent goal";
     const F_TEXT: &str = "follow up on the parent goal";
```

### O-41t-1 (observation, not a defect against the wg-41 truths): a nested project inside the root counts as the outer project's

If proj-2 is registered at `<root>/nested`, a proj-1 run whose session sits in `<root>/nested/x` reads **known** for proj-1 (both providers). This follows from the wg-41 truth "local when … starts with the canonical root". The guard knows nothing about other registered roots. Whether a session in a nested project should count for the outer project is a product question that no truth here answers. The reverse case holds: proj-1 nested in proj-2, with the session in proj-2's area outside proj-1, reads unknown, which is correct.

## Verify

`cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings && cargo test -p waggledance delivery::`, run with `TMPDIR=/var/tmp`, exited 0: `test result: ok. 214 passed; 0 failed; 1 ignored` (the ignored test already existed).

## Scope notes

- Not touched: production code, `docs/knowledge` (not in the cell's files), real transcripts, the daemon, the registry, the queue and Paseo.

# wg-40t: independent probe of the resolved session directory guard (wg-40, 0bfca97) through delivery

Cell: wg-40t. Base: 0bfca97 (wg-40). Test-only. The change is in `crates/waggledance/src/delivery.rs` (`mod tests`). No production code changed. I read the wg-40 diff and the cell truths. I did not read the implementer's report or transcript. No existing test assertion was changed.

## Rig

The probes reuse the wg38t2 rig unchanged: `wg38t2_opencode` / `wg38t2_pi` drive a file-backed registry through a first `Delivery` that ends two runs (run 1 in the project root with 1.0, run 2 at the probed directory with 2.0), then one real `tick` of a second `Delivery` with `daily_budget_usd = 2`.

- **Local** (`assert_local`): run 2 stores 2.0, spend `Known(3.0)`, upkeep held with `daily_budget_usd = 2 reached (3 spent today)`, no "not enforced" warning.
- **Foreign** (`assert_foreign`): run 2 stores NULL, spend `AtLeast(1.0)`, every queued run sent, warning logged once.

New `SessionDir` variants and a `link_inside(r, name, target)` helper that puts a symlink at `<root>/<name>`.

## Probes and results (0bfca97 + this commit), each for OpenCode and pi

| Session directory (run 2) | Path | Expected (wg-40 truths) | OpenCode | pi |
|---|---|---|---|---|
| worktree of a symlink-registered root | `<tmp>/proj-1-link--wt--feat` (exists) | known | known | known |
| removed dir under a symlink-registered root | `<tmp>/proj-1-link/removed` | known | known | known |
| removed worktree of a symlink-registered root | `<tmp>/proj-1-link--wt--gone/x` | known | known | known |
| `..` that stays in the project | `<root>/gone/../kept` | known | known | known |
| `..` through a symlink inside the root that stays in it | `<root>/link-in/../y`, `link-in` → `<root>/sub`, `y` absent | known | known | known |
| removed `..` into another project | `<root>/../proj-2/removed` | unknown | unknown | unknown |
| deeper `..` through a removed dir | `<root>/gone/../../proj-2/removed` | unknown | unknown | unknown |
| `..` from a symlink-registered root | `<tmp>/proj-1-link/../proj-2/removed` | unknown | unknown | unknown |
| `..` through a symlink inside the root that leaves the project (leader probe 2) | `<root>/link-out/../y`, `link-out` → `<tmp>/proj-2`, `y` absent | unknown | unknown | unknown |
| same, landing in another project | `<root>/link-out/../proj-2/removed` | unknown | unknown | unknown |
| relative cwd (leader probe 3) | `crates/x` | unknown | unknown | unknown |
| empty cwd (leader probe 3) | `` | unknown | unknown | unknown |
| **symlink inside the root into another project (leader probe 1)** | `<root>/link-out/x`, `link-out` → `<tmp>/proj-2`, exists | see D-40t-1 | **known** | **known** |
| same, removed | `<root>/link-out/gone` | see D-40t-1 | **known** | **known** |

Committed tests (all pass):

- `wg40t_a_symlinked_root_or_a_dot_dot_spelling_that_stays_in_the_project_keeps_its_cost` (`#[cfg(unix)]`, opencode and pi)
- `wg40t_a_dot_dot_spelling_that_really_leaves_the_project_stores_null` (`#[cfg(unix)]`, opencode and pi)
- `wg40t_a_relative_or_empty_session_directory_stores_null` (all platforms, opencode and pi)

Between them these run the three wg-40 repro directories (`LinkedRootWorktree`, `LinkedRootGone`, `DotDotGone`) for both providers. The wg38t2 repro tests ran them for one provider each.

`<root>/link-out/../y` reads unknown because `resolve` canonicalizes `<root>/link-out/..`, which the kernel resolves physically to `<tmp>`. So the path becomes `<tmp>/y`, and the second branch is closed because of the `..`. This is the truth "a ..-spelled path through a symlink inside the root that really leaves the project reads unknown".

A relative cwd is resolved against the process working directory (the daemon's, in production). Here that is the crate directory, outside the tempdir root, so it reads unknown. This is a guess I did not run: a daemon started inside a project root would read a relative `.` session as local to that project. A runner is not expected to record a relative cwd.

## Mutations (each restored with `git checkout -- crates/waggledance-core/src/agent_usage.rs`, none committed)

Command: `TMPDIR=/var/tmp cargo test -p waggledance -- wg40t wg38t2`. Each loop stops at its first failing case.

| Mutation in `session_dir_is_local` | Red |
|---|---|
| M1 drop the no-`..` condition: `!cwd.components().any(..ParentDir) && fold_worktree(cwd)…` → `fold_worktree(cwd)…` | `wg40t_a_dot_dot_spelling_that_really_leaves_the_project_stores_null` (opencode DotDotGone: left Some(2.0), right None), `wg38t2_repro_a_removed_dot_dot_path_into_another_project_stores_null` |
| M2 drop the resolved path: `fold_worktree(&resolve(cwd))` → `fold_worktree(&canonical(cwd))` | same two tests, same values |
| M3 drop the resolved branch: `if false && fold_worktree(&resolve(cwd))…` | `wg40t_a_symlinked_root_or_a_dot_dot_spelling_that_stays_in_the_project_keeps_its_cost` (opencode LinkedRootWorktree: run 1 in the real root reads None), `wg40t_a_dot_dot_spelling_that_really_leaves_the_project_stores_null` (opencode LinkedRootDotDot: run 1 None), `wg38t2_a_removed_or_symlinked_session_directory_of_the_project_keeps_its_cost` (opencode LinkToRoot: left None, right Some(2.0)) |

## Defects

Neither entry below is committed as a failing or ignored test.

### D-40t-1: a session in a symlink inside the root that points into another project is counted as this project's own cost

Setup: the root is `<tmp>/proj-1`, registered by its real path. `<root>/link-out` is a symlink to `<tmp>/proj-2`, another registered project. Run 2's session cwd is `<root>/link-out/x` (the directory exists, physically `<tmp>/proj-2/x`).

- After 0bfca97 it reads **known**: run 2 stores 2.0, spend `Known(3.0)`, upkeep held. The first branch resolves the cwd to `<tmp>/proj-2/x` and rejects it. The second branch then accepts it, because the raw spelling has no `..` and starts with the registered root lexically.
- Before 0bfca97 it read **unknown** for both providers: `stored=None before=AtLeast(1.0) warn=1`. I measured this by running the probe with `agent_usage.rs` from `0bfca97^` and then restoring it. So wg-40's second branch brings in a new over-count.
- With the session dir removed (`<root>/link-out/gone`), it reads known both before and after 0bfca97, so that case is not new.

The second branch exists only so a root registered through a symlink keeps its own cost. It also runs when the root is not a symlink, and it trusts any spelling under the root even when a component of that spelling is a symlink that leaves the root. This is a guess at a fix, not run: accept the registered spelling only when the root is a symlink (`root != canonical_root`), or check the second branch against `resolve` after you swap the registered prefix for the canonical one. How often a project root contains a symlink into another project is not proven here.

Repro: on top of this commit, `git apply` the patch below, then run `TMPDIR=/var/tmp cargo test -p waggledance wg40t_repro`.

```
---- delivery::tests::wg40t_repro_a_symlink_inside_the_root_into_another_project_stores_null stdout ----
assertion `left == right` failed: opencode LinkOut
  left: Some(2.0)
 right: None
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1047 filtered out
```

Exploratory values for all four cases (current code): `opencode LinkOut stored=Some(2.0) before=Known(3.0) warn=0`, `pi LinkOut` same, `opencode LinkOutGone` same, `pi LinkOutGone` same.

```diff
--- a/crates/waggledance/src/delivery.rs
+++ b/crates/waggledance/src/delivery.rs
@@ -7696,6 +7696,10 @@
         LinkOutDotDotProject,
         #[cfg(unix)]
         LinkInDotDotGone,
+        #[cfg(unix)]
+        LinkOut,
+        #[cfg(unix)]
+        LinkOutGone,
         Relative,
         Empty,
     }
@@ -7789,6 +7793,16 @@
                     false,
                 )
             }
+            #[cfg(unix)]
+            SessionDir::LinkOut => (
+                link_inside(r, "link-out", &base.join("proj-2")).join("x"),
+                true,
+            ),
+            #[cfg(unix)]
+            SessionDir::LinkOutGone => (
+                link_inside(r, "link-out", &base.join("proj-2")).join("gone"),
+                false,
+            ),
             SessionDir::Relative => (PathBuf::from("crates").join("x"), false),
             SessionDir::Empty => (PathBuf::new(), false),
         };
@@ -7999,6 +8013,19 @@
             let (logs, _guard) = capture_logs();
             let t = wg38t2_opencode(at_dir, &logs).await;
             assert_foreign(&t, &logs, &format!("opencode {at_dir:?}"));
+            let (logs, _guard) = capture_logs();
+            let t = wg38t2_pi(at_dir, &logs).await;
+            assert_foreign(&t, &logs, &format!("pi {at_dir:?}"));
+        }
+    }
+
+    #[cfg(unix)]
+    #[tokio::test]
+    async fn wg40t_repro_a_symlink_inside_the_root_into_another_project_stores_null() {
+        for at_dir in [SessionDir::LinkOut, SessionDir::LinkOutGone] {
+            let (logs, _guard) = capture_logs();
+            let t = wg38t2_opencode(at_dir, &logs).await;
+            assert_foreign(&t, &logs, &format!("opencode {at_dir:?}"));
             let (logs, _guard) = capture_logs();
             let t = wg38t2_pi(at_dir, &logs).await;
             assert_foreign(&t, &logs, &format!("pi {at_dir:?}"));
```

## Verify

`cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings && cargo test -p waggledance delivery::` with `TMPDIR=/var/tmp`: exit 0, `test result: ok. 208 passed; 0 failed; 1 ignored` (the ignored test is an existing one and not part of this change).

## Scope notes

- Not touched: production code, `docs/knowledge` (not in the cell's files), real transcripts, the daemon, the registry, the queue and Paseo.
- Symlink and `..` probes are `#[cfg(unix)]` and were run on Linux only. The relative/empty probe also compiles and runs on Windows.

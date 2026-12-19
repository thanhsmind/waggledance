# wg-42t: independent probe of the twice-resolved session directory guard (wg-42, c00cadf) through delivery

Cell: wg-42t. Base: c00cadf (wg-42). Test-only: `crates/waggledance/src/delivery.rs` (`mod tests`). No production code changed, no existing test assertion changed. I read the wg-42 diff, the wg-41 and wg-42 truths and the wg-41t report; not the implementer's report or transcript.

## Rig

Unchanged wg38t2 rig: run 1 ends in the project root (1.0), run 2 at the probed directory (2.0), one real `tick` with `daily_budget_usd = 2`, each case through `wg41t_both` (OpenCode, then pi).

- **known** (`assert_local`): run 2 stores 2.0, spend `Known(3.0)`, upkeep held, no warning.
- **unknown** (`assert_foreign`): run 2 stores NULL, spend `AtLeast(1.0)`, all runs sent, one warning.

New helpers: `link_at(link, target)` (a symlink anywhere in the tempdir), `chain_out(r)` (`<root>/chain-1` -> `<root>/chain-2` -> `<tmp>/proj-2`), `chain_back_in(r)` (`<root>/back-1` -> `<tmp>/hop-in` -> `<root>/sub`).

## Earlier tables re-run (wg-38t2, wg-40t, wg-41t), c00cadf + this commit

All rows run for OpenCode and pi and read as the wg-41/wg-42 truths say. The wg-38t2 repros that were pi-only or OpenCode-only (`LinkedRootWorktree`, `LinkedRootGone`, `DotDotGone`) and the wg-38t2 local/foreign/linked lists now also run through `wg42t_every_earlier_table_case_reads_the_same_for_opencode_and_pi`.

| Case | Expected | OpenCode | pi |
|---|---|---|---|
| other project, prefix sibling, `/elsewhere`, other project `/` | unknown | unknown | unknown |
| subdir, worktree, worktree subdir, root `/`, subdir `/`, worktree `/`, plain root | known | known | known |
| removed dir, removed worktree, symlink to root, real path under symlink-registered root | known | known | known |
| symlink-registered root: worktree, removed dir, removed worktree `/x`, bare removed worktree, removed dir `/` | known | known | known |
| `..` staying inside, `..` through a link that stays inside | known | known | known |
| removed `..` into proj-2, deeper `..`, `..` from symlinked root, `link-out/../y`, `link-out/../proj-2/removed` | unknown | unknown | unknown |
| relative `crates/x`, empty, relative-into-root (`../`x64) | unknown | unknown | unknown |
| `<root>/link-out/x`, `/gone`, `/x/` (link-out -> proj-2) | unknown | unknown | unknown |
| root nested in another project / outer project of a nested root | known / unknown | same | same |
| D-41t-1 `<root>/link-out--wt--f` existing and `/x` removed | unknown | unknown | unknown |
| O-41t-1 proj-2 registered at `<root>/nested`, session `<root>/nested/x` | known (wg-41 truth; limit) | known | known |

## New probes, c00cadf + this commit

| Session directory (run 2) | Path | Expected | OpenCode | pi | Test |
|---|---|---|---|---|---|
| two-symlink chain out, no suffix | `<root>/chain-1/x` (chain-1 -> `<root>/chain-2` -> proj-2) | unknown | unknown | unknown | `wg42t_a_chain_of_two_symlinks_out_of_the_root_stores_null_with_or_without_a_worktree_suffix` |
| same, removed | `<root>/chain-1/gone` | unknown | unknown | unknown | same |
| two-symlink chain out, `--wt--` | `<root>/chain-1--wt--f` | unknown | unknown | unknown | same |
| same, removed | `<root>/chain-1--wt--f/x` | unknown | unknown | unknown | same |
| chain via a hop outside the root, `--wt--` | `<root>/via-out--wt--f` (via-out -> `<tmp>/hop-out` -> proj-2) | unknown | unknown | unknown | same |
| same, removed | `<root>/via-out--wt--f/x` | unknown | unknown | unknown | same |
| fold lands on a chain back into the root | `<root>/back-1--wt--f` (back-1 -> `<tmp>/hop-in` -> `<root>/sub`), and `/x` removed | known | known | known | `wg42t_a_worktree_fold_that_lands_on_a_symlink_back_into_the_root_keeps_its_cost` |
| fold lands on a symlink inside the root pointing inside | `<root>/link-in--wt--f` (link-in -> `<root>/sub`), and `/x` removed | known | known | known | same |
| fold lands on a symlink outside the root pointing back in | `<tmp>/back-out--wt--f` (back-out -> `<root>/sub`), and `/x` removed | known | known | known | same |
| `--wt--` nested twice in one name | `<tmp>/proj-1--wt--a--wt--b`, and `/x` removed | known | known | known | `wg42t_a_worktree_name_nested_twice_of_the_project_keeps_its_cost` |
| worktree inside a worktree | `<tmp>/proj-1--wt--a/inner--wt--b` | known | known | known | same |
| nested project inside the root (O-41t-1) | proj-2 at `<root>/nested`; `<root>/nested/x` | known | known | known | same |
| `--wt--` twice, another project first | `<tmp>/proj-2--wt--a--wt--b` | unknown | unknown | unknown | `wg42t_a_worktree_name_nested_twice_of_another_project_stores_null` |
| `--wt--` twice, other project first then this one | `<tmp>/proj-2--wt--proj-1--wt--b` | unknown | unknown | unknown | same |
| this project's worktree name inside another project's worktree | `<tmp>/proj-2--wt--a/proj-1--wt--b` | unknown | unknown | unknown | same |

Only the first `--wt--` in the first component that carries one is folded, so a doubly-nested name reads as the project its first segment names; that matches its physical location as a worktree of that project. Symlink probes are `#[cfg(unix)]`; the double `--wt--` probes run on every platform. All ran on Linux only.

## Mutation (restored with `git checkout HEAD -- crates/waggledance-core/src/agent_usage.rs`, not committed)

M1 drop the outer resolve of the first branch: `resolve(&fold_worktree(&resolve(cwd)))` -> `fold_worktree(&resolve(cwd))`.
Command: `TMPDIR=/var/tmp cargo test -p waggledance -- wg38t2 wg40t wg41t wg42t`.

```
test delivery::tests::wg41t_repro_a_worktree_named_after_a_symlink_out_of_the_root_stores_null ... FAILED
test delivery::tests::wg42t_a_chain_of_two_symlinks_out_of_the_root_stores_null_with_or_without_a_worktree_suffix ... FAILED
assertion `left == right` failed: opencode LinkOutWorktree
assertion `left == right` failed: opencode ChainOutWorktree
test result: FAILED. 21 passed; 2 failed; 0 ignored; 0 measured; 1036 filtered out
```

Each loop stops at its first failing case, so `ChainViaOutsideWorktree` was not observed red separately under M1.

## Defects

None found against the wg-41 and wg-42 truths. O-41t-1 (a project nested inside the root counts for the outer project) still reads known; it is out of scope for wg-42 and stays a reported limit.

## Verify

`cargo fmt --all --check && cargo clippy -p waggledance --all-targets -- -D warnings && cargo test -p waggledance delivery::` with `TMPDIR=/var/tmp`, exit 0: `test result: ok. 220 passed; 0 failed; 1 ignored` (the ignored test already existed).

## Scope notes

Not touched: production code, `docs/knowledge`, real transcripts, daemon, registry, queue, Paseo.

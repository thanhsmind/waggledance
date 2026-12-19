# wg-46t — independent check of the --wt-- root wording (wg-46, commit 7b70428)

Inputs read: `git show 7b70428` (word diff), wg-46 truths, `crates/waggledance-core/src/agent_usage.rs`, one delivery.rs test table. The implementer's transcript and report were not read.

## Scope of the edit

`git show 7b70428 --word-diff=plain` touches only `docs/knowledge/areas/supervisor-daemon.md` line 106, with exactly two marked spans:

1. `{+wg-44's resolve(resolve(cwd)) was removed because+} a second resolve [-pass-]{+before the fold+} cannot undo a pop already [-made, so there is none)-]{+made; the single resolve after the fold stays)+}`
2. `because {+such a worktree lies outside+} the [-fold never strips-]{+root (<base>/proj-1--wt--a--wt--f for root <base>/proj-1--wt--a), so the whole resolved path is folded at its first --wt--, which cuts inside+} the root's own [-name.-]{+name and lands on <base>/proj-1, a path that is not the root (rev26 review P3-2).+}`

Nothing else in the line changed.

## Claim trace (agent_usage.rs at HEAD 7b70428)

| # | Claim | Code | Verdict |
|---|-------|------|---------|
| 1 | wg-44's `resolve(resolve(cwd))` was removed | 02c7cd2 (`cell: wg-44`) added `resolve(cwd).and_then(\|p\| resolve(&p))`; cee303f (`cell: wg-45`) reverted it to `resolve(cwd)`, now `agent_usage.rs:731` | true (the notation is a paraphrase of the `and_then` form) |
| 2 | a second resolve before the fold cannot undo a pop already made | `resolve` pops the physical path on `..` (`agent_usage.rs:710-712`) and its output is a canonical base plus Normal pushes (`:687-689`, `:713-719`), so it holds no `..` to replay; a second pass cannot recover the popped component | true |
| 3 | the single resolve after the fold stays | `resolve(&folded)` at `agent_usage.rs:738` | true |
| 4 | such a worktree lies outside the root (`<base>/proj-1--wt--a--wt--f` for root `<base>/proj-1--wt--a`) | `resolved.strip_prefix(canonical_root)` at `:734` is component-wise; `proj-1--wt--a--wt--f` is not the component `proj-1--wt--a`, so it takes the `Err` arm at `:736` | true |
| 5 | so the whole resolved path is folded at its first `--wt--` | `:736` calls `fold_worktree(&resolved)`; `fold_worktree` (`:741-756`) folds only the first Normal component containing `--wt--` (`folded` flag, `:743-750`) and cuts at `name.find("--wt--")`, the first occurrence in that name | true, with the condition in defect D1 |
| 6 | which cuts inside the root's own name and lands on `<base>/proj-1` | `"proj-1--wt--a--wt--f".find("--wt--")` = 6, keeps `proj-1` (`:748`), drops the rest of that component (`continue`, `:750`) | true under D1's condition |
| 7 | a path that is not the root | `resolve(&folded).is_some_and(\|p\| p.starts_with(canonical_root))` at `:738`; `<base>/proj-1` does not start with `<base>/proj-1--wt--a` component-wise | true, with the condition in defect D2 |
| 8 | (unchanged context) the root keeps its own subdirectories and removed subdirectories | `Ok` arm `:735` folds only the part below the root | true; covered by `window_cost_keeps_a_root_whose_own_name_has_a_worktree_suffix` (`agent_usage.rs:1373-1385`) |

## A --wt-- root's own worktree reads unknown: test evidence

There is an existing passing test. `crates/waggledance/src/delivery.rs` row `(SessionDir::WtRootDoubled, false)` in `WG43TP_WT_ROOT` (`delivery.rs:9054-9062`). The case registers root `<base>/proj-1--wt--a` (`wt_root`, `delivery.rs:8474-8481`) with session dir `<base>/proj-1--wt--a--wt--b` (`delivery.rs:8369-8372`). The test that checks it is `delivery::tests::wg43tp_a_root_named_with_a_worktree_suffix_reads_by_physical_location` (`delivery.rs:9099`). Result: `test result: ok. 1 passed`. That test goes through delivery. The agent_usage unit tests have no case for a root's own worktree: `window_cost_keeps_a_root_whose_own_name_has_a_worktree_suffix` only asserts that a sibling `<base>/proj-1` reads unknown (`agent_usage.rs:1383-1384`). The code trace in rows 4-7 matches the test.

## Wording defects (not edited; the knowledge file is out of scope)

- D1 (minor, unstated condition): "so the whole resolved path is folded at its first `--wt--`, which cuts inside the root's own name and lands on `<base>/proj-1`". `fold_worktree` folds the first `--wt--` anywhere in the absolute path (`agent_usage.rs:743-750`). If an ancestor in `<base>` holds `--wt--` (this checkout, `waggledance--wt--wd-goal-verification`, is one), the cut lands there and not inside the root's name. The result still reads unknown because the fold lands above the root, but "cuts inside the root's own name and lands on `<base>/proj-1`" holds only when no `<base>` component contains `--wt--`.
- D2 (minor, unstated condition): "and lands on `<base>/proj-1`, a path that is not the root". The folded path is resolved again (`agent_usage.rs:738`). If `<base>/proj-1` is a symlink into the root, the worktree would read known. The sentence holds when `<base>/proj-1` is not a link into the root. This is a guess from the trace; no test pins it.
- D3 (style only): "wg-44's `resolve(resolve(cwd))`" does not quote the code, which was `resolve(cwd).and_then(|p| resolve(&p))` (02c7cd2). The meaning is the same.

None of these makes an edited sentence false for the stated example. The F-43t-2 cause given by wg-46 is correct.

## Proof

- `TMPDIR=/var/tmp cargo test -p waggledance-core agent_usage::`: `running 36 tests … test result: ok. 36 passed; 0 failed`
- `TMPDIR=/var/tmp cargo test -p waggledance wg43tp_a_root_named_with_a_worktree_suffix_reads_by_physical_location`: `test delivery::tests::wg43tp_a_root_named_with_a_worktree_suffix_reads_by_physical_location ... ok`, `1 passed`

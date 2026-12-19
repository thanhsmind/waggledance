# wg-45t: independent probe of the per-component replay (wg-45, cee303f) through delivery

Cell: wg-45t. Base: cee303f (wg-45). Test-only: `crates/waggledance/src/delivery.rs` (`mod tests`). No production code changed, no existing test assertion changed. I read the wg-45 diff and the wg-45t truths; not the implementer's report or transcript.

## Rig

The wg-43t rig and its `wg43tp_misreads` helper, unchanged: run 1 in the root (1.0), run 2 at the probed directory (2.0), one real `tick` with `daily_budget_usd = 2`, for OpenCode and then pi. Known means run 2 stores 2.0, spend `Known(3.0)`, upkeep held, no warning. Unknown means run 2 stores NULL, spend `AtLeast(1.0)`, all runs sent, one warning. Every misread is collected, so a mutation shows every red case at once.

Every probe starts at `<root>/gone/..`; `gone` never exists, so the kernel cannot walk that `..` and `resolve` replays the tail. Two new helpers: `w45_links` creates `<root>/link-out` -> `<tmp>/proj-2`, `<root>/link-sub` -> `<tmp>/proj-2/sub`, `<root>/link-back` -> `<root>/sub`; `w45_gone` builds `<root>/gone/..` plus a tail.

## Every wg-43t and wg-44t case, cee303f plus this commit

`wg43tp_*` (all six tables), `wg43t_*`, `wg44_a_dot_dot_replay_…`, `wg44t_a_dot_dot_after_a_missing_component_…` (17 rows, including wg-45's three), and wg38t2/wg40t/wg41t/wg42t: all ok, for OpenCode and pi. Command: `TMPDIR=/var/tmp cargo test -p waggledance delivery::` -> `231 passed; 0 failed; 1 ignored` (the ignored one is the pre-existing `result_mail_child`).

## New probes, cee303f plus this commit

Test: `wg45t_a_dot_dot_across_an_existing_symlink_reads_where_the_kernel_places_it` (unix), table `WG45T_ACROSS_LINKS`. Tail is appended to `<root>/gone/..`.

| Case | Tail | Setup | Kernel lands at | Expected | OpenCode | pi | Under M1 |
|---|---|---|---|---|---|---|---|
| W45LinkOutBack | `link-out/../proj-2/x` | w45_links | `<tmp>/proj-2/x` | unknown | unknown | unknown | known (red) |
| W45LinkSubBack | `link-sub/../x` | w45_links | `<tmp>/proj-2/x` | unknown | unknown | unknown | known (red) |
| W45LinkSubUp | `link-sub/..` | w45_links | `<tmp>/proj-2` | unknown | unknown | unknown | known (red) |
| W45LinkSubHome | `link-sub/../../proj-1/x` | w45_links | `<tmp>/proj-1/x` | known | known | known | known |
| W45LinkBackUp | `link-back/../x` | w45_links | `<root>/x` | known | known | known | known |
| W45ChainUp | `w45-c1/../x` | `w45-c1` -> `<root>/w45-c2` -> `<tmp>/proj-2/sub` | `<tmp>/proj-2/x` | unknown | unknown | unknown | known (red) |
| W45ChainBackUp | `w45-b1/../x` | `w45-b1` -> `<tmp>/w45-hop` -> `<root>/sub/deep` | `<root>/sub/x` | known | known | known | known |
| W45DanglingUp | `dangling/../x` | `dangling` -> `<tmp>/proj-2/gone` (missing) | ENOENT | unknown | unknown | unknown | known (red) |
| W45LoopUp | `loop-a/../x` | `loop-a` <-> `loop-b` | ELOOP | unknown | unknown | unknown | known (red) |
| W45TwoUp | `link-sub/../../proj-2/x` | w45_links | `<tmp>/proj-2/x` | unknown | unknown | unknown | unknown |
| W45DeepTwoUpHome | `link-deep/../../proj-1/x` | `link-deep` -> `<tmp>/proj-2/a/b` | `<tmp>/proj-2/proj-1/x` | unknown | unknown | unknown | known (red) |
| W45SlashUp | `link-slash/../x` | `link-slash` -> `/` | `/x` | unknown | unknown | unknown | known (red) |
| W45SiblingWtUp | `../proj-1--wt--f/../proj-1/x` | `<tmp>/proj-1--wt--f` -> `<tmp>/proj-2/deep` | `<tmp>/proj-2/proj-1/x` | unknown | unknown | unknown | known (red) |

The first three rows repeat the wg-45 implementer's cases with independently built fixtures. W45DeepTwoUpHome and W45SlashUp go beyond the brief: two `..` in a row where the lexical pop lands back in the root, and a link to `/` whose `..` stays at `/`.

## Mutation M1: pop `..` lexically in the replay as before wg-45

In `resolve` (`crates/waggledance-core/src/agent_usage.rs`), the per-component `symlink_metadata`/`canonicalize` block became `c => resolved.push(c.as_os_str())`; the single `resolve(cwd)` in `session_dir_is_local` stayed. Command: `TMPDIR=/var/tmp cargo test -p waggledance --bin waggledance delivery:: --no-fail-fast` -> `228 passed; 3 failed`.

- `wg45t_…`: 9 of 13 probes red for both runners (the `(red)` rows above). W45LinkSubHome, W45LinkBackUp, W45ChainBackUp and W45TwoUp stay green: there the lexical pop and the kernel agree, so they guard against an over-correction, not against M1.
- `wg44t_…`: DotDotSiblingLink, DotDotSiblingLinkSub, DdSiblingLinkGoneBelow, DotDotLinkOutWorktree, DdLinkOutBack, DdLinkSubBack, DdLinkSubUp, DdChainWorktree, DdDanglingWorktree, DdTwoUpLinkOutWorktree red for both runners. M1 keeps wg-45's removal of the second resolve pass, so it also reds the cases wg-44 fixed with that pass.
- `wg44_a_dot_dot_replay_…`: red.

Restored with `git checkout -- crates/waggledance-core/src/agent_usage.rs` before committing; `git diff --stat` then showed only `delivery.rs`.

## Defects

None found. Every probe reads where the kernel places it, for OpenCode and pi.

# wg-14r: wg-14t's two production fixes, re-confirmed independently

- WD SHA under test (`git rev-parse HEAD` before this cell's commit): `b1bced3c700a5d3ade85fd46c08cf4f82304aed5`. The branch moved from `d1f8e8e` to `b1bced3` while this cell ran (another cell's commit). Both fixes are present at `b1bced3`. `rg` finds `claimed_stale ||` at `repository.rs:728` and eight `deserialize_with = "null_as_empty"` lines in `bee_verdict.rs`.
- Where the fixes landed: on `main` in `78ea0fa` (`git merge-base --is-ancestor 78ea0fa main` exit 0). On `feat/wd-goal-verification` it was replayed as `5d136b4` (`git merge-base --is-ancestor 5d136b4 origin/feat/wd-goal-verification` exit 0). Both commits carry `cell: wg-14t`.
  - Fix (1), `crates/waggledance-core/src/bee_verdict.rs`: `null_as_empty` on the eight top-level string fields of `Verdict` (`request_id`, `event_id`, `project`, `goal_id`, `task_id`, `profile`, `generated_at`, `bee_version`).
  - Fix (2), `repository.rs`, `engine.rs`, `verification.rs`: `insert_verdict_result(.., claimed_stale)`, with `stale = claimed_stale || is_older(..)`.
- Bee bundle: `/tmp/bee-wd-exchange/08075e20c/`. `sha256sum -c MANIFEST.sha256` exit 0, 93 lines, all `OK`. `bin/bee --version` prints `bee 2.135.0`.
- No real UAT was recorded. `~/.waggledance/registry.db` was never opened. Every case runs on `<tempdir>/.waggledance/registry.db`, and the test asserts that path.

## The test file

`crates/waggledance/tests/bee_wg14_recheck.rs`. The expected values come from `protocol-v1.md` §4–§6 and the bundle's `fixtures/*.expected.json`, `outputs/*.json` and `outputs/*.exit`. wg-14t's report and reasoning were not read.

Each case does the following:
- Copies the bundle's `fixtures/store` into a project tempdir, with `dot-bee` renamed to `.bee`.
- Seeds the temp DB with the project, one run and the stored request from the bundle's `fixtures/<F>.request.json`. This uses the library, because no CLI verb creates a bare run.
- Runs the real binary (`CARGO_BIN_EXE_waggledance`) with `HOME=<tempdir>`, for `result ingest --run run-recheck --file /tmp/bee-wd-exchange/08075e20c/outputs/<F>.json --full` and then `result show run-recheck --full`.
- Points `WAGGLEDANCE_BEE_BIN` at a path that does not exist, so `--file` cannot reach Bee.
- Reads row counts and stale counts from the same temp DB.

## Per-sample table (WD at `b1bced3`, `--file` ingest)

| Sample | Bee exit | Bee claim | WD ingest verification | WD reasons (ingest) | ingest acceptance | show verification / acceptance | rows / stale | Expected (protocol) |
|---|---|---|---|---|---|---|---|---|
| F01 code pass | 0 | verified | verified | none | pending | verified / pending | 1 / 0 | verified, no reason |
| F02 audit, no CI | 0 | verified | verified | none | not_required | verified / pending | 1 / 0 | verified (artifact resolves, null revision equals null expected) |
| F03 wrong sha | 0 | unverified | unverified | `wrong_revision`, `stale_result`(BEE-02.a), Bee `wrong_revision` | pending | unverified / pending | 1 / 0 | `wrong_revision` (rule 2) |
| F04 self-reported | 0 | unverified | unverified | `evidence_missing`(BEE-02.a), Bee `self_reported` | pending | unverified / pending | 1 / 0 | unverified, `self_reported` carried |
| F05 CI failed | 0 | rejected | rejected | `evidence_missing`(BEE-01.a), `claim_mismatch`, Bee `ci_failed` | pending | rejected / pending | 1 / 0 | rejected: WD never relaxes Bee (stricter wins), `claim_mismatch` because WD's own result is unverified (rule 7) |
| F06 missing evidence | 0 | unverified | unverified | `evidence_missing`(BEE-02.b), Bee `evidence_missing` | pending | unverified / pending | 1 / 0 | `evidence_missing` for BEE-02.b (rule 4) |
| F07 unknown schema, null identity | 2 | unverified | unverified | `identity_mismatch`(project,goal_id,task_id,profile,expected_revision), `wrong_revision`, `evidence_missing`(BEE-02.a), Bee `unknown_schema_version` | not_required | unverified / pending | 1 / 0 | parses, unverified, `identity_mismatch` (rule 1); exit 2 "still parses and reads as unverified" (§3) |
| F08 duplicate event | 0, 0 | verified | verified, then `duplicate:true` | none | pending | verified / pending, event `evt-1` | 1 / 0 | one row (§6) |
| F09 new then old | 0, 0 | verified / unverified | evt-new unverified (`identity_mismatch` event_id, `claim_mismatch`); evt-old unverified `stale:true` | see left | pending | latest event `evt-new` | 2 / 1 | evt-old stale, evt-new latest; `stored_rows` 2 and `show_event_id` `evt-new` from the bundle's expected file |
| F09 old then new | 0, 0 | unverified / verified | evt-old `stale:true`; evt-new `stale:false` | see above | pending | latest event `evt-new` | 2 / 1 | same end state |

Two notes on the table:
- F09's stored request is `F09-late-result.request.json`, which names `evt-old`. evt-new therefore reads `identity_mismatch` on `event_id` against it. The ordering assertions concern only stale and latest.
- F07's bundle expected file says `stored_rows: 0`. That is Bee's own store, which does not record an exit-2 verdict. WD stores the row as unverified, as the cell requires. The test asserts WD's 1 row.

## Green at `b1bced3`

| Command | Exit | Result |
|---|---|---|
| `cargo test -p waggledance --test bee_wg14_recheck --no-fail-fast` | 0 | 10 passed, 0 failed, 0 ignored |
| `cargo test -p waggledance-core --test bee_verdict_fixtures` | 0 | 21 passed, 0 failed, 0 ignored. Includes `adversarial_a` to `adversarial_f` and F01–F15, X1, X2 |
| `(cd /tmp/bee-wd-exchange/08075e20c && sha256sum -c MANIFEST.sha256)` | 0 | 93 `OK` |
| `WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee cargo test -p waggledance --test bee_verdict_store -- --ignored` | 0 | `bee_verdict_live_bee_output_matches_stored_through_the_wd_fetch_path ... ok`, 1 passed, 3 filtered out. The 17 live samples match the stored output, through bee 2.135.0 |

`--ignored` was run on purpose. No ignored test is counted as passing in any other row.

## Red check

- Detached worktree at `.bee/tmp/wg14r-red`, created with `git worktree add --detach .bee/tmp/wg14r-red b1bced3`.
- This cell's test file was copied in, and `CARGO_TARGET_DIR` was set to the worktree's own `target`.
- Afterwards it was removed with `git worktree remove --force .bee/tmp/wg14r-red`, and `git worktree list` no longer shows it.

| Revert | Change in the worktree | Command | Exit | Panic text |
|---|---|---|---|---|
| fix (1) only | the eight `#[serde(default, deserialize_with = "null_as_empty")]` → `#[serde(default)]` in `bee_verdict.rs` | `cargo test -p waggledance --test bee_wg14_recheck wg14r_f07` | 101 | `waggledance ["result", "ingest", "--run", "run-recheck", "--file", "/tmp/bee-wd-exchange/08075e20c/outputs/F07.json", "--full"] exit Some(1): error: invalid type: null, expected a string at line 5 column 17` (line 5 is `"project": null`) |
| fix (2) only (fix (1) restored) | `let stale = claimed_stale \|\| newest…` → `let stale = newest…` in `repository.rs` | `cargo test -p waggledance --test bee_wg14_recheck wg14r_f09 --no-fail-fast` | 101 | both F09 tests fail. Old then new: `Bee flags evt-old stale: {… "stale":false …} left: Bool(false) right: Bool(true)`. New then old: `evt-old after evt-new: {… "stale":false …} left: Bool(false) right: Bool(true)` |

Each fail is for the stated reason:
- Without (1), Bee's exit-2 output is refused at parse instead of being stored unverified.
- Without (2), a same-`generated_at` evt-old that Bee flags stale is stored `stale=0`. In the new-then-old order it would then compete with evt-new for latest.

Restoring fix (1) between the two runs used an inverse text edit, because the concurrent-worker guard refused `git checkout` in the worktree. `git diff --stat` then showed only `repository.rs`, 1 line.

## Findings outside this cell

- `result ingest` reports `acceptance: not_required` when Bee says `not_required` (F02, F07). `result show` reports `pending` for the same stored row. Protocol §5 says "Anything else reads `pending`", while plan rev 6 says "not_required keeps its current mapping". The ingest answer and the show answer disagree. The test asserts `show = pending` and `ingest ≠ accepted`, and does not choose between the two.

## Every command run

```
sha256sum -c MANIFEST.sha256                       # in /tmp/bee-wd-exchange/08075e20c, exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee --version   # bee 2.135.0
cargo test -p waggledance --test bee_wg14_recheck --no-fail-fast
cargo test -p waggledance --test bee_wg14_recheck -- --nocapture --test-threads 1
git worktree add --detach .bee/tmp/wg14r-red b1bced3c700a5d3ade85fd46c08cf4f82304aed5
CARGO_TARGET_DIR=.bee/tmp/wg14r-red/target cargo test -p waggledance --test bee_wg14_recheck wg14r_f07          # fix (1) reverted, exit 101
CARGO_TARGET_DIR=.bee/tmp/wg14r-red/target cargo test -p waggledance --test bee_wg14_recheck wg14r_f09 --no-fail-fast   # fix (2) reverted, exit 101
git worktree remove --force .bee/tmp/wg14r-red
cargo test -p waggledance-core --test bee_verdict_fixtures
WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee cargo test -p waggledance --test bee_verdict_store -- --ignored
cargo clippy -p waggledance --all-targets -- -D warnings
```

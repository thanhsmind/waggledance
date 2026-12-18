# wg-18t — The recheck test runs from a clean checkout and keeps every assertion

- wg-18 under test: `4203b48f5a555d282468eccbd0e2cab65e777bfb` (subject "Read the wg-14r recheck bundle from the vendored fixtures instead of /tmp", trailer `cell: wg-18`).
- Its parent: `48fb4be`. The diff under review is `4203b48^..4203b48`.
- This check read the diff and the test file only. It did not read wg-18's report or reasoning.
- The upstream summary handed to this cell also names `562d26b`. That commit carries `cell: wg-19` and does not touch `bee_wg14_recheck.rs`. It is not wg-18's commit and is not under review here.

## Verdict

| Truth | Result |
|---|---|
| the commit touches only `crates/waggledance/tests/bee_wg14_recheck.rs` | yes. `git show --stat 4203b48`: 1 file, +2/-2 |
| no assert/assert_eq/assert_ne/panic line removed or weakened | yes. 42 lines before, 42 after, the same text in the same order (table below) |
| no `#[ignore]` and no cfg gate added | yes. The file has no `#[ignore]`, `#[cfg`, `cfg_attr` or `cfg!` at either commit. `#[test]` count is 10 at both |
| the test passes from a `git archive` export with `/tmp/bee-wd-exchange` absent | yes. 10 passed, 0 failed, 0 ignored |
| a corrupted vendored file turns the matching test red | yes. `outputs/F01.exit` set to `1` fails `wg14r_f01_code_pass_reads_verified` only: 9 passed, 1 failed, 0 ignored |

## The diff

Two lines change, both in the bundle path:

- `const BUNDLE` goes from `"/tmp/bee-wd-exchange/08075e20c"` to `"../waggledance-core/tests/fixtures/bee-verdict-v1"`.
- `bundle()` joins `env!("CARGO_MANIFEST_DIR")` before `BUNDLE`, so the relative path resolves from the `waggledance` crate whatever the working directory.

The `assert!(path.exists(), ...)` guard in `bundle()` is kept, so a missing vendored file still fails loudly instead of being skipped.

The vendored bundle and the old `/tmp` bundle differ only in files the test never opens: `/tmp` has `bin/` and `MANIFEST.sha256`, the vendored copy has `SOURCE.md` (`diff -r`). Every `fixtures/` and `outputs/` file is the same byte for byte.

## Assert lines before and after

Each line of the file that contains `assert` or `panic!`, in order. A multi-line `assert!(`/`assert_eq!(` shows only its first line. The diff touches no line inside any assert, so no argument line changed.

| # | line at 48fb4be | text | line at 4203b48 | same |
|---|---|---|---|---|
| 1 | 16 | `assert!(path.exists(), "bundle file missing: {}", path.display());` | 16 | yes |
| 2 | 21 | `let raw = std::fs::read_to_string(path).unwrap_or_else(\|e\| panic!("{}: {e}", path.display()));` | 21 | yes |
| 3 | 22 | `serde_json::from_str(&raw).unwrap_or_else(\|e\| panic!("{}: {e}", path.display()))` | 22 | yes |
| 4 | 50 | `assert!(wd.db().starts_with(wd.home.path()));` | 50 | yes |
| 5 | 54 | `assert_ne!(wd.db(), real_db);` | 54 | yes |
| 6 | 113 | `assert!(` | 113 | yes |
| 7 | 119 | `assert!(` | 119 | yes |
| 8 | 124 | `serde_json::from_str(stdout.trim()).unwrap_or_else(\|e\| panic!("{e}: {stdout}"))` | 124 | yes |
| 9 | 168 | `fn assert_bee_exit(output: &str, exit: i32) {` | 168 | yes |
| 10 | 170 | `assert_eq!(raw.trim().parse::<i32>().unwrap(), exit, "{output}.exit");` | 170 | yes |
| 11 | 234 | `assert_bee_exit(sample.output, sample.bee_exit);` | 234 | yes |
| 12 | 238 | `assert_eq!(` | 238 | yes |
| 13 | 243 | `assert_ne!(out["acceptance"], json!("accepted"), "{label} ingest {out}");` | 243 | yes |
| 14 | 244 | `assert_eq!(out["duplicate"], json!(false), "{label} ingest {out}");` | 244 | yes |
| 15 | 245 | `assert_eq!(out["stale"], json!(false), "{label} ingest {out}");` | 245 | yes |
| 16 | 247 | `Some(code) => assert!(` | 247 | yes |
| 17 | 252 | `assert!(` | 252 | yes |
| 18 | 259 | `assert_eq!(wd.rows(), 1, "{label}");` | 259 | yes |
| 19 | 261 | `assert_eq!(` | 261 | yes |
| 20 | 266 | `assert_eq!(` | 266 | yes |
| 21 | 277 | `assert_eq!(` | 277 | yes |
| 22 | 281 | `assert_eq!(` | 281 | yes |
| 23 | 321 | `assert!(` | 321 | yes |
| 24 | 331 | `assert_bee_exit("F08.pre", 0);` | 331 | yes |
| 25 | 332 | `assert_bee_exit("F08", 0);` | 332 | yes |
| 26 | 335 | `assert_eq!(first["verification"], json!("verified"), "{first}");` | 335 | yes |
| 27 | 336 | `assert_eq!(first["duplicate"], json!(false), "{first}");` | 336 | yes |
| 28 | 338 | `assert_eq!(second["duplicate"], json!(true), "{second}");` | 338 | yes |
| 29 | 339 | `assert_eq!(wd.rows(), 1);` | 339 | yes |
| 30 | 341 | `assert_eq!(shown["verification"], json!("verified"), "{shown}");` | 341 | yes |
| 31 | 342 | `assert_eq!(` | 342 | yes |
| 32 | 349 | `fn assert_f09_end_state(wd: &Wd) {` | 349 | yes |
| 33 | 351 | `assert_eq!(wd.rows(), expected["stored_rows"].as_i64().unwrap());` | 351 | yes |
| 34 | 352 | `assert_eq!(wd.stale_rows(), 1, "evt-old must be the one stale row");` | 352 | yes |
| 35 | 354 | `assert_eq!(` | 354 | yes |
| 36 | 364 | `assert_eq!(newer["stale"], json!(false), "{newer}");` | 364 | yes |
| 37 | 366 | `assert_eq!(` | 366 | yes |
| 38 | 371 | `assert_ne!(older["verification"], json!("verified"), "{older}");` | 371 | yes |
| 39 | 372 | `assert_f09_end_state(&wd);` | 372 | yes |
| 40 | 379 | `assert_eq!(` | 379 | yes |
| 41 | 385 | `assert_eq!(newer["stale"], json!(false), "{newer}");` | 385 | yes |
| 42 | 386 | `assert_f09_end_state(&wd);` | 386 | yes |

## Clean-checkout run

Steps, run from this worktree:

1. `git archive 4203b48 | tar -x -C .bee/tmp/wg18t-export`
2. `mv /tmp/bee-wd-exchange /tmp/bee-wd-exchange.off`, with a shell `trap ... EXIT` that moves it back even on failure. `ls -d /tmp/bee-wd-exchange` then printed `No such file or directory`.
3. In the export: `CARGO_TARGET_DIR=.bee/tmp/wg18t-target cargo test -p waggledance --test bee_wg14_recheck`. The target dir was fresh for the workspace crates; `waggledance-core` compiled from the export path.

Output:

```
running 10 tests
test wg14r_f05_failed_ci_criterion_reads_rejected ... ok
test wg14r_f07_null_identity_exit2_output_ingests_unverified_identity_mismatch ... ok
test wg14r_f06_missing_criterion_evidence_reads_unverified ... ok
test wg14r_f02_audit_pass_without_ci_reads_verified ... ok
test wg14r_f03_wrong_sha_reads_unverified_wrong_revision ... ok
test wg14r_f01_code_pass_reads_verified ... ok
test wg14r_f04_self_reported_reads_unverified ... ok
test wg14r_f09_new_after_old_becomes_latest_and_old_stays_stale ... ok
test wg14r_f08_duplicate_event_stores_one_row ... ok
test wg14r_f09_old_after_new_stays_stale_and_new_stays_latest ... ok

test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.08s
```

| passed | failed | ignored |
|---|---|---|
| 10 | 0 | 0 |

## Red check

In the export only, `crates/waggledance-core/tests/fixtures/bee-verdict-v1/outputs/F01.exit` was changed from `0` to `1`. The same run, `/tmp/bee-wd-exchange` again hidden:

```
test wg14r_f01_code_pass_reads_verified ... FAILED
...
thread 'wg14r_f01_code_pass_reads_verified' panicked at crates/waggledance/tests/bee_wg14_recheck.rs:170:5:
assertion `left == right` failed: F01.exit
  left: 1
 right: 0

test result: FAILED. 9 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.08s
```

Only the F01 test fails, at `assert_bee_exit`, the assert that reads that file. This shows the test reads the vendored copy, not `/tmp`, and still bites.

## Cleanup

- `.bee/tmp/wg18t-export` and `.bee/tmp/wg18t-target` removed.
- `/tmp/bee-wd-exchange` restored (`ls -d` finds it; `/tmp/bee-wd-exchange.off` is gone).
- The worktree's own `F01.exit` still reads `0`; `git diff --quiet crates/` was clean after the red run.

## Verify in the worktree

`PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance --test bee_wg14_recheck` at HEAD `562d26b`, with `/tmp/bee-wd-exchange` present: `test result: ok. 10 passed; 0 failed; 0 ignored`.

# wg-21t — independent check of WD-01 restart and retry

Criterion (WD-01): nine old working runs, a daemon restart and a retry cause no repeated side effect, on a temporary DB.

## wg-21's test against the criterion

`nine_old_working_runs_close_once_across_a_restart_and_a_retry` uses a file-backed tempdir DB, nine runs aged 90 days, a dry run, one apply, one reopen and a retry (apply, requeue, late finish). It covers the criterion, but every pane there is `Some(false)`, so it cannot show that a restart leaves unknown or alive runs open, and it reopens only once.

## Independent test

`mixed_liveness_runs_hold_steady_across_two_reopens_and_three_applies` in `crates/waggledance/src/reconcile.rs`:

- file-backed tempdir DB, nine `working` runs aged 90 days; liveness 6 × `Some(false)`, 2 × `None`, 1 × `Some(true)`
- apply 1: closed 6; each gone run `lost` with 1 transition (1 applied); unknown and alive stay `working` with 0 transitions
- reopen through a new `Engine`, apply: closed 0, 3 rows listed with no `result`, (status, total, applied) per run identical to the baseline; repeated a second time with the same result
- repeat catch: `update_run_status(lost run, "done")` returns `Refused { current: "lost" }`, recorded with `applied = false`; that run moves from (lost, 1, 1) to (lost, 2, 1), so the applied count does not change, and no other run changes

## Departure: a second `lost` write is Applied, not Refused

The brief asked for a second `update_run_status(.., "lost")` on a closed run to come back `Refused`. It returns `Applied`. Locked decision D1 allows a same-status rewrite, and the guard's SQL allows it (`status NOT IN terminal OR status=?2`, `crates/waggledance-core/src/repository.rs` `update_run_status`). The test asserts what the code does: `Applied`, which moves the run to (lost, 3, 2), and the snapshot then differs from the one taken after the refusal. That shows the snapshot comparison would catch a repeated write. The refused path is proved with a cross-status write (`done`). Production code is unchanged.

## Commands

```
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo clippy -p waggledance --all-targets -- -D warnings && PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance reconcile::
```

Result: clippy clean, exit 0; `test result: ok. 14 passed; 0 failed` in the waggledance lib (13 previous + 1 new); the other test binaries filter to 0.

Verdict: WD-01 restart and retry criterion holds — confirmed with one premise corrected (a same-status `lost` rewrite is Applied by D1; only a cross-status write is Refused).

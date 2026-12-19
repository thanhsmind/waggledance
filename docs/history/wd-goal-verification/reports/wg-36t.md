# wg-36t: the hold release when a result mail lands under a millisecond before a run

Cell: wg-36t, test role. This probes the P3 residual that wg-35t left. `result_mail_since` (`crates/waggledance-core/src/repository.rs`) compares `julianday(created_at)>=julianday(?2)`. SQLite's `julianday` keeps whole milliseconds, while `now_rfc3339` (`engine.rs`) writes nanosecond fractions. `mail.rs` (the hold-release block after `insert_inbox_message`) uses `result_mail_since` to decide whether another corr's working or blocked run on the same leader has reported since it started. If it reads as reported, the leader's hold is released.

No production code changed. Every probe that behaves correctly is committed as a passing test. The defect probes are not committed; their bodies and failing output are under "Defects" below.

## What was committed

- `repository.rs`: `result_mail_since_probe_sub_millisecond_and_offset_pairs_that_order_correctly`. Core probes (a) and (b), the correct pairs only.
- `delivery.rs`: helper `other_corrs_run_on_a_held_leader_then_unrelated_mail(run_at, mail_at, restart)` and test `probe_another_corrs_result_mail_a_millisecond_or_more_off_its_run_decides_the_hold_across_a_restart`. The helper builds the setup for probe (c):
  1. A file-backed DB: `rig_on(SqliteStore::open(db_of(home)))`.
  2. Leader `lead-a` holds.
  3. `run-x` (corr-X) and `run-y` (corr-Y) are both `working` on `paseo:lead-a`.
  4. When `restart` is set, a fresh `Delivery` and `Engine` are opened on the same DB file (`reopened`), and one tick runs `recover` with providers down. Both runs stay `working`.
  5. A corr-X result mail is written at `mail_at`.
  6. corr-Y's result mail goes through the real `crate::mail::run` path in a subprocess (`mail_result`).
  7. The helper returns whether `lead-a` is still held.

## Per-probe table

Run times and mail times are `created_at` values. "Reported" means `result_mail_since(corr, run_at)` returned true.

| # | Probe | Inputs (mail → run) | Expected | Observed | Verdict |
|---|-------|---------------------|----------|----------|---------|
| a1 | mail 0.3 ms before run | `05.1234560Z` → `05.1234563Z` | not reported | reported | **DEFECT** |
| a2 | mail 0.3 ms after run (reverse) | `05.1234563Z` → `05.1234560Z` | reported | reported | PASS |
| a3 | mail 0.3 ms before run across the `.124` ms boundary | `05.1239998Z` → `05.1240001Z` | not reported | reported | **DEFECT** |
| a4 | a3 reversed | `05.1240001Z` → `05.1239998Z` | reported | reported | PASS |
| a5 | mail 0.3 ms before run, rounding into different ms | `05.1233Z` → `05.1236Z` | not reported | not reported | PASS |
| a6 | mail 1 ms before run | `05.1224560Z` → `05.1234563Z` | not reported | not reported | PASS |
| b1 | a1 with the mail in +07:00 | `08:00:05.1234560+07:00` → `01:00:05.1234563Z` | not reported | reported | **DEFECT** |
| b2 | a1 with the run in +07:00 | `01:00:05.1234560Z` → `08:00:05.1234563+07:00` | not reported | reported | **DEFECT** |
| b3 | b1 reversed (mail after) | `08:00:05.1234563+07:00` → `01:00:05.1234560Z` | reported | reported | PASS |
| b4 | b2 reversed (mail after) | `01:00:05.1234563Z` → `08:00:05.1234560+07:00` | reported | reported | PASS |
| b5 | whole second +07:00 mail, fraction Z run | `08:00:05+07:00` → `01:00:05.3Z` | not reported | not reported | PASS |
| b6 | fraction Z mail, whole second +07:00 run | `01:00:05.3Z` → `08:00:05+07:00` | reported | reported | PASS |
| b7 | whole second Z mail, fraction +07:00 run | `01:00:05Z` → `08:00:05.3+07:00` | not reported | not reported | PASS |
| b8 | fraction +07:00 mail, whole second Z run | `08:00:05.3+07:00` → `01:00:05Z` | reported | reported | PASS |
| b9 | the same instant written as +07:00 and Z | `08:00:05.1234560+07:00` → `01:00:05.1234560Z` | reported | reported | PASS |
| c1 | delivery path, no restart: corr-X mail 0.3 ms before run-x, then corr-Y mail | `05.1234560Z` → `05.1234563Z` | lead-a stays held | lead-a released | **DEFECT** |
| c2 | c1 with a restart between the run and the mails | same | lead-a stays held | lead-a released | **DEFECT** |
| c3 | delivery path, corr-X mail 1 ms before run-x, with and without restart | `05.1224560Z` → `05.1234563Z` | stays held | stays held | PASS |
| c4 | delivery path, corr-X mail 0.3 µs after run-x, with and without restart | `05.1234566Z` → `05.1234563Z` | released | released | PASS |
| c5 | delivery path, corr-X mail in +07:00 1 ms after run-x, with and without restart | `08:00:05.1244563+07:00` → `01:00:05.1234563Z` | released | released | PASS |

All instants are on `2026-12-19`. The `a` and `b` rows use corrs `a1`…`b9` on an in-memory store. The `c` rows use run-x `created_at = 2026-12-19T01:00:05.1234563Z`.

What this shows:

- The offset does not matter. `julianday` normalizes `+07:00` and `Z` to the same instant, and every offset pair orders the same way as its Z-only twin (b1–b9).
- The restart does not matter either. Nothing is cached in memory: the mail subprocess opens its own engine on the DB file, and so does a restarted daemon. c2 fails exactly as c1 does.
- The only defect is the millisecond truncation of `julianday`. Two instants that fall in the same rounded millisecond compare equal, so `>=` holds. a3 shows that rounding can put two instants on opposite sides of a whole millisecond into the same bucket. a5 shows that 0.3 ms apart can also land in different buckets. So the outcome depends on where the instants sit relative to the rounding point, not on how far apart they are.
- The system `sqlite3` agrees: `select julianday('…05.1239998Z')*86400000, julianday('…05.1240001Z')*86400000` printed `212664402005124.0|212664402005124.0`.

## Defects

### D1 (core): a result mail under 1 ms before a run reads as reported

Test body (repository.rs test module, not committed):

```rust
    #[test]
    fn result_mail_since_a_mail_under_a_millisecond_before_the_run_is_not_a_report() {
        let s = SqliteStore::open_in_memory().unwrap();
        let mut wrong = Vec::new();
        for (corr, mail_at, run_at) in [
            ("a1", "2026-12-19T01:00:05.1234560Z", "2026-12-19T01:00:05.1234563Z"),
            ("a3", "2026-12-19T01:00:05.1239998Z", "2026-12-19T01:00:05.1240001Z"),
            ("b1", "2026-12-19T08:00:05.1234560+07:00", "2026-12-19T01:00:05.1234563Z"),
            ("b2", "2026-12-19T01:00:05.1234560Z", "2026-12-19T08:00:05.1234563+07:00"),
        ] {
            s.insert_inbox_message("wd", corr, "p1", "result", "b", mail_at)
                .unwrap();
            if s.result_mail_since(corr, run_at).unwrap() {
                wrong.push(format!("{corr}: mail {mail_at}, run {run_at}"));
            }
        }
        assert!(wrong.is_empty(), "read as reported: {wrong:#?}");
    }
```

Repro: `TMPDIR=/var/tmp cargo test -p waggledance-core result_mail_since_a_mail_under`

Failing output:

```
test repository::tests::result_mail_since_a_mail_under_a_millisecond_before_the_run_is_not_a_report ... FAILED
thread 'repository::tests::result_mail_since_a_mail_under_a_millisecond_before_the_run_is_not_a_report' panicked at crates/waggledance-core/src/repository.rs:3020:9:
read as reported: [
    "a1: mail 2026-12-19T01:00:05.1234560Z, run 2026-12-19T01:00:05.1234563Z",
    "a3: mail 2026-12-19T01:00:05.1239998Z, run 2026-12-19T01:00:05.1240001Z",
    "b1: mail 2026-12-19T08:00:05.1234560+07:00, run 2026-12-19T01:00:05.1234563Z",
    "b2: mail 2026-12-19T01:00:05.1234560Z, run 2026-12-19T08:00:05.1234563+07:00",
]
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 653 filtered out
```

### D2 (delivery and mail.rs path): the leader hold is released wrongly, with and without a restart

Test body (end of the delivery.rs test module, next to the committed helper `other_corrs_run_on_a_held_leader_then_unrelated_mail`, not committed):

```rust
    #[tokio::test]
    async fn probe_another_corrs_result_mail_under_a_millisecond_before_its_run_keeps_the_hold_across_a_restart(
    ) {
        for restart in [false, true] {
            let still = other_corrs_run_on_a_held_leader_then_unrelated_mail(
                "2026-12-19T01:00:05.1234563Z",
                "2026-12-19T01:00:05.1234560Z",
                restart,
            )
            .await;
            assert!(still, "restart={restart}: lead-a released while corr-X has not reported since its run");
        }
    }
```

Repro: `TMPDIR=/var/tmp cargo test -p waggledance probe_another_corrs_result_mail_under`

Failing output, with `restart=false` (the first iteration):

```
test delivery::tests::probe_another_corrs_result_mail_under_a_millisecond_before_its_run_keeps_the_hold_across_a_restart ... FAILED
thread '...' panicked at crates/waggledance/src/delivery.rs:8308:13:
restart=false: lead-a released while corr-X has not reported since its run
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1016 filtered out
```

Failing output with only `[true]` in the loop, which runs the restart leg alone:

```
test delivery::tests::probe_another_corrs_result_mail_under_a_millisecond_before_its_run_keeps_the_hold_across_a_restart ... FAILED
thread '...' panicked at crates/waggledance/src/delivery.rs:8308:13:
restart=true: lead-a released while corr-X has not reported since its run
```

How the hold gets released: corr-Y's mail lists `lead-a` among its leaders. corr-X's `run-x` is `working` on `lead-a`, so `mail.rs` asks `result_mail_since("corr-X", run-x.created_at)`. Because of D1 that returns true. `run-x` is then not counted as waiting, and `release_hold("lead-a")` runs.

## Reachability (guess, not proven)

To trigger this in production, a result mail for a corr must be stamped less than 1 ms before a run of that same corr (or of its request head) is created. Both stamps come from `now_rfc3339`, always in Z. One plausible path: a follow-up or redo run is created for a corr right after that corr's own result mail. I did not find or exercise such a path. The +07:00 cases only matter for times written by something other than `now_rfc3339`.

## Not done

- Knowledge delta: this cell's file scope is the three files above, so no `docs/knowledge` concept was written. The why is recorded here for wg-36.
- Workspace proof: I ran the cell's verify command, not the brief's workspace-wide `--no-fail-fast` proof. The parallel worker's uncommitted `routing.rs` is in the same tree.

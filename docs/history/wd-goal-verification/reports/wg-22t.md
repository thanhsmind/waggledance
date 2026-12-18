# wg-22t — independent check of WD-08 under sustained load

Criterion (WD-08, D10): load above the limit over several rounds, the mock does not finish instantly, priority (owner) work is still served.

## Review of wg-22's test

`ten_upkeep_runs_drain_over_several_slow_rounds_under_the_cap_with_owner_work_first` (`crates/waggledance/src/delivery.rs`) meets the criterion for one project and the upkeep cap alone: ten upkeep runs, cap 2, 300 ms mock, one owner run that leaves `queued` at the next tick while at least four upkeep runs wait, no duplicate start, all upkeep terminal.

Mutation check (temporary, reverted, not committed): with `run_after` 0 the test fails on `elapsed >= 5 x 300 ms` (measured 511 ms), so the test can go red. Its `rounds >= 5` assertion alone cannot tell slow from instant: ten runs under a cap of two always take five start rounds; the elapsed assertion carries the "not instant" proof.

Gaps it leaves, which the new test covers: the per-project cap together with the upkeep cap, two projects, a second owner run queued in a later round, and owner runs ending terminal.

## New test

`two_caps_hold_over_slow_rounds_across_two_projects_and_owner_runs_start_next_tick`, driven by `drain_twelve_upkeep_with_two_owner_runs(run_after)`:

- limits `max_active_upkeep = 2`, `max_active_per_project = 3`; twelve upkeep runs, six each in proj-1 and proj-2
- owner run 1 (proj-1) is queued once 2 upkeep runs have started, owner run 2 (proj-2) once 6 have started
- every tick, both straight after `tick` and after a 100 ms settle: `active_load().upkeep <= 2` and every project `<= 3`
- each owner run is out of `queued` at the tick right after it was queued (`started == queued + 1`)
- every one of the 14 tasks reaches the mock exactly once, 14 starts in total; all 14 runs end in `done|lost|dismissed|timeout`
- the same scenario runs twice in one test: 300 ms and 0 ms. Asserted: slow peak upkeep = 2 (the cap is actually reached), slow elapsed >= 6 x 300 ms, slow ticks >= 12, fast ticks < slow ticks

## Commands

```
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo clippy -p waggledance --all-targets -- -D warnings && PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance delivery:: -- --nocapture
```

exit 0; clippy clean; `test result: ok. 120 passed; 0 failed; 0 ignored; 0 measured; 825 filtered out`.

## Counts

| case | ticks to drain | elapsed | peak upkeep | peak per project |
|------|----------------|---------|-------------|------------------|
| run_after 300 ms | 18 | 1.84 s | 2 | 3 |
| run_after 0 ms | 6 | 0.61 s | n/a | n/a |

The 0 ms case drains in 6 ticks, 12 fewer than the slow case, so the tick-count and elapsed assertions fail on an instant mock.

## Notes

- Per-project cap 3 was reached (peak 3: two upkeep plus the owner run in one project) and never exceeded. With an upkeep cap of 2 it binds only when an owner run shares a project with two active upkeep runs.
- A run's status leaves `queued` inside the spawned delivery task, not inside `tick`; an owner-start check must read status after the settle sleep, as wg-22 also does.
- The test rig registers only `proj-1` and `proj-2`; runs for any other project id go `lost` without a send.

Verdict: WD-08 holds. Under a slow mock over 18 ticks, neither cap was exceeded, both owner runs started at the next tick, no run started twice and every run ended terminal. No fault found in production code.

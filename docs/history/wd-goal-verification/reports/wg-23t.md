# wg-23t: WAGGLEDANCE_HOME isolates data and never reaches a leader

Tested against wg-23 at 6b4e34d. I worked from the owner's terms in the cell and did not read the implementer's report.

## What the tests drive

File: `crates/waggledance/tests/waggledance_home.rs`. Each binary test makes its own temp HOME (`home`), a separate data dir (`elsewhere/wd-data`) and a temp git repo. It runs `CARGO_BIN_EXE_waggledance` with HOME and USERPROFILE pointed at the temp home and with VISUAL set to the binary. With VISUAL set that way, `config edit` loads the config and saves it, then the "editor" exits non-zero, so no editor ever opens.

| Test | Owner term | Platforms |
|------|------------|-----------|
| `a_set_waggledance_home_holds_the_registry_and_config_and_leaves_home_alone` | `register` + `projects` with WAGGLEDANCE_HOME=B: `B/registry.db` exists and the project is listed. `config edit` loads a marker `B/config.toml` (port 7391) and saves it back with the marker kept. `HOME/.waggledance` does not exist and HOME stays empty | all |
| `a_second_waggledance_home_sees_its_own_registry_only` | a second WAGGLEDANCE_HOME lists 0 projects, so the registry really comes from the value | all |
| `a_set_waggledance_home_never_migrates_the_legacy_mdview_dir` | `HOME/.mdview/marker` is untouched after register/projects, no `HOME/.waggledance`, and the marker was not moved into B | all |
| `an_empty_or_unset_waggledance_home_keeps_the_home_default` | with WAGGLEDANCE_HOME="" and with it removed, `HOME/.waggledance/registry.db` and `config.toml` hold the data, and B is never created | `cfg(unix)` |
| `an_unset_waggledance_home_still_migrates_the_legacy_mdview_dir` | positive control for the migration test: unset, `.mdview` moves to `.waggledance` | `cfg(unix)` |
| `the_leader_env_never_carries_waggledance_home` | in-process. The output of `paseo::leader_env` plus a pushed `WAGGLEDANCE_HOME=/evil` goes through `paseo::filter_env`, once with an empty env_allow and once with an env_allow that lists WAGGLEDANCE_HOME. Payload-shaped values go in the run id and request id (`WAGGLEDANCE_HOME=/evil:1`, `t-1:WAGGLEDANCE_HOME=/evil`, none). No output entry may have the key WAGGLEDANCE_HOME, and the run id must survive | all |

Why the two default legs are `cfg(unix)`: on Windows `dirs::home_dir()` reads the profile through the Known Folder API and ignores HOME and USERPROFILE. The default leg would therefore write to the runner's real profile. The WAGGLEDANCE_HOME legs run on every platform because a set value never calls `home_dir`.

## Departures

- **found a better route (in-process seam):** `waggledance` is a binary-only crate with no lib target, so `tests/` cannot reach `filter_env` through a public API. The test file includes the real source with `#[path = "../src/paseo.rs"] mod paseo;`. That file uses only external crates and `waggledance_core`. The side effect is that paseo.rs's own `#[cfg(test)]` module also compiles into this test binary: 55 of the 61 passes and both ignored tests come from it. I added no `#[ignore]`.
- **payload finding:** a dispatch payload has no env field. The only payload values that reach the leader env are the run id and request id. `leader_env` puts them under its own keys (`WAGGLEDANCE_RUN_ID=…`, `WAGGLEDANCE_CORR=…`), so a value spelled `WAGGLEDANCE_HOME=/evil` never becomes a WAGGLEDANCE_HOME key. `filter_env` still drops the key when env_allow names it.
- **no knowledge delta:** the cell forbids changes outside its two files.

## Verify (cell command)

```
PATH=… cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings \
 && PATH=… cargo test -p waggledance --test waggledance_home \
 && PATH=… cargo test -p waggledance-core config::
```

rc=0. clippy clean.
- `waggledance_home`: `test result: ok. 61 passed; 0 failed; 2 ignored` (6 are this file's tests; the other 55 passed and both ignored are paseo.rs's own).
- `waggledance-core config::`: `test result: ok. 69 passed; 0 failed; 0 ignored; 576 filtered out` (plus two doc/aux binaries with 0 run).

## Red check (scratch edits, restored with `cp`; `git status` afterwards shows only the new test file)

1. `data_dir()` changed back to `dirs::home_dir().join(".waggledance")`, with the migration gate left as it is. Result: `58 passed; 3 failed`. Red:
   - `a_set_waggledance_home_holds_the_registry_and_config_and_leaves_home_alone`
   - `a_second_waggledance_home_sees_its_own_registry_only`
   - `a_set_waggledance_home_never_migrates_the_legacy_mdview_dir`
2. Full revert: `data_dir_choice` ignores the env value (so the migration runs again), and `filter_env` no longer strips WAGGLEDANCE_HOME. Result: `56 passed; 5 failed`. Red: the three above, plus `the_leader_env_never_carries_waggledance_home` (`Some("WAGGLEDANCE_HOME=/evil:1") leaked: [..., "WAGGLEDANCE_HOME=/evil"]`), plus paseo.rs's own `filter_env_always_drops_waggledance_home_even_when_env_allow_lists_it`.

The two `cfg(unix)` default legs stay green in both scratch edits, as they should: the default path is unchanged.

## Not run

- Windows: no Windows host here, so the `cfg(unix)` gating and USERPROFILE handling are untested on Windows.
- The full workspace proof command: this cell adds one test file and changes no production code.

Verdict: CONFIRM. With WAGGLEDANCE_HOME set, the registry and config follow it through the real binary, and nothing lands under HOME or migrates from `.mdview`. Unset or empty keeps `~/.waggledance` on Unix, and the leader env never carries WAGGLEDANCE_HOME. The tests go red when the fix is reverted.

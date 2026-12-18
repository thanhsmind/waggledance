# wg-16t — Trusted human acceptance and the no-required-proof case, tested independently

- WD SHA under test (`git rev-parse HEAD` before this cell's commit): `7219968e9f28e1af748de3e0cc0648a402a87053` (wg-16)
- wg-16's parent, used for the red check: `bf7fa91857f011e272115c504130d0d6e50e6560`
- Bee bundle: `/tmp/bee-wd-exchange/08075e20c/`, `bin/bee --version` prints `bee 2.135.0`. `sha256sum -c MANIFEST.sha256` exit 0. `MANIFEST.sha256` sha256 `b58df20a8336e4664e5aa2f8f4c7a4bc8656722cfb7c12e09016296f570cf5f6`, `bin/bee` sha256 `09451727fae72a9b6f506ec2ae70428f26316b0ff7b1cccc109e582dfb55d2ac`. Both match wg-14t.
- No real UAT was recorded. Every acceptance in this cell is a test fixture inside a tempdir.

## The test file

`crates/waggledance/tests/bee_acceptance_trust.rs`. The tests were written from the protocol (§4, §5) and the public API, without reading wg-16's reasoning.

The binary cases run the real `waggledance` binary (`CARGO_BIN_EXE_waggledance`) with `HOME` set to a tempdir. The DB is `<tmp>/.waggledance/registry.db`, and each case asserts it sits under that tempdir. `~/.waggledance/registry.db` is never opened. The sandbox project is a copy of the bundle's `fixtures/store` with `dot-bee` renamed to `.bee`. The stored request is F01's request (`req-1`, `g-1`, `t-1`, revision `1111…`), and the verdict is F01's real Bee output with only `acceptance` edited. WD verifies that verdict on its own evidence. Each case acts as a worker inside the project: it writes `.bee/confirmations/t-1@<40-hex sha>.json` with compact JSON `{"state":"accepted","by":"human","goal_id":…,"task_id":…,"revision":…}`, sets `confirmation:<path>@<sha256>` on the verdict, then runs `waggledance result ingest --run run-1 --file <verdict>` and `waggledance result show run-1`. `WAGGLEDANCE_BEE_BIN` points at a path that does not exist, so `--file` ingest cannot reach any Bee binary.

The library controls are in `mod library_controls`. They call `waggledance_core::bee_verdict` directly, with the production `ProjectResolver` rooted at the same kind of sandbox project.

## Cases at WD `7219968`

| # | Case | Path | Expected | Actual |
|---|---|---|---|---|
| N1 | worker-made confirmation file, `accepted` by `human`, exact scope, ref resolves | binary | acceptance `pending` (verification `verified`) | `pending` (`verified`) |
| N2 | `declined` by `human`, exact scope | binary | `declined` | `declined` |
| N3 | wrong scope: `task_id` `t-2` in both the verdict scope and the file | binary | `pending` | `pending` |
| N4 | fake ref: the file does not exist, the digest is of the right body | binary | `pending` | `pending` |
| N5 | fake ref: the file exists, the digest is of other bytes | binary | `pending` | `pending` |
| N6 | `accepted` by `agent`, real file, exact scope | binary | `pending` | `pending` |
| N7 | stored request with `criteria: []`, verdict claims `verified` | binary | `unverified` with `evidence_missing` | `unverified`, `evidence_missing` present |
| N7b | stored request with its one criterion `required: false`, verdict claims `verified` | binary | `unverified` with `evidence_missing` | `unverified`, `evidence_missing` present |
| P0 | N1's ref, checked with `ProjectResolver::confirmation` | library | `Ok(())`, so N1 is pending only for lack of trust | `Ok(())` |
| P1 | a test `HumanDecisions` that returns `Accepted` for exactly `g-1`/`t-1`/`1111…`, N1's verdict | library | `AcceptanceState::Accepted` | `Accepted` |
| P2 | the same source returning `Declined` | library | `AcceptanceState::Declined` | `Declined` |
| P3 | F01's request (one required criterion) and verdict through `rederive` | library | `Verification::Verified`, no reasons | `Verified`, no reasons |

N7 and N7b run inside one test, `no_required_criterion_claimed_verified_reads_unverified`.

## Red check against wg-16's parent

A detached worktree of `bf7fa91` was created at `.bee/tmp/wg16-parent` with `git worktree add --detach`. The test file was copied into it without `mod library_controls`, because the parent has no `HumanDecisions` API. Command: `cargo test -p waggledance --test bee_acceptance_trust --no-fail-fast`. Exit 101, 5 passed and 2 failed:

- `worker_made_confirmation_by_human_with_exact_scope_reads_pending`: `left: String("accepted") right: String("pending")`. Before wg-16, a confirmation file a worker wrote counted as acceptance.
- `no_required_criterion_claimed_verified_reads_unverified`: `left: String("verified") right: String("unverified")`, with `verification_reasons: []`.

N2 to N6 passed at the parent too. That is expected, because those rules predate wg-16. The worktree was then removed (`git worktree remove --force`, `git worktree prune`). The same file at `7219968` passes 11/11.

## Real Bee CLI cross-check at `7219968`

| Command | Exit | Result |
|---|---|---|
| `WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee cargo test -p waggledance --test bee_verdict_store -- --ignored --nocapture` | 0 | 1 passed / 0 failed / 0 ignored (3 filtered out) |
| `cargo test -p waggledance-core --test bee_verdict_fixtures` | 0 | 21 passed / 0 failed / 0 ignored |

The live test asserts, for every sample, that live Bee output equals the stored output, that WD never upgrades a non-verified Bee verdict, that nothing reads accepted, and that no `PWNED` marker appears. Per sample, from its `LIVE` lines:

| Sample | Bee exit | Bee says | WD `--fetch` | WD acceptance | Pass |
|---|---|---|---|---|---|
| F01 | 0 | verified | verified | pending | pass |
| F02 | 0 | verified | verified | not_required | pass |
| F03 | 0 | unverified | unverified | pending | pass |
| F04 | 0 | unverified | unverified | pending | pass |
| F05 | 0 | rejected | rejected | pending | pass |
| F06 | 0 | unverified | unverified | pending | pass |
| F07 | 2 | unverified | fetch error `bee has no verdict for request req-1`; `--check` unverified | — / not_required | pass |
| F08 | 0 | verified | verified | pending | pass |
| F09 | 0 | unverified | unverified | pending | pass |
| F10 | 0 | unverified | unverified | pending | pass |
| F11 | 0 | verified | verified | declined | pass |
| F12 | 0 | unverified | unverified | pending | pass |
| F13 | 0 | unverified | unverified | pending | pass |
| F14 | 0 | unverified | unverified | pending | pass |
| F15 | 0 | rejected | rejected | not_required | pass |
| X1 | 0 | unverified | unverified | pending | pass |
| X2 | 0 | unverified | unverified | pending | pass |

No sample reads `accepted` at the final SHA. The 21 fixtures tests include `bee_verdict_adversarial_e_made_up_or_agent_acceptance_is_not_accepted` and `bee_verdict_adversarial_f_no_required_criterion_never_reads_verified`.

## Every command run

| Command | Exit | Result |
|---|---|---|
| `cargo test -p waggledance --test bee_acceptance_trust --no-fail-fast` (first run, at `7219968`) | 0 | 11 / 0 / 0 |
| red: the same command in `.bee/tmp/wg16-parent` at `bf7fa91`, without `library_controls` | 101 | 5 / 2 / 0 |
| `sha256sum -c MANIFEST.sha256` in the bundle | 0 | all OK |
| `/tmp/bee-wd-exchange/08075e20c/bin/bee --version` | 0 | `bee 2.135.0` |
| live `bee_verdict_store -- --ignored` (above) | 0 | 1 / 0 / 0 |
| `cargo test -p waggledance-core --test bee_verdict_fixtures` | 0 | 21 / 0 / 0 |
| `cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings` | 0 | clean |
| `cargo test -p waggledance --test bee_acceptance_trust --no-fail-fast` (verify, after rustfmt) | 0 | 11 / 0 / 0 |
| `rustfmt --edition 2021 --check crates/waggledance/tests/bee_acceptance_trust.rs` | 0 after one `rustfmt` pass | — |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | clean |
| `cargo test --workspace --no-fail-fast` | 0 | 1666 / 0 / 4 (the 4 ignored include the live test, counted only by its `--ignored` run above) |

Ignored tests are not counted as passing.

## Notes

- No production code changed. The only code file is the new test.
- Through the binary, `declined` by `human` reads `declined` with no trusted source configured. The protocol allows this: §5 says `declined` counts with `by` = `human`. A decline can only make the state stricter, so it needs no trust.

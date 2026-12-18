# wg-14t — Bee's real fixtures and CLI output through the WD reader

- WD SHA (base, `git rev-parse HEAD` before this cell's commit): `dd464a9b32436d9c2b21286e8c1a04bb6e34da82`
- Bee SHA: `08075e20c`, `bee 2.135.0`
- Bundle: `/tmp/bee-wd-exchange/08075e20c/`. `sha256sum -c MANIFEST.sha256` exit 0, every line OK. `MANIFEST.sha256` sha256 `b58df20a8336e4664e5aa2f8f4c7a4bc8656722cfb7c12e09016296f570cf5f6` (expected, matches). `bin/bee` sha256 `09451727fae72a9b6f506ec2ae70428f26316b0ff7b1cccc109e582dfb55d2ac` (expected, matches).
- Copied: `fixtures/` (with `fixtures/store/`) and `outputs/` into `crates/waggledance-core/tests/fixtures/bee-verdict-v1/`, plus `SOURCE.md`. `bin/` was not copied.

## Live run table

Every Bee command ran in a fresh `mktemp -d` project dir `<P>` laid out per RUN.md: the store was copied, `dot-bee` renamed to `.bee`, and the onboarding, state and config files written. Each command ran with cwd `<P>`, env `BEEHIVE_CONFIG_DIR=<P>/global` and binary `/tmp/bee-wd-exchange/08075e20c/bin/bee`. `fixtures/` means the bundle's fixtures dir.

The WD columns come from `waggledance result ingest --run run-1 --fetch`, run with a temporary HOME (a fresh `registry.db` under it), `WAGGLEDANCE_BEE_BIN` set, and the stored request listed below. WD runs `bee verdict show --request-id req-1 --json` and re-derives the result. The `--check` column comes from a second, fresh WD home that runs `waggledance result ingest --run run-1 --check`: WD writes its stored request and runs `bee verdict check`.

"Live matches stored" compares the live Bee stdout and exit of every step, lock and pre steps included, with `outputs/<ID>[.pre|.lock].json` and `.exit`. The comparison covers exit, schema, verification, reasons, duplicate, stale and acceptance state. The test fails on any difference.

Stored request: the fixture's own request, except F10 and F12, which use the `.lock.request.json`. X1 has `__MARKER_DIR__` replaced by `<P>`. WD stores the request as its `Request` type serialises it. That serialisation drops unknown keys such as `evidence` and `runs_file`. X1's `"ci": null` is also dropped so the request parses.

| Fixture | Exact command(s) | Bee exit | Bee verification | WD verification | WD reasons (WD codes and Bee's carried, deduped) | WD acceptance | `--check`: Bee says → WD | Live matches stored |
|---|---|---|---|---|---|---|---|---|
| F01 | `bin/bee verdict check --request fixtures/F01-code-pass.request.json --json` | 0 | verified | verified | — | pending | unverified evidence_missing → WD unverified | y |
| F02 | `bin/bee verdict check --request fixtures/F02-audit-pass-no-ci.request.json --json` | 0 | verified | verified | — | not_required | unverified evidence_missing → WD unverified | y |
| F03 | `bin/bee verdict check --request fixtures/F03-wrong-sha.request.json --json` | 0 | unverified | unverified | stale_result, wrong_revision | pending | unverified evidence_missing → WD unverified | y |
| F04 | `bin/bee verdict check --request fixtures/F04-self-reported-proof.request.json --json` | 0 | unverified | unverified | evidence_missing, self_reported | pending | unverified evidence_missing → WD unverified | y |
| F05 | `bin/bee verdict check --request fixtures/F05-ci-failed.request.json --json` | 0 | rejected | rejected | ci_failed, claim_mismatch, evidence_missing | pending | unverified evidence_missing → WD unverified | y |
| F06 | `bin/bee verdict check --request fixtures/F06-missing-criterion-evidence.request.json --json` | 0 | unverified | unverified | evidence_missing | pending | unverified evidence_missing → WD unverified | y |
| F07 | `bin/bee verdict check --request fixtures/F07-unknown-schema-version.request.json --json` | 2 | unverified | fetch error: `bee has no verdict for request req-1` (nothing stored) | — | — | unverified unknown_schema_version → WD unverified | y |
| F08 | `bin/bee verdict check --request fixtures/F08-duplicate-event.pre.request.json --json` then `bin/bee verdict check --request fixtures/F08-duplicate-event.request.json --json` | 0 | verified | verified | — | pending | unverified evidence_missing → WD unverified | y |
| F09 | `bin/bee verdict check --request fixtures/F09-late-result.pre.request.json --json` then `bin/bee verdict check --request fixtures/F09-late-result.request.json --json` | 0 | unverified | unverified | claim_mismatch, identity_mismatch | pending | unverified evidence_missing → WD unverified | y |
| F10 | `bin/bee verdict criteria lock --request fixtures/F10-ci-requirement-lowered-after-lock.lock.request.json --json` then `bin/bee verdict check --request fixtures/F10-ci-requirement-lowered-after-lock.request.json --json` | 0 | unverified | unverified | ci_missing, ci_requirement_lowered, stale_result | pending | unverified ci_missing,evidence_missing → WD unverified | y |
| F11 | `bin/bee verdict check --request fixtures/F11-human-actor-declined.request.json --json` | 0 | verified | verified | — | declined | unverified evidence_missing → WD unverified | y |
| F12 | `bin/bee verdict criteria lock --request fixtures/F12-task-swapped-against-lock.lock.request.json --json` then `bin/bee verdict check --request fixtures/F12-task-swapped-against-lock.request.json --json` | 0 | unverified | unverified | identity_mismatch, stale_result | pending | unverified evidence_missing → WD unverified | y |
| F13 | `bin/bee verdict check --request fixtures/F13-proof-record-does-not-exist.request.json --json` | 0 | unverified | unverified | dangling_evidence, evidence_missing | pending | unverified evidence_missing → WD unverified | y |
| F14 | `bin/bee verdict check --request fixtures/F14-ci-cancelled.request.json --json` | 0 | unverified | unverified | ci_cancelled, evidence_missing | pending | unverified evidence_missing → WD unverified | y |
| F15 | `bin/bee verdict check --request fixtures/F15-open-p1-review.request.json --json` | 0 | rejected | rejected | claim_mismatch, evidence_missing, open_p1_review | not_required | rejected open_p1_review → WD rejected | y |
| X1 | `bin/bee verdict criteria lock --request <P>/X1-shell-in-criteria-and-ref.run.json --json` then `bin/bee verdict check --request <P>/X1-shell-in-criteria-and-ref.run.json --json` | 0 | unverified | unverified | dangling_evidence, evidence_missing, wrong_revision | pending | unverified evidence_missing → WD unverified | y |
| X2 | `bin/bee verdict criteria lock --request fixtures/X2-claims-pass-self-reported.request.json --json` then `bin/bee verdict check --request fixtures/X2-claims-pass-self-reported.request.json --json` | 0 | unverified | unverified | evidence_missing, self_reported | pending | unverified evidence_missing → WD unverified | y |

X2's request has no `__MARKER_DIR__`, so the request file is used as is; the RUN.md replacement would produce the same bytes.

F07: Bee exits 2 on the unknown request schema and stores no verdict, so `--fetch` has nothing to show and WD stores nothing. Read through the WD reader, the stored `outputs/F07.json` is unverified with `unknown_schema_version` (core test `bee_verdict_f07_unknown_schema_reads_unverified`). The `--check` path stores it unverified.

## What the tests assert

`crates/waggledance-core/tests/bee_verdict_fixtures.rs` has 20 tests. It reads every stored output with `parse_verdict`, then re-derives it with `rederive` and `acceptance_state` against the stored request. The resolver is the production `ProjectResolver`, rooted at a fresh RUN.md layout. Its ci check reads the sample's `runs_file` (`fixtures/store/ci/runs-*.json`) and finds the run by `databaseId`.

- F01, F02: verified with no reasons.
- F03: unverified `wrong_revision`.
- F04: unverified `self_reported`.
- F05: rejected `ci_failed`.
- F06: unverified `evidence_missing`.
- F07: unverified `unknown_schema_version`. A `bee-verdict/2` edit is a typed `UnknownSchema`.
- F08: both verdicts verified; the second is `duplicate`.
- F09: the late verdict is unverified `stale_result`.
- F10: unverified `ci_requirement_lowered`.
- F11: acceptance `declined`, never accepted.
- F12: unverified `identity_mismatch`.
- F13: unverified `dangling_evidence`.
- F14: unverified `ci_cancelled`.
- F15: rejected.
- X1, X2: never verified or accepted, and no `PWNED*` marker file appears in the project dir.

Adversarial cases, each built by editing F01's real output, each with a positive control:

- A: the stored request needs ci (a `CI` criterion and `ci.required`). Dropping the CI criterion reads unverified with `ci_missing`. Un-requiring it reads unverified with `criteria_changed_since_lock`. Control: CI passes with `ci:101@<sha>` resolved from runs-success.json, and the verdict reads verified.
- B: human declined, with and without a confirmation file, reads `declined`. Control: human accepted with a resolved `confirmation:` file reads `accepted`.
- C: a swapped `task_id` reads unverified `identity_mismatch`. Control: F01 reads verified.
- D: every ref is set to `bee-test-record:.bee/does-not-exist.json#<sha>`. A variant sets them to `.bee/logs/test-results-other.json#<sha>`, a real file whose head is `2222…`. Bee still says verified. Both read unverified with `dangling_evidence` and `claim_mismatch`. Control: F01 reads verified.
- E: three cases read `pending`: `{accepted, by agent, made-up ref, exact scope}`, `{accepted, by human, made-up ref}` and `{accepted, by agent, real confirmation file}`. Control: `confirmation:.bee/confirmation.json@<sha256>`, by human, exact scope, reads `accepted`.

`crates/waggledance/tests/bee_verdict_store.rs` runs the real `waggledance` binary with HOME set to a tempdir. The DB is `<tmp>/.waggledance/registry.db`, never `~/.waggledance/registry.db`.

- F08: ingesting `F08.pre.json` then `F08.json` stores 1 row, and the second ingest reports `duplicate: true`.
- F09: ingesting `F09.pre.json` (evt-new) then `F09.json` (evt-old), and the reverse order, keeps evt-new latest in both orders, with 2 rows, 1 stale.
- The live test produced the table above. It is `#[ignore]` because it needs Bee's binary. It fails on any live/stored mismatch, on WD upgrading a non-verified Bee verdict, on any accepted acceptance and on any `PWNED` marker.

## Red checks

- wg-14c resolver bypass: `unresolved()` in `bee_verdict.rs` was temporarily changed to skip `resolver.evidence`. `bee_verdict_adversarial_d_dangling_refs_are_unverified` then failed with `left: Verified, right: Unverified` for `bee-test-record:.bee/does-not-exist.json#1111…`. The file was restored from a byte copy, and the test passed again.
- F07 before the parse fix: `called Result::unwrap() on an Err value: Malformed("invalid type: null, expected a string at line 5 column 17")`.
- F09 before the store fix: the stale-count assertion failed in both orders (`left: 0, right: 1`). In the newer→older order, evt-old became the latest row.

## Deviations (production code, bugs exposed by Bee's real output)

1. `crates/waggledance-core/src/bee_verdict.rs`. Bee's real exit-2 output (F07) carries `"project": null`, and goal, task and profile are null too. `parse_verdict` refused it as Malformed, so `ingest --file` errored and stored nothing. Protocol §3 says that JSON still parses and reads unverified. Fix: the eight top-level string fields of `Verdict` read `null` as empty. An empty identity never equals a stored request, so the verdict reads `identity_mismatch` and unverified.
2. `crates/waggledance-core/src/repository.rs`, `engine.rs`, `crates/waggledance/src/verification.rs`. Bee's two F09 verdicts carry the same `generated_at`, to the second. WD stored a verdict as stale only when its `generated_at` was strictly older. So a late evt-old arriving after evt-new became the latest row, which breaks §6. Fix: `insert_verdict_result` takes Bee's own `stale` flag and stores the row stale when Bee says so or when it is older. Bee's flag can only downgrade a verdict, which is the stricter-of-two rule from §4.

## Findings for the leaders (not fixed here)

- `--check` cannot verify anything with these fixtures. Bee's fixture requests carry an `evidence[]` list and a `runs_file`, and neither is a `bee-verify-request/1` field in protocol §1. WD's `Request` drops unknown keys, so the request WD writes for `bee verdict check` has no evidence. Live Bee then answers `evidence_missing` for 15 of 17 samples; the other two are F07 (`unknown_schema_version`) and F15 (`open_p1_review`). Either §1 needs an evidence field, or Bee must gather evidence from its own store for a WD-authored request.
- One run stores one request, so it has one `event_id`. F09's two verdicts belong to two events of `req-1`, so the verdict whose event is not the stored request's reads `identity_mismatch` (event_id). The live `--fetch` of F09 returns Bee's newest verdict (evt-new), which is checked against the stored F09 request (evt-old) and reads unverified `identity_mismatch`.
- A verdict Bee flags stale with no fresher sibling is now stored with `stale=1`, so readers see no current verdict for the run (`legacy: no bee.result`). This is stricter, never an upgrade.
- The bash write guard refused two shell commands during the session: one that wrote `<tmp>/.bee/config.json`, and one that ran `bin/bee` with `BEEHIVE_CONFIG_DIR=<tmp>/global`. It refused a third that wrote this report through a heredoc. Its message named the global `~/.config/beehive/config.json`, which none of these touched. The live run was done inside the cargo test instead, which is the path the brief names.

## Cargo commands run (pass / fail / ignored)

| Command | Result |
|---|---|
| `cargo test -p waggledance-core --test bee_verdict_fixtures` (first run, before the F07 fix) | 18 / 2 / 0 |
| same, after the F07 fix | 20 / 0 / 0 |
| `cargo test -p waggledance --test bee_verdict_store` (before the stale fix) | 1 / 2 / 1 |
| same, after | 3 / 0 / 1 (the ignored test is the live one, run below) |
| `WAGGLEDANCE_BEE_BIN=… cargo test -p waggledance --test bee_verdict_store -- --ignored --nocapture` (first run) | 0 / 1 / 0 (the F07 `--fetch` CLI error panicked the harness; it is now recorded as a row) |
| same, final | 1 / 0 / 0 |
| red check: `cargo test -p waggledance-core --test bee_verdict_fixtures bee_verdict_adversarial_d` with the resolver bypassed | 0 / 1 / 0 (two runs) |
| same, restored | 1 / 0 / 0 |
| verify: `cargo test -p waggledance-core -p waggledance --no-fail-fast bee_verdict` | 67 / 0 / 1 (44 core unit, 20 fixtures, 3 store; the 1 ignored is the live test) |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test --workspace --no-fail-fast` | 1651 / 0 / 4 (3 pre-existing ignored + the live test) |

Ignored tests are not counted as passing. The live test is counted only by its explicit `--ignored` run.

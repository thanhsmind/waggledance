# wd-goal-verification plan

Epic map by PRD ID. Each code cell has its own independent test cell. Cells that add a migration to `repository.rs` run in a chain so they never edit it at once. Decisions are in `CONTEXT.md`. The Bee contract draft is `protocol-v1.md`.

Deviation, recorded: the multi-phase skeleton asks for ten live reviewer lanes per PR. Eleven IDs times ten lanes costs more than the build. Each cell proves itself with unit tests plus an independent tester. The live proof runs once at the end through `verify-app` against a disposable HOME.

## P0, first wave

| ID | Cells | Depends on |
|---|---|---|
| WD-01 | wgv-1, wgv-1t (guard, transitions, requeue cap) · wgv-2, wgv-2t (reconcile, 24h warning) | wgv-2 after wgv-1 |
| WD-02 | wgv-3, wgv-3t (parser, evaluator, fixtures) · wgv-4, wgv-4t (store, show, accept) | wgv-4 after wgv-1, wgv-2, wgv-3 |
| WD-03 | wgv-5, wgv-5t (mode, pilot, permissions) | after wgv-4 (migration chain) |
| WD-06 | wgv-6, wgv-6t (runner label, ci trigger, doctor drift, local package) | none |

## P1 and P2, second wave

Added once the first wave lands, so their briefs cite the real code: WD-04 deps, WD-05 report, WD-07 continuation, WD-08 limits, WD-09 routing, WD-10 goals, WD-11 nightly review.

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| wg-1 | Guard terminal run statuses, record every transition, cap requeue | crates/waggledance-core/src/repository.rs, crates/waggledance-core/src/engine.rs, crates/waggledance/src/delivery.rs, crates/waggledance/src/reaper.rs, crates/waggledance/src/orchestrate.rs, crates/waggledance/src/mcp.rs | — | a finished run can no longer flip to lost; every change is logged | cargo test -p waggledance -p waggledance-core --no-fail-fast  |
| wg-1t | Independently test the run status guard and requeue cap | crates/waggledance-core/src/repository.rs, crates/waggledance-core/src/engine.rs, crates/waggledance/src/delivery.rs, crates/waggledance/src/reaper.rs | wg-1 | — | cargo test -p waggledance -p waggledance-core --no-fail-fast |
| wg-2 | Reconcile silent runs and warn on runs silent over 24 hours | crates/waggledance/src/reconcile.rs, crates/waggledance/src/main.rs, crates/waggledance/src/cli.rs, crates/waggledance/src/doctor.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance-core/src/repository.rs, crates/waggledance-core/src/engine.rs | wg-1 | `waggledance runs reconcile` lists silent runs; doctor warns past 24h | cargo test -p waggledance -p waggledance-core --no-fail-fast reconcile  |
| wg-2t | Independently test reconcile against a copy of the real registry | crates/waggledance/src/reconcile.rs | wg-2 | — | cargo test -p waggledance --no-fail-fast reconcile |
| wg-3 | Parse bee.result/v1 and derive verification in a pure function | crates/waggledance-core/src/bee_result.rs, crates/waggledance-core/src/lib.rs, crates/waggledance-core/tests/fixtures/bee-result-v1/, crates/waggledance-core/tests/bee_result_fixtures.rs | — | — | cargo test -p waggledance-core --no-fail-fast bee_result  |
| wg-3t | Independently test the bee.result/v1 evaluator | crates/waggledance-core/src/bee_result.rs, crates/waggledance-core/tests/bee_result_fixtures.rs | wg-3 | — | cargo test -p waggledance-core --no-fail-fast bee_result |
| wg-4 | Store bee results and show finished, verified and accepted apart | crates/waggledance-core/src/repository.rs, crates/waggledance-core/src/engine.rs, crates/waggledance-core/src/domain.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/main.rs, crates/waggledance/src/cli.rs, crates/waggledance/src/board.rs, crates/waggledance/src/verification.rs | wg-1, wg-3, wg-2 | runs show finished, verified and accepted apart | cargo test -p waggledance -p waggledance-core --no-fail-fast  |
| wg-4t | Independently test result ingest, display and acceptance through CLI and MCP | crates/waggledance/src/verification.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs | wg-4 | — | cargo test -p waggledance --no-fail-fast |
| wg-5 | Record the effective leader mode and end bypass by default for pilot projects | crates/waggledance-core/src/config.rs, crates/waggledance-core/src/project_settings.rs, crates/waggledance/src/paseo.rs, crates/waggledance/src/delivery.rs, crates/waggledance-core/src/repository.rs, crates/waggledance-core/src/engine.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs | wg-4 | pilot projects stop running in bypass; failures never grant | cargo test -p waggledance -p waggledance-core --no-fail-fast  |
| wg-5t | Independently test approve, deny and timeout for CLI and MCP | crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/paseo.rs | wg-5 | — | cargo test -p waggledance -p waggledance-core --no-fail-fast |
| wg-6 | Make ci trigger and detect daemon, binary and hook drift in doctor | .github/workflows/ci.yml, crates/waggledance/src/doctor.rs | — | doctor flags daemon/binary drift and missing bee hooks | cargo test -p waggledance --no-fail-fast doctor  |
| wg-6t | Independently test doctor drift checks and package the release locally | crates/waggledance/src/doctor.rs | wg-6 | — | cargo test -p waggledance --no-fail-fast doctor |

Cell packets for the current slice:

```json
[
 {
  "id": "wg-1",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Guard terminal run statuses, record every transition, cap requeue",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/reaper.rs",
   "crates/waggledance/src/orchestrate.rs",
   "crates/waggledance/src/mcp.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D1 and the requeue cap of D2. (1) Migration 21 in crates/waggledance-core/src/repository.rs (append to the MIGRATIONS list): table run_transitions(id INTEGER PRIMARY KEY, run_id TEXT NOT NULL, from_status TEXT, to_status TEXT NOT NULL, at TEXT NOT NULL, actor TEXT NOT NULL, applied INTEGER NOT NULL, reason TEXT) with index on run_id; column runs.last_signal_at TEXT. (2) update_run_status and finish_run refuse to change a terminal status (done, lost, dismissed, timeout) to a different status: do it in SQL (WHERE id=?1 AND (status NOT IN ('done','lost','dismissed','timeout') OR status=?2)) inside one transaction that also inserts the run_transitions row (applied 0 or 1). Change both to return a typed outcome (e.g. enum StatusWrite { Applied, Refused { current: String }, Missing }) and thread an actor &str (reaper, delivery, await, dismiss, mcp, test) plus optional reason through Engine; update every caller listed by `rg -n 'update_run_status\\(|finish_run\\(' crates` and make each caller log a refusal with tracing::warn, never panic. Successful writes also set last_signal_at. Add Store/Engine fn touch_run_signal(id, at) and call it where delivery records a send and where mail/progress for a run is accepted (search delivery.rs and mail.rs for where a run's leader reply or progress is recorded). (3) requeue_run: refuse when attempts >= 3 (const MAX_RUN_ATTEMPTS = 3 in repository.rs); its caller in delivery.rs then finishes the run as lost with reason 'requeue cap reached' through the guarded path, never sends again. (4) Unit tests in the existing repository/engine test modules: terminal overwrite refused and recorded; same-status late-reply rewrite allowed; blocked->done allowed; working->lost allowed; requeue cap. Keep every existing test passing; adjust call sites in tests for the new signatures. No code comments. Commit with trailer `cell: wg-1`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a terminal status can never be overwritten with a different status",
    "every status write leaves a run_transitions row",
    "requeue stops at 3 attempts"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to what statuses mean beyond D1"
   ],
   "open_choices": [],
   "why": "PRD WD-01",
   "out_of_scope": [
    "reconcile command (wg-2)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-1t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-1"
  ],
  "title": "Independently test the run status guard and requeue cap",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/reaper.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, check wg-1 against CONTEXT D1 and D2 (requeue cap only) and add missing tests in test modules only: (1) reaper capping a run lost after delivery already finished it done leaves it done and records a refused transition; (2) dismiss on a done run is refused; (3) late reply on a lost run keeps lost and stores the transcript; (4) a run at 3 attempts is never re-sent and ends lost with reason; (5) run_transitions rows carry actor and from/to. Red-check one test by reverting the guard locally and restoring it. Run the verify and record counts. No code comments. Commit with trailer `cell: wg-1t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast",
  "must_haves": {
   "truths": [
    "five checks covered by passing tests"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no production code change except a bug the tests expose, reported as a deviation",
    "no code comments"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-2",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-1"
  ],
  "title": "Reconcile silent runs and warn on runs silent over 24 hours",
  "files": [
   "crates/waggledance/src/reconcile.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/doctor.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D2 reconcile. New module crates/waggledance/src/reconcile.rs with a pure fn classify(run, last_signal, now, agent_alive: Option<bool>) -> Verdict { Fresh, AliveSilent, CloseLost, Unknown } (threshold 24h; last signal = max(last_signal_at, updated_at)). A run whose agent liveness cannot be read is Unknown and left alone. Wire a CLI verb `waggledance runs reconcile [--apply] [--project <id>]` (follow how existing `runs` subcommands are declared in cli.rs/main.rs/agent_cli.rs) that lists open runs (status working, queued, blocked) silent >24h with verdicts as JSON; with --apply it closes only CloseLost rows as lost through the guarded Engine path with actor 'reconcile' and reason 'reconcile: no signal >24h'. Agent liveness: paseo agent inspect for paseo:* pane ids (see paseo.rs inspect), herdr snapshot for others; a missing agent means not alive. Add a doctor check `stale runs` that warns with the count of open runs silent >24h, and the same count line in `waggledance status`. Unit tests for classify and for the apply path with an in-memory store and a fake liveness source. No code comments. Commit with trailer `cell: wg-2`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast reconcile && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a live agent's run is never closed",
    "unknown liveness is left alone",
    "dry run writes nothing"
   ],
   "artifacts": [
    "crates/waggledance/src/reconcile.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "never apply to the real registry from tests"
   ],
   "open_choices": [],
   "why": "PRD WD-01 nine stale runs",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-2t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-2"
  ],
  "title": "Independently test reconcile against a copy of the real registry",
  "files": [
   "crates/waggledance/src/reconcile.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning: add tests for an alive-but-silent run (kept, warned), an unknown-liveness run (kept), a blocked run silent 30h with no agent (closed lost), a terminal run (never listed). Then build with `cargo build --profile fast -p waggledance --message-format=json` and resolve the executable path from compiler-artifact.executable; copy ~/.waggledance/registry.db to a fresh dir from mktemp -d and run the dry run against that copy by pointing the binary at the copy's dir (find the data-dir override env or flag in crates/waggledance-core/src/config.rs; if none exists, report that as a deviation and test via the library instead). Report the verdict for each of the 9 old runs listed in CONTEXT baseline. Never write the real registry. No code comments. Commit with trailer `cell: wg-2t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast reconcile",
  "must_haves": {
   "truths": [
    "9 baseline runs each get a verdict on the copy"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no write to ~/.waggledance",
    "no production code change except a bug, reported as a deviation",
    "no code comments"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-3",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Parse bee.result/v1 and derive verification in a pure function",
  "files": [
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance-core/src/lib.rs",
   "crates/waggledance-core/tests/fixtures/bee-result-v1/",
   "crates/waggledance-core/tests/bee_result_fixtures.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "action": "Implement CONTEXT D4 as pure code. New module crates/waggledance-core/src/bee_result.rs: serde types for the bee.result/v1 result described in protocol-v1.md section 2 (unknown fields ignored; schema string parsed into major/minor; parse failure is a typed error, not a panic). A Expectation struct (project, request_id, expected_revision: Option<String>, required criterion ids: Vec<String>). fn evaluate(result: &BeeResult, exp: &Expectation) -> Verdict where Verdict { Verified, Unverified(Vec<Reason>), Rejected(Vec<Reason>) } and Reason is an enum (UnknownSchema, ProjectMismatch, RequestMismatch, MissingCriterion(id), SelfReported(id), MissingEvidence(id), ShaMismatch{expected,got}, CiNotSuccess, ClaimMismatch...). Follow section 3 rules exactly; rejected wins over unverified when a required criterion fails or required CI failed/cancelled. Also fn content_digest(raw_json) -> String (sha256 of canonical serde_json Value) for dedupe, and fn parse_value(&str) that returns UnknownSchema for any schema other than bee.result/1.x. Write fixtures F01..F09 as JSON files under crates/waggledance-core/tests/fixtures/bee-result-v1/ named F01-code-pass.json ... F09-late-result.json plus a README.md stating they are WD-authored placeholders until Beehive's real CLI outputs replace them, and an integration test bee_result_fixtures.rs asserting F01,F02 verified; F05 rejected; F03,F04,F06,F07 unverified; F08 has the same digest as F01 when its content is identical. Add sha2 only if not already a dependency (check Cargo.toml; prefer an existing hash crate). No code comments. Commit with trailer `cell: wg-3`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --no-fail-fast bee_result && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "evaluate is pure and total",
    "self_reported evidence never verifies",
    "unknown schema is unverified"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_result.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no process spawning in this module"
   ],
   "open_choices": [],
   "why": "PRD WD-02",
   "out_of_scope": [
    "storage and display (wg-4)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-3t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-3"
  ],
  "title": "Independently test the bee.result/v1 evaluator",
  "files": [
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance-core/tests/bee_result_fixtures.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "action": "Without reading the implementer's reasoning, check evaluate against protocol-v1.md section 3 and add tests: optional criterion failing does not reject; required CI missing when ci.required is unverified; ci not required ignores ci block; Bee claims verified but WD derives unverified records ClaimMismatch; schema bee.result/2.0 unverified; bee.result/1.3 with extra unknown fields still parses; an empty criteria list with required ids is unverified; garbage JSON is a parse error. Red-check one test. No code comments. Commit with trailer `cell: wg-3t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --no-fail-fast bee_result",
  "must_haves": {
   "truths": [
    "eight checks covered"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no production code change except a bug, reported as a deviation",
    "no code comments"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-4",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-1",
   "wg-3",
   "wg-2"
  ],
  "title": "Store bee results and show finished, verified and accepted apart",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/domain.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/board.rs",
   "crates/waggledance/src/verification.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "action": "Implement CONTEXT D3, D4 storage and D14 record-only. Migration 22: table run_results(id INTEGER PRIMARY KEY, run_id TEXT, request_id TEXT, project_id TEXT NOT NULL, schema TEXT, digest TEXT NOT NULL, raw TEXT NOT NULL, verification TEXT NOT NULL, reasons TEXT NOT NULL, bee_claim TEXT, received_at TEXT NOT NULL, late INTEGER NOT NULL DEFAULT 0, UNIQUE(project_id, request_id, digest)); table run_acceptance(run_id TEXT PRIMARY KEY, state TEXT NOT NULL, actor TEXT NOT NULL, at TEXT NOT NULL, note TEXT) where actor must be 'human' (CHECK constraint). runs gets nullable columns expected_revision TEXT, criteria TEXT (JSON list of required criterion ids). New module crates/waggledance/src/verification.rs: ingest(engine, run_id_or_request, raw_json) parses via waggledance_core::bee_result, builds the Expectation from the run row, evaluates, stores (duplicate digest -> no new row, returns duplicate=true), marks late=1 when the run is already terminal, never changes run status. Fetch path: fn fetch_from_bee(project_root, request_id) runs exactly [<project>/.bee/bin/bee, result, show, --request-id, <id>, --json] with a timeout, no shell, no payload-derived argv beyond the id validated as [A-Za-z0-9._:-]{1,128}; the verb name is a const BEE_RESULT_ARGV so it changes in one place once Beehive confirms it. CLI: `waggledance result ingest --run <id> (--file <path> | --fetch)` and `waggledance result show <run_id>`; MCP tool waggledance_result with the same two actions (follow how waggledance_runs is registered in mcp.rs). `waggledance runs show` and the runs list rows gain three fields: run_state (the existing status), verification (latest stored verdict or 'unverified' with reason 'legacy: no bee.result'), acceptance ('pending' unless a human row exists). `waggledance task <corr> accept` writes run_acceptance with actor human for the corr's newest run, and refuses with a clear message when verification is not verified unless --override-unverified is passed (the override is recorded in note). Nothing blocks dispatch or delivery yet (record-only). Tests: ingest F01 verified, re-ingest duplicate, late result on lost run stays lost, legacy run reads unverified, accept refused on unverified. No code comments. Commit with trailer `cell: wg-4`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "done never shows as verified without a stored verified result",
    "acceptance actor is always human",
    "a late result never reopens a run"
   ],
   "artifacts": [
    "crates/waggledance/src/verification.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no shell, no argv from payload"
   ],
   "open_choices": [],
   "why": "PRD WD-02",
   "out_of_scope": [
    "blocking on verification (owner turns it on later)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-4t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-4"
  ],
  "title": "Independently test result ingest, display and acceptance through CLI and MCP",
  "files": [
   "crates/waggledance/src/verification.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning: drive all nine fixtures F01..F09 through the MCP handler (in-process, like other mcp.rs tests) and assert stored verification and duplicate/late flags; assert a request_id containing ';' or a space is refused before any process spawn; assert task accept on a verified run writes actor human; assert the runs list exposes run_state, verification, acceptance separately for a legacy done run (done/unverified/pending). Red-check one. No code comments. Commit with trailer `cell: wg-4t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast",
  "must_haves": {
   "truths": [
    "nine fixtures driven end to end"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no production code change except a bug, reported as a deviation",
    "no code comments"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-5",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-4"
  ],
  "title": "Record the effective leader mode and end bypass by default for pilot projects",
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance-core/src/project_settings.rs",
   "crates/waggledance/src/paseo.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D5. (1) Migration 23: runs.leader_mode_effective TEXT. After ensure_mode in delivery/paseo, store the mode Paseo reports (inspect) as leader_mode_effective; runs show exposes requested and effective mode. (2) Global config [paseo] gains safe_mode_pilot: Vec<String> (default empty) and safe_mode: String (default \"default\"). leader_mode(): for a project id in safe_mode_pilot with no explicit project mode, return safe_mode instead of bypassPermissions; everything else unchanged. (3) Per-project .waggledance.toml [permissions] allowed_modes: Vec<String> and env_allow: Vec<String>: a requested mode outside allowed_modes is refused at dispatch with an error naming the allowed list (never silently upgraded); env passed to the leader spawn is filtered to env_allow when set (find where the leader process/paseo create gets its env; if WD passes no env at all, record that finding as a deviation and implement the filter at the closest spawn point). (4) Permission requests: confirm that a timeout or an error resolves as deny and grants nothing in both the CLI (`waggledance task <corr> allow|deny`) and MCP paths, including requests raised during waggledance_bee_upgrade; fix any path that grants on failure. Tests: pilot project gets safe mode; non-pilot keeps bypass; disallowed mode refused; env filtered; permission timeout -> deny; allow/deny via CLI and MCP; bee upgrade approval failure grants nothing. No code comments. Commit with trailer `cell: wg-5`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "failure never grants",
    "mode recorded requested and effective",
    "non-pilot behaviour unchanged"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "do not edit ~/.waggledance/config.toml"
   ],
   "open_choices": [],
   "why": "PRD WD-03",
   "out_of_scope": [
    "choosing the pilot list (owner)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-5t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-5"
  ],
  "title": "Independently test approve, deny and timeout for CLI and MCP",
  "files": [
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/paseo.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, add tests: approve, deny, timeout each through CLI parsing+handler and MCP handler; a cross-repo bee upgrade whose approval times out applies nothing; a pilot project's run row records requested and effective modes; config with no safe_mode_pilot leaves every project on the old default. Red-check one. No code comments. Commit with trailer `cell: wg-5t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast",
  "must_haves": {
   "truths": [
    "approve/deny/timeout x CLI/MCP covered"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no production code change except a bug, reported as a deviation",
    "no code comments"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-6",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Make ci trigger and detect daemon, binary and hook drift in doctor",
  "files": [
   ".github/workflows/ci.yml",
   "crates/waggledance/src/doctor.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D8 code half. (1) release.yml is out of scope here: it sits behind an owner-first gate in a separate feature, release-macos-runner. (2) ci.yml has never produced a run (gh api workflows/ci.yml/runs total_count 0) despite on.push main: inspect it for the cause (YAML validity: run `python3 -c 'import yaml,sys;yaml.safe_load(open(sys.argv[1]))' .github/workflows/ci.yml`, trigger filters, comments inside run blocks), fix what you find, and add a job-level `concurrency` and `timeout-minutes`. If you cannot find a file-side cause, say so in the cap; do not invent one. The no-code-comment rule applies to YAML too: remove the comment lines you touch. (3) doctor.rs: add check `binary drift` comparing the running daemon's reported version and its executable path (daemon info) with the waggledance binary first on PATH and with the current exe (version and file mtime/size); warn when they differ. Add check `bee hooks` that, for each registered project with a .bee dir, warns when .bee/bin/bee is missing or not executable or when the project's .claude/settings.json lacks the bee hook entries (look for the hook command strings bee installs; read-only). Unit tests for both verdict functions as pure fns. No code comments. Commit with trailer `cell: wg-6`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast doctor && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && python3 -c 'import yaml;[yaml.safe_load(open(f)) for f in [\".github/workflows/ci.yml\"]]'",
  "must_haves": {
   "truths": [
    "doctor flags drift and missing hooks",
    "ci workflow cause investigated"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no git push, no gh workflow run, no release"
   ],
   "open_choices": [],
   "why": "PRD WD-06",
   "out_of_scope": [
    "proving CI at a pushed SHA (owner gate)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-6t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-6"
  ],
  "title": "Independently test doctor drift checks and package the release locally",
  "files": [
   "crates/waggledance/src/doctor.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning: add doctor tests for matching versions, differing versions, a missing .bee/bin/bee, and settings lacking hooks. Then reproduce (release.yml unchanged here) the release package step locally for x86_64-unknown-linux-musl if the target is installed, else the host target, using the exact build and package commands from release.yml with a private CARGO_TARGET_DIR from mktemp -d; record the artifact name, size and sha256. Do not publish, push or call gh. If actionlint is installed run it on both workflows and record the output. No code comments. Commit with trailer `cell: wg-6t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast doctor",
  "must_haves": {
   "truths": [
    "local package artifact sha256 recorded"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no push, no gh workflow run, no release",
    "no production code change except a bug, reported as a deviation"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 }
]
```

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | Status writes overwrite any status, terminal included | read | crates/waggledance-core/src/repository.rs:583 | `"UPDATE runs SET status=?2, updated_at=?3,` ... `WHERE id=?1"` |
| 2 | finish_run has no terminal guard either | read | crates/waggledance-core/src/repository.rs:732 | `"UPDATE runs SET status=?2, updated_at=?3,` |
| 3 | Requeue increments attempts with no cap | read | crates/waggledance-core/src/repository.rs:541 | `"UPDATE runs SET status='queued', attempts=attempts+1 WHERE id=?1 AND status='working'"` |
| 4 | Default leader mode is bypass | read | crates/waggledance-core/src/config.rs:57 | `mode: "bypassPermissions".into(),` |
| 5 | Nine old working runs exist | ran | sqlite3 -readonly ~/.waggledance/registry.db | `run-0bbd09e2fd49f9ee|beehive|2026-09-20T15:06:18` plus 8 goglbe-tools rows |
| 6 | ci workflow never ran | ran | gh api repos/{owner}/{repo}/actions/workflows/ci.yml/runs | `0` |
| 7 | macOS release job rejected at queue | ran | gh api .../check-runs/149990822810/annotations | `The configuration 'macos-14-arm64-us-default' is not supported` |
| 8 | Migrations are a numbered list ending at 20 | read | crates/waggledance-core/src/repository.rs:1456 | `(20, migration_20_inbox_answered),` |

## Open Questions

- The exact Bee verb that prints `bee.result/v1`. Asked Beehive in run-2195b05b07c8d2d4. WD keeps the argv in one const until then.
- Which call the assistant's 23:30 schedule makes. WD-11 offers a CLI verb and an MCP tool.

## Owner gates

- Push a branch so `ci` runs at a known SHA (WD-06). Without it CI stays "not run".
- Choose the `safe_mode_pilot` projects (WD-03).
- Turn on blocking per project after record-only comparison (D14).
- UAT of the merged result.

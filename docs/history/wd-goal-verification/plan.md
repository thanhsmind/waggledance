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
| 9 | The merged WD reader still parses the superseded bee.result/v1 draft | ran | rg -l "bee.result/v1" crates | `crates/waggledance-core/tests/bee_result_fixtures.rs` |

## Cells — current slice (preview)

Slice 3 (plan rev 3; rev 3 adds wg-14b after wg-14 left identity adopted from the verdict when no request was stored). Slices 1 and 2 (wg-1..wg-13t) are capped and merged at 3ebc2f4.

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| wg-14 | Read bee-verdict/1 from the real Bee CLI and re-check it against the stored request | crates/waggledance-core/src/bee_verdict.rs (new), bee_result.rs, verification.rs, mcp.rs, agent_cli.rs, protocol-v1.md | — | WD reads Bee's real verdict and never upgrades it | cargo test + clippy |
| wg-14b | Store the verify request WD issues and fail closed without one | verification.rs, bee_verdict.rs, mcp.rs, agent_cli.rs, cli.rs, goals.rs, repository.rs, protocol-v1.md | wg-14 | a swapped task or a run with no stored request is never verified | cargo test + clippy |
| wg-14t | Run Bee's real fixtures and CLI output through the WD reader | crates/waggledance-core/tests/fixtures/bee-verdict-v1/ (new), tests/bee_verdict_fixtures.rs (new) | wg-14, wg-14b | F01–F15, X1, X2 and four adversarial cases through the WD reader | cargo test bee_verdict + live bin/bee table |

Cell packets for the current slice:

```json
[
 {
  "id": "wg-14",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Read bee-verdict/1 from the real Bee CLI and re-check it against the stored request",
  "files": [
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance-core/src/lib.rs",
   "crates/waggledance/src/verification.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance/src/verification.rs"
  ],
  "action": "The Bee and WD leaders locked protocol v1 r3.1 (beehive SHA 08075e20c). It replaces WD's bee.result/v1 draft. Move the WD reader to it. (1) New module crates/waggledance-core/src/bee_verdict.rs with serde types. Request `bee-verify-request/1`: schema, request_id, event_id, project, goal_id, task_id, profile, expected_revision (nullable), criteria[{criterion_id, text, required, scope[], evidence_kind}], ci{required: bool, checks: [string], default [\"CI\",\"Windows\"]}, budget, depends_on[], issued_at. Verdict `bee-verdict/1`: schema, request_id, event_id, project, goal_id, task_id, profile, expected_revision (top-level echo), revision{kind, sha, matches_expected}, run_state (finished|running|failed|cancelled), verification (verified|unverified|rejected), acceptance{state: pending_human|accepted|declined|not_required, by, at, scope{goal_id, task_id, revision}, confirmation_ref}, criteria[{criterion_id, required, outcome: pass|fail|missing|stale|not_applicable, evidence_ref (string like bee-test-record:<path>#<sha> or ci:<run_id>@<sha> or artifact:<path>@<sha256>), executor: bee-test|ci:github|rerun:isolated-worktree|reviewer|self-reported|human, observed_at, tests{ran, passed, failed, skipped, exit_code}, reason}], remaining[], reasons[], report{done, proof, left, where}, generated_at, bee_version, duplicate (bool, default false), stale (bool, default false). Unknown fields are ignored. A schema whose major is not 1 is a typed UnknownSchema, never a panic; minor versions parse. (2) WD's own check, a pure fn rederive(verdict, stored_request) -> Derived { verification, reasons: Vec<Reason> }. WD never upgrades: its result is the stricter of Bee's verification and its own (rejected > unverified > verified). WD's own rules: the 7 identity fields (project, goal_id, task_id, request_id, event_id, profile, expected_revision) must equal the stored request verbatim, else unverified identity_mismatch; WD ignores revision.matches_expected and compares revision.sha with expected_revision itself (else wrong_revision); ci.required comes only from the stored request; when it is true a verdict whose CI criteria are missing or not passing cannot be verified (ci_missing / ci_cancelled / ci_failed, failure or timed_out is rejected); every required criterion_id in the stored request must appear with outcome pass and a trusted executor (bee-test, ci:github, rerun:isolated-worktree, reviewer), else unverified (evidence_missing, self_reported, untrusted_executor); skipped tests never count as pass; when Bee's verification differs from WD's, add claim_mismatch. Reason codes use the shared list: unknown_schema_version, dangling_evidence, evidence_missing, ci_requirement_lowered, criteria_changed_since_lock, identity_mismatch, self_reported, untrusted_executor, ci_failed, ci_cancelled, ci_missing, open_p1_review, wrong_revision, stale_result, plus WD-only claim_mismatch; Bee's own reasons are carried through unchanged. Acceptance counts as accepted only when acceptance.state is accepted AND confirmation_ref is non-empty AND scope equals the stored request's goal_id, task_id and expected_revision; human plus declined is declined. (3) Storage and ordering: keep run_results, add the verdict schema; a verdict older in generated_at than the stored newest one for the same request is kept with stale=1 and never replaces the newest; a duplicate (request_id, event_id) stores nothing new. (4) Fetch: the WD verification module runs exactly [<project_root>/.bee/bin/bee, verdict, show, --request-id, <id>, --json] (exit 0 found, 1 none) and for a check [<bee>, verdict, check, --request, <file WD wrote from the stored request>, --json] (exit 0 verdict, 2 usage or unknown schema, whose JSON still parses as unverified). No shell. The id is validated as [A-Za-z0-9._:-]{1,128}. Accept an optional bee binary path override (env WAGGLEDANCE_BEE_BIN) for tests. (5) Keep reading old bee.result/v1 rows as legacy, labelled unverified. CLI `waggledance result ingest` and MCP waggledance_result accept both. (6) Update docs/history/wd-goal-verification/protocol-v1.md to the r3.1 field names, verbs, exit codes and the WD re-check rules above; mark the old draft superseded. Unit tests for each rule above using inline JSON. No code comments. Commit with trailer `cell: wg-14`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "WD never upgrades a Bee verdict",
    "identity, revision and CI requirement are checked against the stored request",
    "acceptance needs state, confirmation_ref and an exact scope"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_verdict.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no shell, no argv from a payload",
    "do not read the beehive repo"
   ],
   "open_choices": [],
   "why": "PRD WD-02, locked protocol r3.1",
   "out_of_scope": [
    "copying the beehive fixture bundle (wg-14t)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-14b",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-14"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "title": "Store the verify request WD issues and fail closed without one",
  "files": [
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/goals.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/repository.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/src/bee_verdict.rs"
  ],
  "action": "wg-14 left a hole: crates/waggledance/src/verification.rs stored_request() synthesizes a request when runs.request is empty and ADOPTS goal_id, task_id, event_id and profile from the verdict, so a verdict for a swapped task passes identity. Nothing in production writes runs.request. Fix both sides. (1) Authoring: add a CLI verb `waggledance result request --run <id> --goal <goal_id> --task <task_id> --event <event_id> --profile <profile> --criterion <id> (repeatable, required>=1) [--expected-revision <sha>] [--ci-required] [--ci-check <name> repeatable, default CI and Windows when --ci-required] [--depends-on <id> repeatable]` and the same fields on the MCP waggledance_result tool (action request). It builds a bee-verify-request/1 (request_id from the run, project from the run, issued_at now), validates ids as [A-Za-z0-9._:-]{1,128}, stores it with set_run_request_body and the expectation (criteria ids, expected_revision), refuses to overwrite a stored body unless it is byte-identical, and prints the request JSON so it can be handed to `bee verdict check --request`. When goals attach (goals.rs attach) and a body exists, goal_id/task_id must match or attach refuses. (2) Fail closed: with no stored body, stored_request never adopts identity from the verdict; rederive caps the result at unverified with reason identity_mismatch (reason text names no stored request). A legacy expectation-only run still reads criteria but can never be verified. (3) The `--check` path writes the request file from the stored body only; no stored body means the check refuses with an error naming `waggledance result request`. Unit tests: swapped task_id, swapped goal_id, swapped event_id, swapped profile each give unverified identity_mismatch against a stored body; no stored body gives unverified even when the verdict is fully passing; request authoring round-trips through Request::from_json; overwrite with a different body refuses. Update protocol-v1.md. No code comments. Commit with trailer `cell: wg-14b`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a verdict is never verified without a stored request WD authored",
    "every identity field is compared with the stored request, never adopted from the verdict",
    "a stored request is never silently replaced"
   ],
   "artifacts": [
    "crates/waggledance/src/verification.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no shell, no argv from a payload",
    "do not read the beehive repo"
   ],
   "open_choices": [],
   "why": "PRD WD-02: WD re-checks Bee against the request it issued; the task-swap adversarial case must fail",
   "out_of_scope": [
    "copying the beehive fixture bundle (wg-14t)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-14t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-14",
   "wg-14b"
  ],
  "title": "Run Bee's real fixtures and CLI output through the WD reader",
  "files": [
   "crates/waggledance-core/tests/fixtures/bee-verdict-v1/",
   "crates/waggledance-core/tests/bee_verdict_fixtures.rs",
   "crates/waggledance/src/verification.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "action": "Without reading the implementer's reasoning. Bee's bundle is at /tmp/bee-wd-exchange/08075e20c/ (fixtures/, bin/bee, outputs/<ID>.json and <ID>.exit, outputs/RUN.md, MANIFEST.sha256). If it is absent, stop and report BLOCKED naming that path. First run `sha256sum -c MANIFEST.sha256` inside it and record the result. Copy fixtures/ and outputs/ (not bin/) into crates/waggledance-core/tests/fixtures/bee-verdict-v1/ and add a SOURCE.md naming beehive SHA 08075e20c, the manifest sha256 and the bee version. Write crates/waggledance-core/tests/bee_verdict_fixtures.rs that, for every fixture, parses Bee's real stored output with the WD reader and re-derives it against the fixture's request file, asserting: F01 and F02 verified; F03 unverified wrong_revision; F04 unverified self_reported; F05 rejected ci_failed; F06 unverified evidence_missing; F07 unknown schema, unverified; F08 duplicate stores one row; F09 stale, the newer verdict is kept; F10 CI requirement lowered gives unverified ci_requirement_lowered; F11 acceptance declined, never accepted; F12 task swapped gives unverified identity_mismatch; F13 dangling ref gives unverified dangling_evidence; F14 unverified ci_cancelled; F15 rejected; X1 and X2 never verified. Add four WD-side adversarial tests built by editing a copy of F01's real output: (a) the verdict says ci.required false while the stored request says true; (b) acceptance by human with state declined; (c) task_id swapped in the verdict; (d) evidence_ref pointing to a record path that does not exist with Bee's verification still saying verified; each must be not verified, and (d) must carry claim_mismatch. Then a live run: with WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee, drive F01, F05, F10, F12 through the WD fetch path in a fresh dir from mktemp -d, the way RUN.md describes, and compare with the stored outputs. Record a table: fixture id, command, Bee exit, Bee verification, WD verification, WD reasons, and the WD SHA (git rev-parse HEAD). Red-check one test. No code comments. Commit with trailer `cell: wg-14t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core -p waggledance --no-fail-fast bee_verdict",
  "must_haves": {
   "truths": [
    "every Bee fixture read through the WD reader",
    "four adversarial cases never verified",
    "live CLI output matches the stored output"
   ],
   "artifacts": [
    "crates/waggledance-core/tests/bee_verdict_fixtures.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no production code change except a bug, reported as a deviation",
    "no code comments",
    "never read the beehive repo directly"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself; PRD asks WD to read Bee's real output",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 }
]
```

## Open Questions

- The exact Bee verb that prints `bee.result/v1`. Asked Beehive in run-2195b05b07c8d2d4. WD keeps the argv in one const until then.
- Which call the assistant's 23:30 schedule makes. WD-11 offers a CLI verb and an MCP tool.

## Owner gates

- Push a branch so `ci` runs at a known SHA (WD-06). Without it CI stays "not run".
- Choose the `safe_mode_pilot` projects (WD-03).
- Turn on blocking per project after record-only comparison (D14).
- UAT of the merged result.

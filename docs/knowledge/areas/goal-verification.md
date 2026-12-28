---
type: bee.area
title: Verification is derived by WD from a bee.result, never taken from Bee's own verification field
description: "bee.result/v1 evaluation: WD re-derives verified, unverified or rejected in a pure function; Bee's verification value is only a claim; self_reported evidence never verifies; unknown schema is unverified"
tags: [verification, bee-result, protocol]
timestamp: 2026-12-18
bee:
  id: goal-verification
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance-core/src/bee_verdict.rs, crates/waggledance/src/goals.rs, crates/waggledance/src/routing.rs, crates/waggledance/src/delivery.rs, crates/waggledance/src/report.rs, crates/waggledance-core/src/config.rs, crates/waggledance/src/nightly.rs, crates/waggledance-core/src/domain.rs, crates/waggledance-core/src/engine.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/cli.rs, crates/waggledance-core/src/bee_result.rs, crates/waggledance-core/tests/bee_result_fixtures.rs, crates/waggledance/src/verification.rs, crates/waggledance/src/report.rs, crates/waggledance-core/src/repository.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/paseo.rs, crates/waggledance/src/delivery.rs, crates/waggledance-core/src/project_settings.rs, crates/waggledance-core/src/config.rs, crates/waggledance/src/upkeep.rs]
  sources: [docs/history/wd-goal-verification/CONTEXT.md, docs/history/wd-goal-verification/protocol-v1.md]
---

# Verification is derived by WD from a bee.result

Read when: a run shows the wrong verification, a result is stored as unverified with a reason you do not expect, or Beehive changes the bee.result field names.

- The rules are CONTEXT D4. `evaluate` in `bee_result.rs` is pure and total: it never spawns a process and never reads a clock.
- Bee's `verification` field is a claim. Any difference from WD's derived verdict is recorded as a `ClaimMismatch` reason, including a derived `Verified`, which is why that variant carries a reason list (protocol-v1 section 5(a)).
- Rejected wins over unverified: a failing required criterion or a failed or cancelled required CI. All reasons are kept in the list.
- `bee.result/v1`, `v1.x` and `1.x` all parse as major 1. Any other major is `UnknownSchema`: `parse_value` returns the typed error, `evaluate_raw` turns it into an unverified verdict.
- `content_digest` canonicalizes key order itself because the workspace enables serde_json `preserve_order`, which makes a plain `Value` print in input order.
- The fixtures under `tests/fixtures/bee-result-v1/` are WD-authored placeholders until Beehive's real CLI output replaces them. Find the expected verdict per file in the fixture README.

## A run without a verdict (2026-12-27)

- Read when: a run reads `no-verdict`, a dependent run started without a verdict, or `result ingest --fetch` answers `ingested: false`.
- Bee drops `bee verify`, `bee verdict` and `bee nav` (owner decision 2026-12-27, relayed by the beehive leader), so most runs will never have a verdict. `no-verdict` means nothing is stored; `unverified` means a stored verdict fell short. Only the second one is a failure.
- `no-verdict` blocks nothing: a dependency that is `done` with no verdict is met once it is settled, `task accept` needs no override (the note says no verdict was stored), the nightly review skips the run, and the report counts it under `no_verdict`. A stored `unverified` still holds a dependent and a stored `rejected` still blocks it.
- Settled means no unanswered question on the dependency's corr and its newest reply or redo run (`<corr>:<n>`) `done`. A leader that asks the user something still ends its run `done`; the missing verdict used to hold the dependent by accident, so without this rule it would start before the human answers.
- A goal whose required runs are done, some without a verdict, and whose artifacts are complete reads `no-verdict`, never `verified`: nobody proved it. An open or lost run without a verdict still keeps the goal unverified and is named by its run status.
- Bee answers a command it does not have with exit 1 and `"kind":"unknown_command"` on stdout, the same exit code `verdict show` uses for "no verdict stored". Match the kind, not the code. `--fetch` and `--check` then store nothing and return the run as it reads now.
- Cost: a dependent no longer waits for a late verdict. With a bee that still has `verdict`, ingest the verdict before the dependency ends if the dependent must wait for it.

## Storage and display (record-only, D14)

- `verification.rs` ingests a result and never writes run status: a result for a terminal run is stored with `late=1` and the run stays terminal. Run state, verification and acceptance are three separate reads; `done` is not verified.
- A Bee acceptance state `not_required` reads pending on every surface (ingest, show, runs), per CONTEXT D3 and protocol-v1 section 5; `AcceptanceState` has no `NotRequired` value, so no surface can print it.
- The expectation comes from the run row (`expected_revision`, `criteria`). When a run has no stored criteria, ingest requires every criterion id the result itself lists. Guess: a result listing none then verifies on project and request match alone; dispatch should store criteria (wd.request/v1) so this fallback stops mattering.
- `run_acceptance.actor` has a CHECK of `human`, so no auto path can write acceptance. `task accept` refuses runs with a stored unverified or rejected verdict unless `--override-unverified`; the override is kept in the note. Adding any acceptance caller means passing through `verification::accept`.
- Fetching runs one fixed argv built from `BEE_RESULT_ARGV` plus the request id, validated to `[A-Za-z0-9._:-]{1,128}`. The verb name is unconfirmed by Beehive; change it only in that const.
- Ingest stores the derived reasons, `ClaimMismatch` included, beside `bee_claim`, so a lagging claim shows in the row's reasons.

## Stored request is the only identity (wg-14b)

- Read when: a bee-verdict/1 reads unverified with `identity_mismatch` and "no stored request", `result ingest --check` refuses, or `goal attach` refuses a run.
- Rejected option: `stored_request` once synthesized a request from the verdict when `runs.request` was empty, adopting goal, task, event and profile from it. A verdict for a swapped task then passed identity, because the comparison was a verdict against itself. With no stored body the verdict is now capped unverified (`rederive_without_request`), acceptance stays pending, and Bee's `rejected` still wins.
- The only writer of `runs.request` is `verification::author_request` (CLI `result request`, MCP `waggledance_result` action `request`). It never replaces a stored body; identical re-authoring is a no-op because `issued_at` is reused from the stored body before the bytes are compared.
- `goal attach` compares the stored body's goal and task with the attach arguments. A run with no body attaches as before.

## Leader mode and permissions (D5)

- Read when: a leader starts in an unexpected mode, a dispatch is refused for its mode, or a permission answer seems to have granted something.
- Bypass is the global default. `leader_mode` in `paseo.rs` swaps it for `[paseo] safe_mode` only for a project id in `safe_mode_pilot` with no explicit project mode; a file mode always wins, so a pilot project can still opt back in by writing it. The pilot list is the owner's choice, never set by code.
- A run keeps the requested mode (resolved, not just a dispatch override) and the effective mode in two columns, because `leader_mode` is the override column and rewriting it would break follow-up routing. Effective comes from the Paseo runtime-mode read: `AgentState` carries no mode. A skipped check (empty mode) records no effective mode.
- A mode outside `[permissions] allowed_modes` is refused at dispatch and again before delivery starts a leader; it is never swapped for an allowed one. An empty mode passes, since it sends no flag.
- WD passes the leader only its three `WAGGLEDANCE_*` env vars through `--env`, never the daemon's environment. `env_allow` filters those three, so a list that omits `WAGGLEDANCE_ROLE` removes it from the leader.
- Every permit failure, timeout included, returns an error and leaves the request unanswered, which is deny: nothing in `waggledance_task` grants on failure. `waggledance_bee_upgrade` raises no permission request; its only approval is `apply: true` with a non-empty `projects` list, and any malformed approval errors before anything runs.

## Run dependencies (D6)

- Read when: a queued run never starts, a run sits `blocked` with a dependency reason, or a replayed request_id seems to lose its `depends_on`.
- Only a leader run can wait: it is the one path that sits `queued` for delivery. `depends_on` with a pane or preset target is refused, because that dispatch sends at once and has no queued state to hold.
- The run row and its `run_deps` rows are written in one transaction (`insert_leader_run_after`). A second write after the insert left a window where a delivery tick could send the run before its dependencies existed. A replayed request_id inserts nothing, dependencies included.
- Delivery decides in `dependencies_met` through the pure `dependency_gate` in `domain.rs`: every dependency either verified, or done and settled with no stored verdict, is Ready, one rejected, lost, dismissed, timeout or missing is Blocked (the run goes `blocked` with a reason naming it, never sent), anything else waits. A dependency that is `done` with a stored unverified verdict waits indefinitely: a later verdict can still verify it.
- A cycle cannot form among stored rows, since a new run has no dependents yet; the only cycle a dispatch can ask for is a run naming its own request_id, refused as a cycle before any row is written. Revisit this if a verb ever edits dependencies of an existing run.

## Report (D7)

- Read when: a `waggledance report` number looks wrong, or cost prints `unknown` and you expected a figure.
- Cost is `unknown` on purpose. Per-run usage is read from agent transcript files keyed by session id, and no table joins it to a run id; `ReportRun.cost` stays `None` until one exists. A `0` there would claim a measurement nobody made. Cost per verified goal is `undetermined` at zero verified, `unknown` when verified is above zero but cost is unknown.
- The window is runs created or updated inside it plus every open run, because the stale runs the report exists to expose are older than any window. The `rules` key in the output names each derivation; find the exact wording there, not here.
- Human wait counts an open `blocked` interval up to now (a guess at intent: a run waiting on a human still costs the human's time). No migration was needed: everything comes from `runs`, `run_transitions` and `run_results`.

## Limits (D10)

- Read when: a queued run never starts while the fleet looks idle, upkeep stays queued, or `waggledance status` shows a limits warning.
- Every `[limits]` key is optional and absent means unlimited; with none set, delivery builds an empty capacity and behaves as before.
- Upkeep is recognised by a `request_id` that starts `upkeep-`, not by a stored priority. A priority column would need a migration and a second source of truth beside the id upkeep already mints; no migration was added. A `priority=owner` argument is therefore not a separate input: any run without that prefix is owner work.
- Owner work skips only `max_active_upkeep` (and the budget). The global and per-project caps hold it too. Delivery sends owner runs before upkeep each tick, so a shared slot goes to the owner.
- The budget reads the same `ReportRun.cost` as the report. While that is `unknown` the budget is not enforced and status warns; treating unknown as zero spent would claim a measurement nobody made. A known overspend queues upkeep only (a reading of D10, not a stated rule).
- A held run stays `queued` and carries a header line naming the cap; active means `working` or `blocked` on a Paseo leader.

## Cross-project goals (D12)

- Read when: a goal reads unverified and you need to know why, or a goal verb seems to have added a duplicate.
- `evaluate` in `goals.rs` is pure over a loaded `Goal` and a run-to-verification lookup; the lookup is `verification::facts`, so a goal is only as verified as its runs are. A required task with no attached run is a reason, not a pass.
- Artifacts verify by subject: some one subject must hold every required kind. Kinds spread over different subjects never combine; the reasons name each subject and what it lacks. A goal with no required kinds asks nothing of artifacts.
- Idempotence is the table keys, not code: `UNIQUE(goal_id, project_id, task_id)` and `UNIQUE(goal_id, kind, subject)` with upserts. A repeated `create` ignores a changed title; a repeated `artifact` replaces the ref. `attach` to a task not listed at create adds it as required, which is a guess at what an owner wants.
- No verb accepts a goal. Acceptance stays human-only like run acceptance; a future accept path must go through the same actor check rather than a new one.

## Nightly review (D13)

- Read when: a nightly review dispatched twice, a project got no signal, or the trigger seems to need a schedule.
- The event id is the idempotency key: its stored report is returned verbatim and nothing dispatches. A dispatch error aborts before the report is stored, so a replay finishes the rest; the per-project request id `nightly:<event>:<project>` makes the projects already sent dedup to their existing run. The id may not contain a colon, which keeps that derivation unambiguous and keeps the dispatch out of the WD hand-off path.
- WD never schedules this: the assistant's own 23:30 trigger calls the verb. No timer, cron or upkeep entry was added, and none should be to make it self-run.
- The window starts at the previous review's `created_at` (else 24 hours, or `--since`). A `done` run counts as a failure when a result is stored and the latest one is not verified; an open run when it is stale. The stale rule duplicates `report.rs`; share it if either changes.
- The re-measure compares failure counts per project with the previous stored report, so a project with no failures now still shows `current: 0`.

## Provider routing (D11)

- Read when: a leader started on an unexpected provider, a run shows a fallback reason, or `[routing]` seems ignored.
- No `[routing]` providers means today's path: `[paseo] provider` or the first listed one. A provider pinned per project or per run (`provider` in settings or the run's runtime override) also bypasses the policy; that is a guess at the owner's intent, since D11 names no pin.
- `pick` ranks by an optional `order` (default: list position), then score descending, then cost ascending. With no `order` set the list position is unique, so score and cost only matter between entries that share an explicit `order`; that is the one reading of "policy order, then score, then cost" that keeps the last two keys meaningful.
- Fallback fires only when no leader agent exists yet and the error is a Paseo spawn, failed or reported error. Anything after an agent exists goes the old settle path: a retry there would start a second leader.
- Each provider is tried once per delivery attempt; the exclusion list is not stored, so a requeued run starts the policy over. The run keeps the last provider tried and the joined reasons.
- The route is recorded on every spawned run, routed or not (provider column, fallback reason null), so the report's per-provider counts have no gap; runs from before the migration count as `unrouted`.


## Every evidence ref resolves; acceptance needs a resolved human confirmation (wg-14c)

- Read when: a bee-verdict/1 reads unverified with `dangling_evidence` although its refs look well formed, or an `accepted` verdict reads pending.
- A well-formed ref is not evidence. `EvidenceResolver` (`bee_verdict.rs`) must resolve each one: `bee-test-record:<path>#<sha>` needs `sha` equal to the revision and a record with that `head`, `green: true` and every command exit 0; `artifact:<path>@<sha256>` needs the file's sha256; `ci:<run_id>@<sha>` needs an all-digit id, `sha` equal to the revision and a CI check that passes.
- Paths resolve only as plain relative components under the canonical project root; `..`, absolute paths and symlinks that leave the root fail.
- The production CI check runs one fixed argv, `gh run view <id> --json headSha,status,conclusion,workflowName,jobs`, without a shell, and accepts only `completed` + `success` at the same `headSha` from the named check (see the fixture-evidence rules below). A failing ci ref lands in the CI reasons, not as a dangling ref.
- A run whose project has no root gets `RefuseAll`: every ref fails, so nothing verifies and nothing is accepted.
- `accepted` counts only for `by: human` plus `confirmation:<path>@<sha256>` whose file hashes to that digest and holds exactly `state: accepted`, `by: human` and the run's `goal_id`, `task_id` and `revision`. Any other confirmation shape reads pending; `by: agent` is never accepted; `declined` stays declined. This ref shape is WD's proposal to Beehive (run-5fe93b12433fa7b5); until Bee agrees, Bee's own refs read pending.
- A hash proves content and scope, never that a human with authority decided: any agent in the project can write a matching confirmation file. So `acceptance_state` also needs a `HumanDecisions` source to return accepted for the exact scope; production passes `NoTrustedSource`, so a verdict reads pending until the owner picks a source (owner gate). A trusted declined for the scope reads declined. A request with no required criterion and no required CI reads unverified with `evidence_missing`, never verified.

## Fixture evidence and replays never read verified or latest (wg-47, plan rev 28)

- Read when: a verdict with fixture or ref-less CI data reads verified, a live CI check passes the wrong workflow, a later honest verdict is not latest, or a replayed or legacy result replaces a verdict. Owner request improve-261219-wd02-fixture-evidence-boundary-v1.
- Rule 1: with `request.ci.required`, a CI criterion that passes with no well-formed `ci:` ref (none, empty or bare `ci:`) reads unverified with `ci_missing` naming the criterion. Payload fields such as `evidence_mode: fixture` or a `fixture_evidence` reason carry no weight either way: WD only counts its own reason codes, so the ref is the only door.
- Rule 2: the live check passes only a completed success at the claimed `headSha` whose `workflowName` or one of its job names equals the criterion id, case-insensitive and exact. A green run of another workflow at the same sha proves nothing about this check. The criterion id is the check name, so a required criterion carrying a `ci:` ref is matched the same way; name such criteria after the workflow or job. The parse is the pure `ci_run_accepted` so tests feed fake gh output.
- Rule 3: a verdict whose `generated_at` is more than 300 s after its `received_at` is stored stale and never newest, because the payload picks `generated_at` and a far-future value would otherwise hide every later honest verdict. The 300 s is a guessed clock-skew allowance, not a measured one.
- Rule 4: a `bee.result` (legacy) row ingested after a verdict row for the same request is stored stale, so it never becomes latest; the verdict stays what result show and facts read. A replayed event id stores nothing, and an older `generated_at` is stored stale, so a replay carrying `accepted` cannot change the latest row or acceptance.
- Tightened by wg-48 after wg-47t (reports/wg-47t.md) found four holes:
  - Rule 1 narrows: with required CI a pass counts only through `ci:<run>@<sha>`; a `bee-test-record:` or `artifact:` ref, whatever the executor, reads unverified with `ci_missing`, because a local record is not a real CI run at the same SHA (D2).
  - Rule 3 narrows: a `generated_at` that does not parse as RFC3339 with an offset (`zzzz`, `9999-12-31`, a zone-less datetime) is stored stale and never newest; the string-order fallback let junk outrank every honest verdict (D1). The skew is compared as a duration, so 300.1 s is stale and 299.9 s is not, where whole-second truncation let up to 300.99 s through (D3).
  - A check name matched through a job counts only when that job's own conclusion is `success`; a skipped, cancelled or failed job of that name does not pass. A `workflowName` match keeps the run conclusion (D4).
- Limits, not fixed here: the legacy evaluator's `legacy_verdict` in the ingest response can still say verified (the stored value is unverified); verdicts with an empty `event_id` collapse into one dedup key.
- Rejected: matching only on `headSha`. It was the old check and accepted any workflow's success at that sha.

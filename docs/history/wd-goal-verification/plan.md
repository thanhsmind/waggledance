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

Slice 2 (plan rev bump): wave 1 (wg-1..wg-6 with testers) is capped at 4f550d5. This slice adds wg-3b (claim-mismatch fix found by wg-3t) and the P1/P2 cells. Cells that add a migration run in one chain: wg-7 → wg-8 → wg-9 → wg-10 → wg-11 → wg-12 → wg-13, each after the previous tester.

| id | title | deps |
|---|---|---|
| wg-3b | Record a claim mismatch in both directions | wg-3t |
| wg-3bt | Independently test claim mismatch recording | wg-3b |
| wg-7 | Hold dependent runs until their dependencies are verified | wg-5t |
| wg-7t | Independently test run dependencies | wg-7 |
| wg-8 | Print a seven-day verification report | wg-7t |
| wg-8t | Independently test the seven-day report | wg-8 |
| wg-9 | Choose how a run continues from its facts | wg-8t |
| wg-9t | Independently test continuation choice | wg-9 |
| wg-10 | Cap concurrent runs and daily budget, queue upkeep first | wg-9t |
| wg-10t | Independently test concurrency caps under upkeep load | wg-10 |
| wg-11 | Verify a cross-project goal by its tasks and artifacts | wg-10t |
| wg-11t | Independently test cross-project goal verification | wg-11 |
| wg-12 | Accept the nightly review trigger once per event | wg-11t |
| wg-12t | Independently test the nightly review trigger | wg-12 |
| wg-13 | Route by provider policy and fall back with a recorded reason | wg-12t |
| wg-13t | Independently test provider routing and fallback | wg-13 |

```json
[
 {
  "id": "wg-3b",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-3t"
  ],
  "title": "Record a claim mismatch in both directions",
  "files": [
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance-core/tests/bee_result_fixtures.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "wg-3t found that evaluate records ClaimMismatch only when Bee claims verified and WD derives otherwise; protocol-v1.md section 5(a) says any mismatch between Bee's verification claim and WD's derived verdict is logged. Record it whenever the claim differs from the derived verdict (verified/unverified/rejected in any combination), and add tests for unverified->verified and rejected->verified. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-3b`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "any difference between Bee's claim and WD's verdict yields ClaimMismatch"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD protocol: WD re-derives, Bee's claim is compared and logged",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-3bt",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-3b"
  ],
  "title": "Independently test claim mismatch recording",
  "files": [
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance-core/tests/bee_result_fixtures.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: every pair of (Bee claim, WD verdict) over verified/unverified/rejected: equal pairs record no ClaimMismatch, each of the six unequal pairs records one; a missing Bee claim records none. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-3bt`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-7",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-5t"
  ],
  "title": "Hold dependent runs until their dependencies are verified",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/orchestrate.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D6. Migration: table run_deps(run_id TEXT NOT NULL, depends_on TEXT NOT NULL, PRIMARY KEY(run_id, depends_on)). Dispatch (orchestrate.rs dispatch_run, MCP run_dispatch, CLI dispatch) accepts depends_on: a list of run ids or request ids of the same project resolved to run ids; unknown id refused; a cycle (including self) refused with a clear error before any row is written. A run with an unmet dependency stays queued and delivery never sends it; it becomes deliverable only when every dependency's verification (from wg-4's store) is verified. A dependency that ends rejected, lost, dismissed or timeout marks the dependent run blocked with reason naming the dependency, never sends it. Replaying an existing request_id returns the existing run id (idx_runs_request) and never inserts a second row, deps included. Show deps and their state in `runs show`. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-7`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a run is never sent while a dependency is not verified",
    "cycles are refused at dispatch",
    "replaying a request_id creates no second run"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-04",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-7t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-7"
  ],
  "title": "Independently test run dependencies",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/orchestrate.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: A->B chain holds B queued until A verified; A verified releases B; A rejected blocks B with reason; self-dependency and A->B->A cycle refused with no rows written; unknown dependency refused; same request_id dispatched twice returns one run; record-only rollout (D14) still applies where it bears on blocking. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-7t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-8",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-7t"
  ],
  "title": "Print a seven-day verification report",
  "files": [
   "crates/waggledance/src/report.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D7 as `waggledance report [--days N]` (default 7), CLI + agent JSON + MCP tool waggledance_report. Per project and total over the window: verified, unverified, rejected, lost, timeout, stale (open runs with last_signal_at or updated_at older than 24h), redo count (runs with follow_up_of set, or attempts>1; name the rule in the output), human wait time (sum and median of time runs spent blocked waiting on a human, from run_transitions into and out of blocked; unknown when no rows), cost (sum from any per-run usage that joins by run id; if no join exists print `unknown`, never 0), cost per verified goal (`undetermined` when verified is 0). Pure aggregation in report.rs over rows read by a new Store fn; test the aggregation with an in-memory fixture DB that seeds runs, transitions and verification rows and asserts every number. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-8`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "missing cost prints unknown",
    "cost per verified prints undetermined when verified is 0",
    "numbers match a seeded fixture DB"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-05",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-8t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-8"
  ],
  "title": "Independently test the seven-day report",
  "files": [
   "crates/waggledance/src/report.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: seeded DB with a run outside the window is excluded; stale counts only open runs silent >24h; verified 0 gives undetermined; no usage gives unknown; a run moving blocked->working->done contributes its blocked span to human wait; --days 1 narrows the window; JSON output keys are stable. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-8t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-9",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-8t"
  ],
  "title": "Choose how a run continues from its facts",
  "files": [
   "crates/waggledance/src/continuation.rs",
   "crates/waggledance/src/orchestrate.rs",
   "crates/waggledance/src/paseo.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D9. continuation.rs: pure fn choose(facts) -> Continuation { Resume, Steer, Handoff, Recover, Fresh } with a reason, from facts: previous run status and verification, whether its session/pane is alive (session_id, set_run_session in repository.rs), whether the caller asked follow_up_of or steer (steer_task/is_steer in paseo.rs), profile (a reviewer/review profile always Fresh), context exhaustion flag when known. Criteria travel with the run: store the request's criteria with the run (reuse the wd.request/v1 request stored by wg-4 if present, else a run_requests table) so a Fresh or Handoff continuation re-sends the same criteria. Wire choose into the dispatch path where follow_up_of is handled (find with `rg -n follow_up_of crates/waggledance/src`), record the chosen continuation and reason on the run, and show it in `runs show`. Table-driven unit tests for choose. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-9`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a reviewer run always gets a fresh session",
    "criteria survive a fresh or handoff continuation",
    "the chosen continuation and reason are recorded on the run"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-07",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-9t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-9"
  ],
  "title": "Independently test continuation choice",
  "files": [
   "crates/waggledance/src/continuation.rs",
   "crates/waggledance/src/orchestrate.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: interrupted run with live session -> Resume; live pane mid-task with steer -> Steer; dead session with unfinished criteria -> Recover or Handoff per CONTEXT D9 and the same criteria re-sent; reviewer profile with a live session still Fresh; a fresh continuation carries every criterion id of the original request. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-9t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-10",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-9t"
  ],
  "title": "Cap concurrent runs and daily budget, queue upkeep first",
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D10. Config `[limits]` in config.rs: max_active_global, max_active_per_project, max_active_upkeep, daily_budget_usd; every key optional, absent means unlimited (behaviour unchanged). Delivery checks the caps before sending a queued run: over a cap the run stays queued with notice naming the cap. Owner-priority work (a dispatch with priority=owner, or any dispatch whose caller is not upkeep) may exceed max_active_upkeep but not the global cap; upkeep runs (upkeep.rs tick_project) queue first when over any cap. Daily budget uses the same cost source as the report (wg-8); unknown cost never counts as zero spent for blocking: when budget is set and cost is unknown, warn in status/doctor and do not block. Show current counts vs caps in `waggledance status`. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-10`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "over a cap upkeep queues and owner work still starts",
    "absent [limits] changes nothing"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-08",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-10t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-10"
  ],
  "title": "Independently test concurrency caps under upkeep load",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance-core/src/config.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: load test: ten upkeep runs with max_active_upkeep=2 leaves 8 queued while an owner dispatch still sends; per-project cap holds one project without stalling another; no [limits] section sends everything as before; budget set with unknown cost does not block and warns. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-10t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-11",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-10t"
  ],
  "title": "Verify a cross-project goal by its tasks and artifacts",
  "files": [
   "crates/waggledance/src/goals.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D12. Migration: goals(id TEXT PRIMARY KEY, title, created_at), goal_tasks(goal_id, project_id, task_id, run_id NULL, required INTEGER, UNIQUE(goal_id, project_id, task_id)), goal_artifacts(goal_id, kind, subject, project_id NULL, ref TEXT, recorded_at, UNIQUE(goal_id, kind, subject)), goal_requirements(goal_id, artifact_kind) listing required artifact kinds. Verbs: `waggledance goal create --id --title --task project:task_id ... --require-artifact raw_transcript --require-artifact summary`, `goal attach --id --project --task --run`, `goal artifact --id --kind --subject --ref`, `goal show --id`. Goal verdict (pure fn): verified only when every required task's run is verified (wg-4 verification) and, for some subject, every required artifact kind is present for that same subject; otherwise unverified with reasons listing what is missing. Retrying any verb with the same keys never creates a duplicate row. Goal acceptance stays human-only like run acceptance. Simulate the meeting pipeline in tests: three projects verified, summary missing for meeting m1 -> unverified naming summary; raw_transcript for m1 and summary for m2 -> unverified; both for m1 -> verified; retry attach/artifact -> no duplicates. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-11`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a goal with a missing summary is not verified",
    "artifacts must match the same subject",
    "retries never duplicate"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-10",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-11t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-11"
  ],
  "title": "Independently test cross-project goal verification",
  "files": [
   "crates/waggledance/src/goals.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: meeting pipeline: three task runs verified but summary missing blocks; artifacts for different meetings do not combine; one task run rejected makes the goal not verified; same goal create twice is idempotent; goal show lists missing items by name. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-11t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-12",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-11t"
  ],
  "title": "Accept the nightly review trigger once per event",
  "files": [
   "crates/waggledance/src/nightly.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D13. `waggledance nightly-review --event-id <id> [--since <rfc3339>]` (CLI, agent JSON, MCP tool waggledance_nightly_review). Migration: nightly_reviews(event_id TEXT PRIMARY KEY, created_at, report_json). Same event id again returns the stored report, never a second one and never a second dispatch. The review aggregates since the previous review (or 24h): lost/timeout/rejected/unverified runs and stale runs per project, with reasons from run_transitions and verification. For each project with failures it hands a signal to that project's leader through the existing leader dispatch door with request_id `nightly:<event_id>:<project>` (so a replay dedups via idx_runs_request) and a short task listing the failures; it never edits any framework file and creates no schedule (no timer, no cron, no upkeep entry). The report lists per project: failures, the dispatched run id, and a re-measure section comparing counts with the previous review. Tests use a fake dispatcher. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-12`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "one event id yields one report and one dispatch per project",
    "WD creates no schedule"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-11",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-12t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-12"
  ],
  "title": "Independently test the nightly review trigger",
  "files": [
   "crates/waggledance/src/nightly.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: same event id twice -> one report, dispatch called once per project; a project with no failures gets no dispatch; request_id format is nightly:<event>:<project>; re-measure compares with the previous stored review; no code path writes a schedule or a framework file (assert by fake dispatcher and DB rows). Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-12t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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
  "id": "wg-13",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-12t"
  ],
  "title": "Route by provider policy and fall back with a recorded reason",
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance/src/routing.rs",
   "crates/waggledance/src/orchestrate.rs",
   "crates/waggledance/src/paseo.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/mcp.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Implement CONTEXT D11 (P2). Config `[routing]` with an ordered list of providers, each {provider, score, cost_per_run_usd, enabled}; absent means today's single provider ([paseo] provider, config.rs:42) unchanged. routing.rs: pure fn pick(policy, availability, excluded) -> Option<(provider, reason)> ordering by policy order then score desc then cost asc, skipping unavailable or excluded. On a provider error at spawn (find where paseo spawns the leader agent), retry with the next provider in policy, at most once per provider, and record on the run the provider used plus a fallback reason. Add provider and fallback_reason columns via migration. The report (wg-8) shows runs per provider and fallbacks vs the baseline of zero. Wire any new verb the way an existing verb is wired: find one with `rg -n 'Runs\\b|fn runs' crates/waggledance/src/cli.rs crates/waggledance/src/main.rs crates/waggledance/src/agent_cli.rs crates/waggledance/src/mcp.rs` and mirror it (CLI subcommand, agent_cli JSON verb, MCP tool). A migration appends the next number to MIGRATIONS in repository.rs (list near SCHEMA_VERSION) and bumps SCHEMA_VERSION. No code comments. Commit with trailer `cell: wg-13`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "fallback stays within policy",
    "the fallback reason is recorded on the run",
    "no [routing] changes nothing"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to locked CONTEXT decisions",
    "keep Pi Durable, spool retry and mail flow intact"
   ],
   "open_choices": [],
   "why": "PRD WD-09",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-13t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "affects_skills": [],
  "affects_specs": [],
  "deps": [
   "wg-13"
  ],
  "title": "Independently test provider routing and fallback",
  "files": [
   "crates/waggledance/src/routing.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test the behaviour against CONTEXT.md and add tests: policy order respected; disabled provider skipped; tie on order broken by score then cost; first provider errors -> second used and reason recorded; all fail -> run lost or blocked with reason, never a provider outside policy; no [routing] section behaves as before. Red-check one test (break the code, watch it fail, restore). No code comments. Commit with trailer `cell: wg-13t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "every listed check is covered by a test that passes"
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

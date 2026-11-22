---
mode: standard
artifact_contract: bee-plan/v2
---

# upkeep-tick — Plan

## Summary

`waggledance serve` gains an upkeep loop. Every `[upkeep] interval_minutes` it
asks each registered project's bee `bee upkeep due --json` and hands each due
item's `invoke` to that project's leader, once per project+kind+hour, and never
while an earlier one for the same kind still runs. `waggledance status` shows
the last tick and the last dispatch per project+kind. Playbook:
`skills/bee-planning/playbooks/feature.md`, situation `skills/bee-planning/playbooks/feature/feature.md`.

## Requirements

- R1 the loop runs in the daemon, off unless `[upkeep]` is set (D1, D7).
- R2 a project whose bee exits 10 gets exactly one leader dispatch per due kind per window (D3, D4, D5).
- R3 exit codes other than 0 and 10 skip the project for the tick and log one line (D3).
- R4 a per-project opt-out in `.waggledance.toml` (D2).
- R5 status names the last tick and last dispatch per project+kind (D6, D8).
- R6 docs say how the owner turns it on.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | Dispatch already dedupes on request_id per project | read | `crates/waggledance/src/mcp.rs:1286-1288` | `match engine.run_by_request(&project.id, request_id) {` |
| 2 | The runs table refuses a second row for the same project+request_id | read | `crates/waggledance-core/src/repository.rs:155` | `ON CONFLICT(project_id,request_id) WHERE request_id IS NOT NULL DO NOTHING` |
| 3 | The process runner keeps only success, not the exit code | read | `crates/waggledance-core/src/process.rs:44` | `pub ok: bool,` |
| 4 | The highest migration was 16; this feature adds 17 | read | `crates/waggledance-core/src/repository.rs:1126` | `pub const SCHEMA_VERSION: i64 = 17;` |
| 5 | The intake loop skips missed ticks, the precedent D7 copies | read | `crates/waggledance/src/intake.rs:497` | `ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);` |
| 6 | bee in this repo answers the verb with exit 10 and the v1 schema | ran | `.bee/bin/bee upkeep due --json; echo exit=$?` | `"schema": "bee-upkeep-due/v1"` … `exit=10` |

## Approach

Data shape first (`bee-principle-foundational-thinking`, `bee-principle-model-the-domain`):

```rust
pub enum Probe { NoBee, NothingDue, Due(Vec<DueItem>), Skipped(String) }
pub struct DueItem { pub kind: String, pub invoke: String }
pub enum KindOutcome { Dispatched { request_id, run_id }, Running { run_id }, Failed(String), InvalidKind }
```

`trait Prober { fn probe(&self, root: &Path) -> Probe }`; the real one wraps
`run_with_deadline` and parses JSON once at the edge
(`bee-principle-boundary-discipline`); `pass(engine, prober, dispatcher, now)`
holds the decisions and is what tests drive. Dispatch reuses
`intake::Dispatcher` (one door to `waggledance_dispatch`). The window dedupe
rests on claims 1–2, so no new lock is built; the running-skip (D5) reads
`upkeep_dispatches` → `runs` by run_id before dispatching. Status reads the two
new tables plus live `runs` status (D6, `bee-principle-single-source-of-truth`).

Architect skipped: the anphabe intake loop (`intake.rs`) is the shape in use, a
tick + pure pass + trait fakes; this copies it rather than drawing a second
design. Statechart skipped: each invariant is one guard (window = DB unique
index from claim 2; running = one lookup before the call), and both are tested
on the real pass.

Throughput checkpoint:
- Blocking first steps: the merged gate; ut-1 before ut-2.
- Independent workstreams: ut-3 (docs) runs beside ut-1, disjoint files, written from D1–D8.
- Shared mutable state: `runs` and the two new tables; one writer, the pass, sequential per project.
- Smallest safe decomposition: one code worker for ut-1, since config, migration, loop and status are coupled by one data shape.

## Role assignments

```json
{
  "schema_version": "1.0",
  "runtime": "claude",
  "roster_sha256": "cd477eb57b66a0cef7310533c504a43a20e8b19e131431e73112bda9a9f114c8",
  "stages": [
    {
      "stage": "plan",
      "classification": "required",
      "role": "plan",
      "reason": "this plan, drafted by the leader"
    },
    {
      "stage": "code",
      "classification": "required",
      "role": "code",
      "reason": "ut-1 implements the loop"
    },
    {
      "stage": "test",
      "classification": "required",
      "role": "test",
      "reason": "ut-2 independent tester"
    },
    {
      "stage": "docs",
      "classification": "required",
      "role": "docs",
      "reason": "ut-3 owner docs and knowledge"
    },
    {
      "stage": "read",
      "classification": "conditional",
      "role": "read",
      "condition": "a multi-file lookup is delegated",
      "reason": "gathers only"
    },
    {
      "stage": "extraction",
      "classification": "conditional",
      "role": "extraction",
      "condition": "a single-fact lookup is delegated",
      "reason": "cheap reader"
    },
    {
      "stage": "review",
      "classification": "conditional",
      "role": "review",
      "condition": "the user invokes bee-reviewing",
      "reason": "agents-review-user-invoked"
    },
    {
      "stage": "generation",
      "classification": "not-applicable",
      "role": "generation",
      "reason": "every cell names its role"
    },
    {
      "stage": "deploy",
      "classification": "not-applicable",
      "role": "deploy",
      "reason": "no release"
    },
    {
      "stage": "advisor",
      "classification": "not-applicable",
      "role": "advisor",
      "reason": "standard lane, no advisor consult"
    },
    {
      "stage": "supervisor",
      "classification": "not-applicable",
      "role": "supervisor",
      "reason": "herding cockpit role, not used"
    },
    {
      "stage": "lane-1",
      "classification": "not-applicable",
      "role": "lane-1",
      "reason": "one design with repo precedent (intake loop)"
    },
    {
      "stage": "lane-2",
      "classification": "not-applicable",
      "role": "lane-2",
      "reason": "no blind lanes"
    },
    {
      "stage": "lane-3",
      "classification": "not-applicable",
      "role": "lane-3",
      "reason": "no blind lanes"
    },
    {
      "stage": "hat-facts-gaps",
      "classification": "not-applicable",
      "role": "hat-facts-gaps",
      "reason": "hat wave skipped: clear fully specified ask"
    },
    {
      "stage": "hat-risks",
      "classification": "not-applicable",
      "role": "hat-risks",
      "reason": "hat wave skipped"
    },
    {
      "stage": "hat-value",
      "classification": "not-applicable",
      "role": "hat-value",
      "reason": "hat wave skipped"
    },
    {
      "stage": "hat-alternatives",
      "classification": "not-applicable",
      "role": "hat-alternatives",
      "reason": "hat wave skipped"
    },
    {
      "stage": "hat-user-impact",
      "classification": "not-applicable",
      "role": "hat-user-impact",
      "reason": "hat wave skipped"
    },
    {
      "stage": "design",
      "classification": "not-applicable",
      "role": "design",
      "reason": "no rendered UI"
    },
    {
      "stage": "writer",
      "classification": "not-applicable",
      "role": "writer",
      "reason": "docs role covers the docs cell"
    }
  ]
}
```

## Risk map

| Risk | Mitigation |
|------|------------|
| A leader run never leaves `working`, so a kind stays skipped | Accepted: the board run reaper owns stale runs; status shows the run id and status so the owner sees it |
| An old bee without the verb exits non-0/10 every tick | D3: one warn line per project per tick, no dispatch |
| Project ids with `_` or `%` break a LIKE prefix | D6 keys by (project_id, kind) columns; no LIKE is used |
| A slow bee blocks the pass | 60 s deadline per probe (D3) |

## Cells

- **ut-1** — implement D1–D8 in code with unit tests for the pass.
- **ut-2** — independent test cell: dedupe across two ticks in one window, running-skip, exit 0, exit 10, other exits and garbage JSON skip with a log line, no-bee, opt-out; one test through a real script as `.bee/bin/bee`; a live drive of `waggledance upkeep run` + `waggledance status` in a disposable HOME.
- **ut-4** — rev 1: correct three doc lines ut-2's parity check found (open runs, no `--json` on `upkeep run`).
- **ut-5** — rev 2: an independent test-role check of the docs against the built binary (merge requires a test-role dependent for docs cells).
- **ut-3** — README per-project settings, `docs/usage.md` §2 and §5, and the supervisor-daemon knowledge concept.

```json
[
 {
  "id": "ut-1",
  "feature": "upkeep-tick",
  "lane": "standard",
  "role": "code",
  "title": "Run bee upkeep due on a tick and hand due items to project leaders",
  "deps": [],
  "files": [
   "crates/waggledance-core/src/process.rs",
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance-core/src/project_settings.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/domain.rs",
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Implement D1-D8 of docs/history/upkeep-tick/CONTEXT.md, following the data shape in plan.md ## Approach. (1) process.rs: RunOutput gains `pub code: Option<i32>` from status.code(). (2) config.rs: `pub upkeep: Option<UpkeepConfig>` on Config; UpkeepConfig {interval_minutes: u64} serde(default) with Default 60. (3) project_settings.rs: top key `upkeep: Option<bool>` (add to TOP_KEYS). (4) repository.rs: migration 17 creating upkeep_ticks(project_id TEXT PRIMARY KEY, ticked_at TEXT NOT NULL, outcome TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '') and upkeep_dispatches(project_id TEXT NOT NULL, kind TEXT NOT NULL, request_id TEXT NOT NULL, run_id TEXT NOT NULL, dispatched_at TEXT NOT NULL, PRIMARY KEY(project_id,kind)), SCHEMA_VERSION 17, upsert and list fns, engine.rs wrappers. Create the tables only in the migration, the way intake_items is. (5) new crates/waggledance/src/upkeep.rs: Probe/DueItem/KindOutcome types, `trait Prober { fn probe(&self, root:&Path) -> Probe }`, BeeProber over run_with_deadline (60 s, 1 MiB, cwd root, args `upkeep due --json`) mapping code 0/10/other per D3 and parsing JSON with serde ignoring unknown fields; `pub fn pass(engine:&Engine, prober:&dyn Prober, dispatcher:&dyn crate::intake::Dispatcher, now: <UTC timestamp>) -> Result<Report>` that for each registered project applies D2 (via project_settings::load), probes, applies D5 by reading upkeep_dispatches then the run by run_id (status pending|working => Running), dispatches per D4 reusing intake::McpDispatcher, upserts upkeep_dispatches on success and upkeep_ticks once per project; a per-project failure never aborts the pass. `pub fn enabled(cfg:&Config)->bool`, `pub fn run_pass(engine)`, `pub async fn run(engine: Arc<Engine>)` per D7 (copy intake::run's shape: interval_at now+60s, Skip, spawn_blocking, warn on error). Report is Serialize. (6) main.rs: `mod upkeep;`, an `upkeep` slot in TerminalBackground and reconcile_upkeep mirroring reconcile_intake, called from reconcile with engine.filter(|e| upkeep::enabled(&e.config)), plus a wiring test like the intake one. (7) cli.rs: `Upkeep { action: UpkeepAction }` with `Run` (agent verb, routed in agent_cli.rs like Intake); cmd_status adds the D8 upkeep block in text and json. (8) unit tests in upkeep.rs for pass with a fake Prober and an intake Recording-style dispatcher: exit-10 dispatch, same-window second pass dispatches nothing new, running skip, non-0/10 skip. Use chrono only if it is already a dependency; otherwise format the UTC hour with what the crate already uses for timestamps.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core upkeep && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "read_first": [
   "docs/history/upkeep-tick/CONTEXT.md",
   "docs/history/upkeep-tick/plan.md",
   "crates/waggledance/src/intake.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "must_haves": {
   "truths": [
    "exit 10 with a due item dispatches waggledance_dispatch with leader true and request_id upkeep-<project>-<kind>-<YYYYMMDDHH>",
    "a second pass in the same UTC hour sends no second dispatch",
    "a kind whose last upkeep run is pending or working is not dispatched",
    "an exit other than 0 or 10 skips the project with one warn line and no dispatch",
    "upkeep = false in .waggledance.toml skips the project",
    "waggledance status prints the last tick and last dispatch per project+kind"
   ],
   "artifacts": [
    {
     "path": "crates/waggledance/src/upkeep.rs",
     "substantive": "the loop, the pass and its probe"
    }
   ],
   "key_links": [],
   "prohibitions": [
    "No code comments of any kind, including /// and //!",
    "No LIKE prefix matching on request_id",
    "Do not touch docs/ (ut-3 owns it)"
   ],
   "open_choices": [
    "exact Report field names",
    "status text layout"
   ],
   "why": "Owner asked for curator runs per project on a schedule; bee decides when, waggledance must tick and hand the work to leaders",
   "out_of_scope": [
    "the curator block and the curator item in bee upkeep due (bee owns them)",
    "docs (ut-3)",
    "notifier messages per dispatch"
   ]
  }
 },
 {
  "id": "ut-2",
  "feature": "upkeep-tick",
  "lane": "standard",
  "role": "test",
  "title": "Prove the upkeep pass dedupes and skips, through a real bee script and a live daemon",
  "deps": [
   "ut-1"
  ],
  "files": [
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance/tests/e2e_daemon.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Without reading ut-1's worker notes, check ut-1's code against D1-D8 of docs/history/upkeep-tick/CONTEXT.md and add the tests that are missing: (a) two passes in the same UTC hour against an exit-10 project dispatch once per due kind, and a pass in the next hour while the first run is still working dispatches nothing; (b) a project whose bee exits 0, 1, 2 and one that prints garbage on exit 10 gets no dispatch and an upkeep_ticks outcome `skipped` carrying the reason (exit 0 is `nothing-due`); (c) no .bee/bin/bee gives `no-bee`; (d) `upkeep = false` in .waggledance.toml gives no probe and no dispatch; (e) one test where BeeProber runs a real executable shell script placed at <tmp>/.bee/bin/bee that prints a v1 JSON with one due item and exits 10, and another that exits 3, proving the exit-code wiring end to end (cfg(unix)). Then drive the live path with the verify-app skill's disposable-HOME method: register a temp project with such a script, run `waggledance upkeep run --json` and `waggledance status --json`, and attach their output as evidence. Report any D-number the code breaks as a finding instead of fixing ut-1's design.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance upkeep",
  "read_first": [
   "docs/history/upkeep-tick/CONTEXT.md",
   ".claude/skills/verify-app/SKILL.md"
  ],
  "must_haves": {
   "truths": [
    "a test proves one dispatch per kind per window",
    "a test proves non-0/10 exits skip without dispatch",
    "live status output names the upkeep tick"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "No code comments",
    "Do not change ut-1's behavior; report breaks"
   ],
   "open_choices": [],
   "why": "A code cell never certifies itself; dedupe and skip are the done-means the beehive leader named",
   "out_of_scope": [
    "changing ut-1 design",
    "docs"
   ]
  }
 },
 {
  "id": "ut-3",
  "feature": "upkeep-tick",
  "lane": "standard",
  "role": "docs",
  "title": "Document how the owner turns on the upkeep tick",
  "deps": [],
  "files": [
   "README.md",
   "docs/usage.md",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "From D1-D8 of docs/history/upkeep-tick/CONTEXT.md. README: add `waggledance upkeep run` to the CLI block, and `upkeep = false` to the .waggledance.toml section (it skips scheduled upkeep for that project; bee's curator.enabled in .bee/config.json stays the main switch). docs/usage.md: in section 2 add the upkeep loop to the loop list; in section 5 add a short 'Scheduled upkeep' subsection with the `[upkeep]` / `interval_minutes = 60` example, what each tick does (bee upkeep due; exit 0 nothing, exit 10 one leader dispatch per project+kind per UTC hour and none while an earlier one runs, other exits skipped with a log line), how to see it (`waggledance status`), how to run one pass now (`waggledance upkeep run`), how to turn it off (remove the section or 0) and that `waggledance restart` applies it. docs/knowledge/areas/supervisor-daemon.md: add an `## Upkeep tick` section in the style of `## Intake pass` (Read when line, bullets citing D1-D8 of docs/history/upkeep-tick/CONTEXT.md), add crates/waggledance/src/upkeep.rs to anchors and docs/history/upkeep-tick/CONTEXT.md to sources, and mention upkeep_ticks/upkeep_dispatches (migration 17).",
  "verify": ".bee/bin/bee knowledge check && .bee/bin/bee knowledge search --text \"upkeep tick interval_minutes\"",
  "read_first": [
   "docs/history/upkeep-tick/CONTEXT.md",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "must_haves": {
   "truths": [
    "usage.md shows the [upkeep] example and how to turn it off",
    "the knowledge concept names upkeep.rs"
   ],
   "artifacts": [
    {
     "path": "docs/usage.md",
     "substantive": "Scheduled upkeep subsection"
    }
   ],
   "key_links": [],
   "prohibitions": [
    "Plain technical prose, no marketing tone"
   ],
   "open_choices": [],
   "why": "Done means the docs say how the owner turns it on",
   "out_of_scope": [
    "code",
    "bee-side curator docs"
   ]
  }
 },
 {
  "id": "ut-4",
  "feature": "upkeep-tick",
  "lane": "standard",
  "role": "docs",
  "title": "Correct the upkeep docs on open runs and the JSON output",
  "deps": [
   "ut-2",
   "ut-3"
  ],
  "files": [
   "README.md",
   "docs/usage.md",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Apply the corrected D5 and D8 of docs/history/upkeep-tick/CONTEXT.md. README.md: the CLI line `waggledance upkeep run [--json]` becomes `waggledance upkeep run` (it always prints JSON). docs/usage.md, Scheduled upkeep: 'still pending or working' becomes 'still open (queued, working or pending)', and drop 'add `--json` for machine output' in favour of 'it prints JSON'. docs/knowledge/areas/supervisor-daemon.md, Upkeep tick: the D4/D5 bullet says a kind whose last dispatch is still open per `orchestrate::RunStatus::terminal_from_stored` (queued, working, pending or an unknown status) is not dispatched again; the D8 bullet says `upkeep run` prints JSON like every agent verb.",
  "verify": "! rg -n 'upkeep run \\[--json\\]|pending or working|add `--json` for' README.md docs/usage.md docs/knowledge/areas/supervisor-daemon.md && .bee/bin/bee knowledge check",
  "read_first": [
   "docs/history/upkeep-tick/CONTEXT.md"
  ],
  "must_haves": {
   "truths": [
    "no doc claims an upkeep run --json flag",
    "no doc says only pending or working blocks a redispatch"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "Touch only the named lines"
   ],
   "open_choices": [],
   "why": "ut-2's parity check found three doc lines that state behavior the code does not have",
   "out_of_scope": [
    "code"
   ]
  }
 },
 {
  "id": "ut-5",
  "feature": "upkeep-tick",
  "lane": "standard",
  "role": "test",
  "title": "Check the upkeep docs against the built binary",
  "deps": [
   "ut-3",
   "ut-4"
  ],
  "files": [
   "README.md",
   "docs/usage.md",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Independently check README.md (Per-project settings and CLI blocks), docs/usage.md (section 2 and 'Scheduled upkeep') and docs/knowledge/areas/supervisor-daemon.md ('Upkeep tick') against the code in crates/waggledance/src/upkeep.rs, crates/waggledance-core/src/config.rs and crates/waggledance-core/src/project_settings.rs and against the built binary: build with `cargo build --profile fast -p waggledance --message-format=json`, take the compiler-artifact executable path, run `<bin> upkeep run --help` and `<bin> schema upkeep` (or the closest schema form) with HOME set to a fresh temp dir, and confirm every config key, default, outcome string, flag and command the docs name exists as written. Write nothing; report each mismatch with file:line, or state that none was found, with the commands run.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core upkeep",
  "read_first": [
   "docs/history/upkeep-tick/CONTEXT.md"
  ],
  "must_haves": {
   "truths": [
    "every doc claim about upkeep is checked against code or the binary"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "Write nothing"
   ],
   "open_choices": [],
   "why": "A docs cell never certifies itself; merge needs a capped test-role dependent",
   "out_of_scope": [
    "code changes",
    "doc edits"
   ]
  }
 }
]
```

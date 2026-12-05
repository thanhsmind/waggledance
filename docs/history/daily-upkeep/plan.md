# daily-upkeep — plan

## Summary

Lane: standard. One slice, decisions in `CONTEXT.md` (D1-D11). Situation: skills/bee-planning/playbooks/feature/feature.md.



Throughput checkpoint:
- Blocking first steps: the config shape (D2) and the change probe (D4/D5) come before the pass.
- Independent workstreams: n/a — every file is in one coupled change around `upkeep.rs`.
- Shared mutable state: `upkeep_ticks` / `upkeep_dispatches` rows keyed per project and kind; the daily pass writes the same rows the hourly pass writes, serialized by the single daemon process and deduped by `request_id`.
- Smallest safe decomposition: one implementer cell, then one independent tester cell (tester rule).

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | The hourly pass already dedupes on request_id per kind | read | crates/waggledance/src/upkeep.rs:208 | `if prev.request_id == request_id {` |
| 2 | Per-project opt-out is reusable as is | read | crates/waggledance/src/upkeep.rs:168 | `fn opt_out(root: &Path) -> Option<String> {` |
| 3 | bee reports which upkeep kinds a project has, apart from due | ran | `.bee/bin/bee upkeep due --json` | `"kind": "verify", "skill": "bee-verify-upkeep", "invoke": "/bee-verify-upkeep", "present": true, "due": false` |
| 4 | Config tolerates new keys, so the running daemon survives the edit | read | crates/waggledance-core/src/config.rs:23 | `pub upkeep: Option<UpkeepConfig>,` (no deny_unknown_fields in the file) |
| 5 | The live daemon has the hourly tick on and 46 projects | ran | `waggledance status` | `projects: 46` / `upkeep: on, every 60 min` |

## Cells
- du-1 (code): config keys, change probe, present-kind probe, daily pass, daemon loop with notifier summary, `waggledance upkeep daily [--dry-run]`, status block, knowledge concept sync.
- du-3 (code): D11, limit the daily pass to knowledge and verify.
- du-4 (test): independent tester for du-3 with a real dry run.
- du-2 (test): independent tester — behavior tests for the change filter, the window, dedupe and the schedule math, then a read-only `waggledance upkeep daily --dry-run` against the real registry.

```json
[
 {
  "id": "du-1",
  "feature": "daily-upkeep",
  "title": "Run each changed project's knowledge and verify upkeep once a day",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/agent_cli.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "affects_skills": [],
  "affects_specs": [
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "action": "Implement decisions D1-D10 of docs/history/daily-upkeep/CONTEXT.md inside the existing upkeep module, reusing opt_out, dispatch_kind, still_running, the upkeep_ticks/upkeep_dispatches records and intake::Dispatcher. (1) UpkeepConfig gains daily_at: Option<String> (HH:MM) and daily_utc_offset: Option<String> (+HH:MM, default +00:00); parse them once into a typed DailySchedule {hour, minute, offset: time::UtcOffset}; an unparseable value disables the daily pass and is reported in status, never panics. Keep Config deserialization tolerant (no deny_unknown_fields). (2) A pure fn next_daily(now: OffsetDateTime, schedule) -> OffsetDateTime returning the next occurrence strictly after now. (3) A ChangeProber trait with a GitChangeProber returning Changes::NotGit | Changes::Error(String) | Changes::Paths(Vec<String>) built from `git log --no-merges --since=@<epoch of now-24h> --format= --name-only` plus `git status --porcelain -z --untracked-files=normal` filtered by mtime (parent dir mtime for a deleted path) inside the window, both filtered by the ignored prefixes .bee/ docs/knowledge/ .claude/skills/ .agents/skills/ .opencode/skills/; run git through waggledance_core::process::run_with_deadline with a timeout; read-only git only. (4) The bee probe also exposes present kinds: parse bee upkeep due --json on exit 0 and 10, keep items with present=true and non-empty invoke; the hourly Prober behaviour stays unchanged. (5) pub fn daily_pass(engine, prober, changes, dispatcher, now, schedule, dry_run) -> Result<Report>: per project outcome opted-out | skipped (not git / git error / bee error / no present kind, detail says which) | unchanged | no-bee | dispatched | running | failed | would-dispatch (dry run: no dispatch and no record written); request_id upkeep-<project>-<kind>-daily-<YYYYMMDD in the schedule offset>; task text = invoke + blank line + one paragraph per D7; record each project's tick with detail prefixed 'daily:' except in dry run. (6) Daemon: a daily loop in its own TerminalBackground slot, running when daily_at parses, sleeping until next_daily, running daily_pass under spawn_blocking, logging one summary line and sending one notifier message kind 'upkeep' (notifier_for(telegram)) listing dispatched/failed/skipped/no-bee projects with reasons and counting unchanged, sent only when something other than unchanged/opted-out happened. (7) CLI agent verb: `waggledance upkeep daily [--dry-run]` printing the Report JSON; uses the configured offset for the window, works when daily_at is absent (offset +00:00). Register it wherever agent verbs and schema are listed. (8) upkeep::status and status_lines show `daily: on at HH:MM +HH:MM, next <rfc3339 utc> (<rfc3339 in offset>)`, `daily: off`, or `daily: invalid <reason>`; JSON carries the same. (9) Update docs/knowledge/areas/supervisor-daemon.md § Upkeep tick with the daily pass facts citing daily-upkeep D-numbers. Add unit tests beside the code for next_daily and the prefix filter. No code comments.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance upkeep && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "read_first": [
   "docs/history/daily-upkeep/CONTEXT.md",
   "docs/knowledge/areas/supervisor-daemon.md",
   "crates/waggledance/src/upkeep.rs"
  ],
  "must_haves": {
   "truths": [
    "unchanged projects are never dispatched",
    "upkeep-owned paths never count as a change",
    "a second pass the same local day dispatches nothing",
    "dry run dispatches nothing and writes no record"
   ],
   "artifacts": [
    {
     "path": "crates/waggledance/src/upkeep.rs",
     "substantive": "daily_pass, GitChangeProber, next_daily"
    }
   ],
   "key_links": [],
   "why": "the owner wants verify and knowledge upkeep re-run nightly for projects that changed, reusing the upkeep tick",
   "out_of_scope": [
    "installing the binary or restarting the live daemon",
    "editing the owner config"
   ],
   "prohibitions": [
    "no code comments",
    "no new dependency",
    "no change to the hourly pass behaviour",
    "no git write in any probed project"
   ],
   "open_choices": []
  }
 },
 {
  "id": "du-2",
  "feature": "daily-upkeep",
  "title": "Prove the daily upkeep pass picks only changed projects and never repeats",
  "lane": "standard",
  "role": "test",
  "deps": [
   "du-1"
  ],
  "files": [
   "crates/waggledance/src/upkeep.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Independently verify du-1 against docs/history/daily-upkeep/CONTEXT.md and add behavior tests in the upkeep test module: (a) GitChangeProber on temp git repos: a commit inside 24h counts; a commit touching only .bee/ or docs/knowledge/ does not; an uncommitted edit with fresh mtime counts, one with mtime older than 24h does not; a non-git dir is NotGit; (b) daily_pass with a fake prober, fake change prober and recording dispatcher: an unchanged project is not dispatched, a changed project dispatches each present kind with request_id upkeep-<p>-<kind>-daily-<YYYYMMDD>, a second pass the same local day dispatches nothing, the window date follows a +07:00 offset (2026-12-05T18:30Z gives 20261206), dry run dispatches and records nothing; (c) next_daily for 01:00 +07:00 from 2026-12-06T10:00Z is 2026-12-06T18:00Z and from 2026-12-06T18:00Z is 2026-12-07T18:00Z. Then build with `cargo build --profile fast -p waggledance --message-format=json`, resolve compiler-artifact.executable, confirm by `strings <exe> | rg daily-` that it is the new code, and run `<exe> upkeep daily --dry-run` with the real HOME (dry run dispatches nothing and writes nothing) and record the per-outcome counts in the cap. No code comments.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance upkeep",
  "read_first": [
   "docs/history/daily-upkeep/CONTEXT.md"
  ],
  "must_haves": {
   "truths": [
    "every case (a)-(c) has a test",
    "dry run against the real registry dispatched nothing"
   ],
   "artifacts": [],
   "key_links": [],
   "why": "the implementer must not certify its own change",
   "out_of_scope": [
    "installing the binary or restarting the live daemon"
   ],
   "prohibitions": [
    "no code comments",
    "no dispatch to a real project",
    "do not edit production code except to fix a defect, reported as a deviation"
   ],
   "open_choices": []
  }
 },
 {
  "id": "du-3",
  "feature": "daily-upkeep",
  "title": "Limit the daily upkeep pass to the knowledge and verify kinds",
  "lane": "standard",
  "role": "code",
  "deps": [
   "du-2"
  ],
  "files": [
   "crates/waggledance/src/upkeep.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "affects_skills": [],
  "affects_specs": [
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "action": "Implement D11 of docs/history/daily-upkeep/CONTEXT.md in daily_project in crates/waggledance/src/upkeep.rs: after the present-kind probe, keep only items whose kind is knowledge or verify (one const list); name every other present kind in the project report detail as `not run daily: <kinds>` (appended to whatever detail the outcome carries) and never dispatch it; when no knowledge/verify kind remains, the outcome is skipped with detail `no knowledge or verify upkeep present` plus the ignored kinds. The hourly pass is unchanged. Add one unit test with a fake prober reporting knowledge, verify and fix-at that asserts only two dispatches. Update the daily-pass bullet on kinds in docs/knowledge/areas/supervisor-daemon.md to cite D11. No code comments.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance upkeep && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings",
  "read_first": [
   "docs/history/daily-upkeep/CONTEXT.md",
   "crates/waggledance/src/upkeep.rs"
  ],
  "must_haves": {
   "truths": [
    "fix-at is never dispatched by the daily pass",
    "ignored kinds are named in the report"
   ],
   "artifacts": [],
   "key_links": [],
   "why": "the owner asked for knowledge and verify upkeep only; the real dry run would have dispatched fix-at to three projects",
   "out_of_scope": [
    "the hourly pass",
    "installing the binary or restarting the live daemon"
   ],
   "prohibitions": [
    "no code comments",
    "no new dependency"
   ],
   "open_choices": []
  }
 },
 {
  "id": "du-4",
  "feature": "daily-upkeep",
  "title": "Prove the daily pass never dispatches a kind beyond knowledge and verify",
  "lane": "standard",
  "role": "test",
  "deps": [
   "du-3"
  ],
  "files": [
   "crates/waggledance/src/upkeep.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Independently verify du-3 against D11 of docs/history/daily-upkeep/CONTEXT.md: add a behavior test where a project reports only fix-at present (outcome skipped, nothing dispatched, detail names fix-at), and confirm the du-3 test. Then build with `cargo build --profile fast -p waggledance --message-format=json`, confirm the executable by `strings <exe> | rg 'not run daily'`, run `<exe> upkeep daily --dry-run` with the real HOME (dry run dispatches and writes nothing) and record the per-outcome and per-kind counts, confirming no fix-at would-dispatch. Save the dry-run JSON to /mnt/data/Projects/goglbe/waggledance--wt--daily-upkeep/.bee/tmp/du/evidence/dry-run.json and cite that absolute path in the proof. No code comments.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance upkeep",
  "read_first": [
   "docs/history/daily-upkeep/CONTEXT.md"
  ],
  "must_haves": {
   "truths": [
    "a fix-at-only project dispatches nothing",
    "the real dry run shows no fix-at would-dispatch"
   ],
   "artifacts": [],
   "key_links": [],
   "why": "the implementer must not certify its own change",
   "out_of_scope": [
    "installing the binary or restarting the live daemon"
   ],
   "prohibitions": [
    "no code comments",
    "no dispatch to a real project",
    "do not edit production code except to fix a defect, reported as a deviation"
   ],
   "open_choices": []
  }
 }
]
```

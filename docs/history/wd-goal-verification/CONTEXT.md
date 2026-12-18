# wd-goal-verification — CONTEXT

Source: owner PRD "Waggledance · Điều phối và nghiệm thu mục tiêu liên dự án" v1.0, 2026-12-18, corr `improve-261218-waggledance-v1`, run `run-541bfb95aa95b561`. Sibling PRD runs in beehive (`run-898072d7b0f0d733`).

## Baseline (measured 2026-12-18 ~04:45Z, `~/.waggledance/registry.db`, read-only)

- runs total 1634: done 1575, lost 47, working 11, dismissed 1. Audit said 1629/1570/47/9; the delta is 5 new runs.
- 9 working rows older than 24h with no update: `run-0bbd09e2fd49f9ee` (beehive, 2026-09-20) and 8 goglbe-tools rows from 2026-10-09..10. The other 2 working rows are the two PRD runs of today.
- last 7 days: done 484, lost 1, working 2.
- verified rate: not measurable. No column or table records verification. Every "done" is a run-state fact only.
- GitHub Actions: `ci` workflow has 0 runs ever (`gh api .../workflows/ci.yml/runs` total_count 0). `release` has 6 runs, all `cancelled` because job `aarch64-apple-darwin` fails at queue time with annotation "The configuration 'macos-14-arm64-us-default' is not supported".
- default leader mode is `bypassPermissions` (`crates/waggledance-core/src/config.rs:57`); the owner config sets no mode, so every live leader runs bypass.
- `update_run_status` and `finish_run` (`crates/waggledance-core/src/repository.rs:573`, `:722`) overwrite any status, terminal included.

## Locked decisions

- D1 Run state machine. Terminal statuses: `done`, `lost`, `dismissed`, `timeout`. A write that would change a terminal status to a different status is refused and recorded; same-status rewrites (late-reply transcript) stay allowed. `blocked` stays a resumable non-terminal for the guard. Every status write appends one row to `run_transitions` (run_id, from, to, at, actor, applied, reason).
- D2 Liveness. A run carries `last_signal_at` (dispatch, delivery, mail, progress, heartbeat touch it). Reconcile (`waggledance runs reconcile [--apply]`) lists open runs with no signal for 24h, checks the leader agent through Paseo, never closes a run whose agent is alive (warns instead), and closes the rest as `lost` with reason `reconcile: no signal >24h`. Doctor and `status` warn on any open run silent >24h. Requeue is capped at 3 attempts; beyond the cap the run goes `lost` with reason, never another send.
- D3 Three separate facts per run: run state (existing `status`), verification (`verified|unverified|rejected`, WD derives it), acceptance (`pending|accepted|declined`, actor `human` only). `done` never implies verified. A run with no Bee result reads `unverified` with reason `legacy: no bee.result`.
- D4 Bee result contract v1. WD parses `bee.result/v1` JSON (field names in `protocol-v1.md`). WD re-derives verification with a pure function; Bee's own `verification` field is a claim WD compares and logs on mismatch. verified = known schema major 1, project and request_id match, every required criterion `pass` with evidence source in {runner, ci, reviewer}, revision sha equals expected_revision when one was given, and `ci.conclusion=success` when `ci.required`. rejected = a required criterion `fail`, or required CI `failure|cancelled`. Everything else unverified, with the reasons listed. Duplicate result (same request_id + content digest) stores once. A result arriving after the run went terminal is stored and attached; it never reopens run state. WD never executes a command found in a payload; fetching runs one fixed argv. Gate approvals with actor auto are not acceptance.
- D5 Mode and permissions. Each run records the requested mode and the effective mode Paseo reports after `ensure_mode`. Bypass stops being the default for projects on a pilot list (`[paseo] safe_mode_pilot = [ids]`); outside the list behaviour is unchanged until the owner widens it. Per-project `[permissions]` in `.waggledance.toml` can restrict allowed modes and the env passed to the leader. A failed or timed-out permission request never grants anything (deny by default), CLI and MCP alike, including a cross-repo bee upgrade.
- D6 Dependencies. `depends_on` (run ids or request ids) holds a run in `queued` until every dependency is verified; cycles are refused at dispatch; replaying a request_id returns the existing run (existing unique index).
- D7 Report. `waggledance report --days 7` prints verified, lost, timeout, stale(>24h), redo count, human wait time, cost; cost with no data prints `unknown`, and cost per verified goal prints `undetermined` when verified is 0.
- D8 CI and release. Fix the macOS runner label, make `ci` actually trigger, doctor detects daemon/binary drift and missing bee hooks. Proving CI at a SHA needs a push: that is an owner gate, recorded as a blocker. Packaging is proved by a local release build plus the package step, never published.
- D9 Continuation. A pure chooser picks resume, steer, handoff, recover or fresh from run facts; criteria travel with the run (request file), not with the session; a reviewer run always gets a fresh session.
- D10 Limits. Concurrency caps global, per project and for upkeep, plus a daily budget; over the cap upkeep queues, owner-priority dispatch still starts.
- D11 Routing (P2). An ordered provider policy with benchmark score, cost and availability; on provider error fall back within policy and record the reason on the run.
- D12 Goals. A cross-project goal lists required tasks and required artifacts keyed by a subject (for the meeting pipeline: meeting_id with raw_transcript and summary). The goal is verified only when every task is verified and every artifact is present for the same subject; a retry never creates a duplicate.
- D13 Nightly review. An external trigger `waggledance nightly-review --event-id <id>` (CLI and MCP) for the assistant's existing 23:30 schedule. Same event id twice gives one report. It aggregates failures, hands signals to each project's Bee through the leader door with a derived request_id, reports proposals and the re-measure. WD creates no schedule and edits no framework.
- D14 Rollout. Record-only first: verification is computed and shown but blocks nothing until the owner turns blocking on per project. No registry-wide auto-apply.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/prove-the-whole-path.md | pattern | the live proof drives the real binary end to end |
| docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md | pattern | resolve the built artifact from cargo JSON and confirm it by content |
| docs/knowledge/patterns/wd-pi-durable-runtime.md | pattern | Pi Durable wd and the spool must stay intact |
| docs/knowledge/patterns/wd-direct-leader.md | pattern | leader inbox and mail flow must stay intact |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance-core/src/repository.rs` | run rows, status writes, migrations |
| `crates/waggledance/src/delivery.rs` | leader delivery, requeue, finish and late replies |
| `crates/waggledance/src/reaper.rs` | lost verdict for vanished panes |
| `crates/waggledance/src/orchestrate.rs` | RunStatus vocabulary and await finish |
| `crates/waggledance-core/src/config.rs` | default leader mode |
| `crates/waggledance/src/doctor.rs` | doctor checks |

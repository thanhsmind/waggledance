# upkeep-tick — Context

**Feature slug:** upkeep-tick
**Date:** 2026-11-22
**Scope:** A daemon loop that asks each registered project's bee whether upkeep is due and hands what is due to the project's leader
**Spec:** execute-mode brief from the beehive leader, 2026-11-22

## Owner's words

"Thêm tính năng cho setup chạy curator theo từng dự án và theo lịch" — set up
the knowledge curator to run per project, on a schedule.

## Split of ownership

bee owns WHEN, per project: `.bee/config.json` carries a `curator` block, and
`bee upkeep due --json` (schema `bee-upkeep-due/v1`) exits 0 when nothing is
due and 10 when an item is due. waggledance owns the steady tick only.

Contract relied on: `{schema, any_due, items:[{kind, skill, invoke, present,
due, reasons:[{code,detail}], last_run}]}`; unknown extra fields are ignored.

## Locked Decisions

| # | Decision |
|---|----------|
| D1 | `[upkeep]` in `~/.waggledance/config.toml` turns the loop on: `interval_minutes`, default 60 when the section is present. An absent section or `interval_minutes = 0` means off. `Config.upkeep` is `Option<UpkeepConfig>`. |
| D2 | The per-project opt-out is `upkeep = false` in the project's own `.waggledance.toml`, the existing per-project waggledance config, not a global list (owner rule: per-project overrides live in the repo). `orchestration = false` or an unreadable `.waggledance.toml` also skips the project, since dispatch would refuse it. bee's `curator.enabled` stays the main switch because bee decides what is due. |
| D3 | The probe runs `.bee/bin/bee upkeep due --json` with cwd = project root through `run_with_deadline` (60 s, 1 MiB cap). No `.bee/bin/bee` → outcome `no-bee`, no log. Exit 0 → `nothing-due`. Exit 10 → parse `items`. Any other exit, a spawn error, a timeout, or unparseable JSON on exit 10 → outcome `skipped` with the reason, and one `warn` line `upkeep: <project> skipped: <reason>`. `RunOutput` gains `code: Option<i32>` so the probe can tell 10 from other failures. |
| D4 | Each item with `due: true` and a non-empty `invoke` is dispatched through `waggledance_dispatch` as `{project, task: invoke, leader: true, request_id}`, the same call `waggledance dispatch --project <id> --leader --request-id <rid> --task <invoke>` makes, reusing `intake::Dispatcher` and `intake::McpDispatcher`. `request_id` = `upkeep-<project_id>-<kind>-<YYYYMMDDHH>`, the UTC hour of the tick. A second tick in the same window is absorbed by dispatch's request_id dedupe. A `kind` outside `[a-z0-9-]+` is skipped for that item. |
| D5 | A kind whose last upkeep dispatch for that project is still open in `runs` is not dispatched again (outcome `running`), whatever the window. Open means `orchestrate::RunStatus::terminal_from_stored` returns `None`: `queued` (where a leader run starts), `working`, `pending` or any status this build does not know. |
| D6 | Migration 17 adds `upkeep_ticks(project_id PK, ticked_at, outcome, detail)`, upserted once per project per pass, and `upkeep_dispatches(project_id, kind, request_id, run_id, dispatched_at, PK(project_id, kind))`, upserted on each accepted dispatch. The run's live status is always read from `runs` by `run_id`, never copied. |
| D7 | `upkeep::run(engine)` in `waggledance serve`: first pass 60 s after start, then every `interval_minutes`, missed ticks skipped, each pass under `spawn_blocking`, projects one after another. It lives in its own `upkeep` slot in `TerminalBackground`, reconciled on `upkeep::enabled(&config)`. |
| D8 | `waggledance status` (text and `--json`) adds an `upkeep` block: enabled, interval, last tick (latest `ticked_at`), and per project its last outcome and, per kind, the last dispatch (request id, run id, live run status, time). `waggledance upkeep run` runs one pass now, regardless of `[upkeep]`, still honoring D2, and prints JSON like every agent verb (no `--json` flag). |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/areas/supervisor-daemon.md | unverified | Intake pass and ledger: the loop, slot and dispatch shape D7 and D4 copy |
| docs/knowledge/patterns/paseo-leader-dispatch.md | pattern | `.waggledance.toml` keys, the home of D2's opt-out |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/intake.rs` | tick loop, `Dispatcher` trait and `McpDispatcher` reused by D4 and D7 |
| `crates/waggledance/src/mcp.rs` | `handle_dispatch` request_id dedupe D4 rests on |
| `crates/waggledance-core/src/process.rs` | `run_with_deadline` and `RunOutput`, extended by D3 |
| `crates/waggledance-core/src/project_settings.rs` | `.waggledance.toml` parsing, extended by D2 |
| `crates/waggledance-core/src/repository.rs` | migrations and `runs`, extended by D6 |
| `crates/waggledance/src/main.rs` | `TerminalBackground` slots, extended by D7 |
| `crates/waggledance/src/cli.rs` | `cmd_status`, extended by D8 |

## Out of scope

The `curator` block, its thresholds and the `curator` item in `bee upkeep due`
belong to bee. A notifier message per dispatch is left out; the leader's own
mail carries the outcome.

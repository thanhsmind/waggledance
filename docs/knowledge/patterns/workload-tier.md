---
type: bee.pattern
title: The workload tier caps how many leaders one upkeep pass dispatches and defers a project that already has a working run
description: "Practice: a workload tier of aggressive, standard or conservative limits the automated upkeep dispatches one pass may start. aggressive is the default and caps nothing; standard allows 3 and conservative 1, and both defer a project with a working run to the next pass. The fleet cap comes from WAGGLEDANCE_WORKLOAD_TIER, then [fleet] workload_tier, then the default; the .waggledance.toml workload_tier of a project sets only that project deferral rule. An explicit dispatch is never capped."
timestamp: 2026-12-11
bee:
  id: workload-tier
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance-core/src/config.rs, crates/waggledance-core/src/project_settings.rs, crates/waggledance/src/upkeep.rs, crates/waggledance/src/mcp.rs]
  sources: [docs/history/fleet-run-hygiene/CONTEXT.md, docs/history/fleet-run-hygiene/plan.md]
  polarity: practice
  signature: one upkeep pass starts a leader in every due project at once
---

# The workload tier caps how many leaders one upkeep pass dispatches and defers a project that already has a working run

Read when: one upkeep pass starts too many leaders at once, a kind shows `deferred` with a tier in its reason, or you must choose how hard the fleet may run.

Locked by fleet-run-hygiene D7-D8 (`docs/history/fleet-run-hygiene/CONTEXT.md`). Before the tier, a pass dispatched to every due project together. The daemon side is in [supervisor-daemon](../areas/supervisor-daemon.md).

## Values

| Tier | Dispatches per pass | A project with a working run |
|------|---------------------|------------------------------|
| `aggressive` (default) | no cap | still dispatched |
| `standard` | 3 | deferred to the next pass |
| `conservative` | 1 | deferred to the next pass |

The default keeps today's behavior, so nothing changes until someone turns the dial. A deferred kind stays due and is reported as `deferred` with the tier in its reason; the next pass picks it up. The numbers live in `WorkloadTier::per_pass_cap`; read them there.

## Precedence

The fleet cap reads, first hit winning: env `WAGGLEDANCE_WORKLOAD_TIER`, then global config `[fleet] workload_tier`, then the default. A project's `.waggledance.toml` `workload_tier` sets only that project's busy-deferral rule, never the fleet cap. An unknown value is a config warning and falls through to the next source, never a failure. A tier set to an unknown name in env therefore still lets the config value apply.

`waggledance state` shows the fleet tier in effect, and the one-project answer shows that project's.

## What it never changes

- An explicit dispatch by the owner, wd or a leader (`waggledance dispatch`, MCP `waggledance_dispatch`) is never capped or deferred. Queuing explicit dispatches behind a cap is out of scope.
- Gates, holds, permission relays, the reaper and the Paseo wait loop are untouched.
- Bee's own worker parallelism is bee's share, not this one.

## Pointers

- `crates/waggledance-core/src/config.rs` — `WorkloadTier`, `fleet_tier`, `WORKLOAD_TIER_ENV`, `FleetConfig`.
- `crates/waggledance-core/src/project_settings.rs` — `project_tier`.
- `crates/waggledance/src/upkeep.rs` — the per-pass budget and the `deferred` outcome; find it by `workload tier`.
- `crates/waggledance/src/mcp.rs` — `fleet_workload_tier`, the value `state` and `ask_state` show.

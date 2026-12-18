---
type: bee.pattern
title: A terminal run status (done, lost, dismissed, timeout) is never overwritten, every status write leaves a run_transitions row, requeue stops at 3
description: "Practice: update_run_status and finish_run refuse to change a terminal status to a different one in SQL and return StatusWrite::Refused; each attempt is recorded in run_transitions with actor, applied and reason; requeue_run returns Requeue::Capped at 3 attempts and delivery then ends the run lost with reason 'requeue cap reached'"
tags: [runs, state-machine, delivery, reaper]
timestamp: 2026-12-18
bee:
  id: terminal-run-status-is-never-overwritten
  lifecycle: active
  areas: [orchestration]
  polarity: practice
  signature: a late writer flips a finished run back to working or lost
  anchors: [crates/waggledance-core/src/repository.rs, crates/waggledance-core/src/engine.rs, crates/waggledance/src/delivery.rs, crates/waggledance/src/reaper.rs, crates/waggledance/src/orchestrate.rs, crates/waggledance/src/mcp.rs]
  sources: [docs/history/wd-goal-verification/CONTEXT.md]
---

# A terminal run status is never overwritten

Read when: a run's status changed after it finished, a writer reports `Refused`, or a requeued run ends `lost` with `requeue cap reached`.

- The guard is the `WHERE` clause of the UPDATE, in the same transaction as the `run_transitions` insert, so a check-then-write race cannot slip a terminal run back open. Same-status rewrites stay allowed because a late leader reply rewrites the transcript of a `done` or `lost` run.
- `blocked` is deliberately not terminal: it is resumable, so `blocked` to `done` is a normal write.
- A refusal is a `warn`, never an error: the reaper, delivery, await and dismiss all lose races by design, and the transitions table is where the loser is read afterwards (`actor`, `applied`, `reason`).
- Rejected option: guarding in the callers. Six writers exist and a seventh would forget; the store is the one place every writer passes.
- The cap constant lives next to `requeue_run`; delivery no longer keeps its own attempt limit, since the store's cap at 3 always fired first. Guess: that is why the old fifth-attempt test moved to the cap.
- Find the actor names with `rg -n '"(reaper|delivery|await|dismiss)"' crates`.

---
type: bee.pattern
title: Reconcile closes an open run silent over 24 hours only when its agent is provably gone; unreadable liveness is left alone
description: "Practice: waggledance runs reconcile classifies open runs silent >24h as fresh, alive_silent, close_lost or unknown; only close_lost is written, as lost through the guarded status path with actor reconcile; doctor and status count the same silent runs"
tags: [runs, reconcile, liveness, stale-runs, doctor]
timestamp: 2026-12-18
bee:
  id: reconcile-closes-a-silent-run-only-when-its-agent-is-provably-gone
  lifecycle: active
  areas: [orchestration]
  polarity: practice
  signature: nine working runs older than a day that nothing will ever finish
  anchors: [crates/waggledance/src/reconcile.rs, crates/waggledance/src/doctor.rs, crates/waggledance/src/cli.rs, crates/waggledance-core/src/repository.rs]
  sources: [docs/history/wd-goal-verification/CONTEXT.md]
---

# Reconcile closes a silent run only when its agent is provably gone

Read when: open runs sit in working, queued or blocked for days, `runs reconcile` left one open, or doctor warns `stale runs`.

- Silence is the later of `last_signal_at` and `updated_at`; a stamp that does not parse is `unknown`, never silent, so an unprovable age closes nothing.
- Liveness has three answers, not two. A liveness source that cannot read the agent returns `None` and the run stays open. Only a Paseo `AGENT_NOT_FOUND` report, an archived agent, or a pane absent from a herdr snapshot counts as gone. A failed snapshot must never read as every pane gone.
- Rejected option: close on silence alone. A leader can be alive and quiet for a day; closing it would orphan live work.
- The write goes through `update_run_status`, so a run that went terminal between the list and the write is refused and recorded, not overwritten.
- Doctor and `status` count by time only and do not ask agents; the count is a cheap prompt to run the verb, which does the liveness read.
- Find the threshold and reason text with `rg -n 'SILENT_AFTER|REASON' crates/waggledance/src/reconcile.rs`.
- Restart and retry repeat nothing because the status write is the sole writer: a reopened file-backed DB keeps `lost`, a second apply lists no row, and `requeue_run` answers NotWorking without a write. A refused late finish still records one unapplied transition, so count applied rows, not all rows, after a late reply. Proven by `nine_old_working_runs_close_once_across_a_restart_and_a_retry`; in-memory tests cannot show a restart.

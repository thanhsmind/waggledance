---
type: bee.pattern
title: The Pi Durable wd takes every outside request through a host spool and is the only opener of the Pi store
description: "Practice: integrations/wd runs one long-lived process that owns the Pi Durable SQLite store; Telegram updates and every other caller become rows in spool.db keyed by a unique key, drained in insert order into submit with requestId key#attempt; sends are keyed in an outbox by submission id and part index; the offset advances only after the spool insert."
timestamp: 2026-12-05
bee:
  id: wd-pi-durable-runtime
  lifecycle: active
  areas: [orchestration]
  anchors: [integrations/wd/src/app.ts, integrations/wd/src/spool.ts, integrations/wd/src/telegram.ts, integrations/wd/src/harness.ts, integrations/wd/src/config.ts, integrations/wd/src/lock.ts, integrations/wd/src/tools/index.ts, integrations/wd/src/tools/mcp.ts]
  sources: [docs/history/wd-pi-durable/CONTEXT.md, docs/history/wd-pi-durable/plan.md]
  polarity: practice
  signature: a request for wd from Telegram, main or the board
---

# The Pi Durable wd takes every outside request through a host spool and is the only opener of the Pi store

Read when: you add a caller that must reach wd, change how wd answers on Telegram, or see a duplicate or missing wd reply after a restart.

Locked by wd-pi-durable D1, D4-D6, D8, D9, D12, D13 (`docs/history/wd-pi-durable/CONTEXT.md`). The OpenClaw path it replaces is [wd-direct-leader](wd-direct-leader.md).

## Why it is shaped this way

- Pi Durable writes one storage from one process with no cross-process locking. So only the long-running wd process opens `pi.sqlite`, and `wd.lock` refuses a second process on the same home. A caller never opens the Pi store; it inserts a spool row.
- The spool is a separate SQLite file so a caller can insert while wd is down and the row runs when wd returns. The unique key plus `INSERT OR IGNORE` makes a retried insert a no-op; `requestId = key#attempt` makes a retried submit return the first submission. Together a restart between submit and the offset write runs an update once.
- Telegram has no idempotent send. The outbox records a part after Telegram's ok, so a crash in that gap can repeat one part. That window is accepted by the owner's plan, not closed.
- Only a row with `deliver` on is sent to Telegram; board and cron rows go to the ops conversation and stay silent. Spool `seq` never reuses a number (AUTOINCREMENT) because the daemon's inbox seq can.
- Secrets come only from the file `WD_ENV_FILE` names, which must sit outside the repo, and the logger redacts their values.
- The eight waggledance tools each spawn `waggledance mcp` per call, as `wd-bridge.py` does. `handoff` derives its corr from the tool call id as `t-<6 hex>` (a `:` in it skips the daemon's hand-off origin logic) and is the one replay-safe tool, because the daemon refuses a second run for the same request id; a 6 hex corr can collide across two different calls in one project, a guess accepted as rare. Its origin comes from the running spool row of the calling conversation, since a tool cannot see its submission's source. `permit` refuses without `req_id` before any call.

## Rejected

- A second writer for `wd agent` to the Pi store: single-writer storage, rejected in the plan.
- Advancing the Telegram offset before the spool insert: a crash then loses the update.

## Find the current shape

Read `integrations/wd/src/spool.ts` for the table columns and `integrations/wd/README.md` for the run and state layout; `npm --prefix integrations/wd test` proves the guarantees on a fake Telegram server and a faux model. Conditions: holds while the package pins Pi Durable 1.8.0, an experimental API.

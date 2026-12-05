# Hat wave synthesis — wd-pi-durable

Plan-step wave, five seats, 2026-12-05. Seat reports live under `.bee/mailbox/` in the main checkout (jobs 1796469682114-4143601-1 alternatives, 1796469682115-4143606-1 user-impact, 1796469682115-4143609-1 risks, 1796469792262-4146617-1 value, 1796470396755-4157475-1 facts-gaps). facts-gaps failed to spawn twice ("does not carry the worker-guard hook") and ran on the third try against the first draft; its findings were re-checked against the revised plan.

## Blockers, all resolved in plan.md

| Finding | Seats | Resolution |
|---|---|---|
| `wd agent` and `wd submit` would write the single-writer Pi store from a second process | alternatives, risks, value, facts-gaps, user-impact | Host SQLite spool with unique keys; the unit is the only store writer (claims 6, 17) |
| Ack on submit loses a report when the model run fails | user-impact, risks, facts-gaps | `wd agent` waits for the run's end and prints ok only then; failure exits non-zero so the daemon retries and dead-letters as today (claims 8, 15) |
| Every submission would send to Telegram, spamming board rows | user-impact, facts-gaps | Delivery flag stored per spool row; only owner chat and `--deliver` rows send |
| `inbox-<seq>` can collide after seq reuse | risks | Key adds a sha256 prefix of the frame (claim 16) |
| No cost control for an always-on GPT-6 Astra agent | value | Separate ops conversation for silent rows, explicit compaction, per-run usage recorded |

## Warnings applied

- Follow-up tools folded into slice 1 (alternatives, value); slice 1 split into core and tools cells (alternatives).
- Seq parsed only from the first `[waggledance#… #N]` tag; a frame without it exits non-zero (alternatives, facts-gaps).
- Long answers split at 4,096 characters, plain text, five-try dead letter; typing indicator (user-impact).
- Vietnamese voice and the Done/Proof/Left/Where report shape (user-impact).
- `permit` always carries `req_id`; `reply`, `redo`, `permit` not replay-safe; `handoff` corr from the tool call id in `t-<6 hex>` shape (risks, facts-gaps).
- Cutover runbook: back up OpenClaw config, list open tasks, clear any webhook, stop OpenClaw's wd first (risks, user-impact).
- Board wakes and `check-series-inventory` named in the slice-3 reroute (facts-gaps, D2).

## Left open for the owner

- Residual duplicate window on a crash between Telegram's ok and the outbox write (risks W6, value W4).
- OpenAI key access to `gpt-6-astra`; README vs spec on interrupted tools — both decided by slice-1 proofs.

## Mandate 1 — Structure (leader)

Coverage: D1–D13 each cited in Requirements and landing in at least one slice. Cells: wdp-1..wdp-4 carry files, deps and proofs in the preview; full packets at prep. Dependencies: wdp-1 → wdp-2, wdp-1 → wdp-3 → wdp-4, a DAG within slice 1. Key links: spool (wdp-1), tools (wdp-3), wake entry (slice 2), agent-works reroute (slice 3). Scope: no cell edits Rust. No BLOCKER remains.

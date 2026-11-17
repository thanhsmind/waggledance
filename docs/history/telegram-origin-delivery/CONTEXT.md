# telegram-origin-delivery — CONTEXT

## Ask

Spec drop `sup-20261117-7c3e`. The owner, verbatim (2026-11-17): "Gỡ các thông
báo từ Wd qua telegram, chỉ những task nào được yêu cầu bằng telegram thì mới trả
lời bằng telegram".

Today every row in wd's inbox (result, question, blocked, permission, error,
closed, progress, board) wakes wd with
`openclaw agent --agent wd --message <frame> --deliver --channel telegram --json`
(`crates/waggledance/src/wake.rs`, `report_argv`), and both instruction lines tell
wd to write a Telegram message. On 2026-11-16 the `sup-20261116-ca66` frames
`#120..#130` and `#131` each became a Telegram message though the owner never
asked for those tasks on Telegram.

`openclaw agent --help` (OpenClaw 2026.3.13): `--deliver` "Send the agent's reply
back to the selected channel (default: false)". Without it the turn still runs in
wd's main session; its reply is not sent.

## Locked decisions

- D1. A task's origin is the channel the owner used to ask for it. It is stored
  once, on the `tasks` row (new nullable column `origin`, migration 16), when the
  hand-off inserts the row. A `reply`/`redo` (`<corr>:<n>`) never changes it.
- D2. Origin is a closed set in `waggledance-core`: `telegram`, `board`, `cron`,
  `session`. Only `telegram` delivers to Telegram. NULL (old rows, a caller that
  sent none) means "not Telegram".
- D3. `wd-bridge.py handoff` takes a required `--origin {telegram,board,cron,session}`
  and passes it as env `WAGGLEDANCE_ORIGIN`, next to `WAGGLEDANCE_CALLER=wd`. The
  dispatch tool schema stays without a wd field, as before. The daemon parses the
  env value at the dispatch boundary; an unknown value is a tool error that names
  the four valid values, and no run is queued.
- D4. The wake decides per inbox row: Telegram only when the row's kind is not
  `board` and the row's corr has a task whose origin is `telegram`. Every other
  row (no task, NULL origin, any other origin, every `board`) wakes wd with the
  same argv minus `--deliver`, `--channel telegram` and `--reply-to`.
- D5. A silent row carries its own instruction line: process the report against
  the task wd handed off and route it where the task came from; this turn's reply
  is not sent to the user, so do not write to the user on Telegram. The board
  instruction drops its Telegram wording the same way. The Telegram report
  instruction stays as it is.
- D6. Ack, retry, dead-letter and seq order are unchanged: a silent turn acks on
  `status == "ok"` like a Telegram one.
- D7. The installed copy of the orchestrator skill in wd's workspace is updated by
  the repo's own installer (`waggledance setup openclaw`), not by hand. Running it
  on the owner's live host, and restarting the daemon on the new binary, is part
  of the owner's acceptance, not of this merge.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-direct-leader.md | pattern | the hand-off, inbox, wake and tasks table this feature changes |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/wake.rs` | the per-row openclaw argv (`report_argv`) and the instruction line (`frame`) |
| `crates/waggledance/src/mcp.rs` | the wd hand-off branch that inserts the task row |
| `crates/waggledance-core/src/repository.rs` | the `tasks` table, its insert and its migrations |
| `integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py` | how wd calls dispatch and which env it sets |

## Out of scope

- Showing origin in `waggledance_ask_state` or on the board.
- Changing what wd does with a non-Telegram task beyond the instruction line.

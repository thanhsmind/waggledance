# dismiss-runid-ask — CONTEXT

Follow-up of board-runid-asks. A run that is `blocked` with no request id and no
Paseo leader (a herdr pane run, e.g. run-c83ac015a8d7966c on wA:p3) shows on
`waggledance board` as a `b-<run>` permission ask whose hint is
`waggledance task <run> allow`. That hint cannot work: `allow` and `deny` need a
Paseo leader, and `accept` on a run id with no wd task closes nothing. The owner
cannot clear a stale ask through any sanctioned path.

## Locked decisions

D1. **`dismiss` is a task action.** `waggledance task <corr|run id> dismiss`
(MCP `waggledance_task` action `dismiss`) moves every `blocked` run of the corr's
run family (`runs_for_corr`) to status `dismissed`. It is a ledger-only change: it
allows nothing, denies nothing, sends nothing to any pane or leader, and leaves
any wd task and bee state as they are. A corr with no blocked run refuses by name.

D2. **`dismissed` is a terminal run status.** `RunStatus::Dismissed` joins the
terminal whitelist, so no poll, reaper or alert treats the row as open.

D3. **The board hint names an action that works.** A `b-<run>` ask says
`waggledance task <corr> allow` only when the run's pane is a Paseo leader
(`paseo:<id>`, not `pending`); otherwise it says `waggledance task <corr> dismiss`.

## Read set

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/mcp.rs` | `task_action`, `run_family_action` |
| `crates/waggledance/src/board.rs` | `build_asks` |
| `crates/waggledance/src/orchestrate.rs` | `RunStatus` |
| `docs/knowledge/patterns/supervisor-board.md` | ask sources and answer hints |

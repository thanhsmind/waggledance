# telegram-origin-delivery — plan

## Summary

wd's inbox reaches Telegram only for tasks the owner asked for on Telegram; every other
row still wakes wd, without delivery. Playbook: `skills/bee-planning/playbooks/feature.md`.

Lane: small. Decisions: `docs/history/telegram-origin-delivery/CONTEXT.md` (D1–D7).
Hat wave skipped: the ask is clear and its four behaviors are fixed by the owner's
spec; the wave's threshold is big, vague or high-risk work.
Architect skipped: one data shape (an origin on the task row) and one consumer
(the wake's per-row delivery choice); no competing designs survived D3/D4.

## Data shape

```text
TaskOrigin = Telegram | Board | Cron | Session        (waggledance-core, closed set)
  as_str / parse("telegram"|"board"|"cron"|"session") -> Result<TaskOrigin>
tasks.origin TEXT NULL                                (migration 16; NULL = unknown)
WdTask.origin: Option<TaskOrigin>                     (an unparseable stored value reads None)

Delivery = Telegram | Silent                          (wake.rs)
delivery(kind, task: Option<&WdTask>) -> Delivery     (pure)
  Telegram iff kind != "board" && task.origin == Some(Telegram)
```

The wake reads the task by the row's corr, decides `Delivery` in one pure function,
and both the frame's instruction line and the argv follow that one value.

## Throughput checkpoint

- Blocking first steps: the merged gate before any cell.
- Independent workstreams: the Rust path (core → mcp → wake) is one call chain;
  the bridge and its SKILL.md are a separate file set embedded by `setup.rs`.
- Shared mutable state: the `tasks` table gains one column, written once at insert.
- Smallest safe decomposition: tod-1 (Rust) and tod-2 (bridge + skill) run in
  parallel on disjoint files; tod-3 (knowledge) follows both.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | Every wake turn is delivered to Telegram today | read | `crates/waggledance/src/wake.rs:136` | `"--deliver",` |
| 2 | Without `--deliver` the turn runs and is not sent | ran | `openclaw agent --help` (2026.3.13) | `--deliver  Send the agent's reply back to the selected channel (default: false)` |
| 3 | Only a wd hand-off inserts a task row | read | `crates/waggledance/src/mcp.rs:1585-1590` | `let hand_off = request_id.filter(\|r\| caller == Some(paseo::WD_CALLER) && !r.contains(':'));` |
| 4 | The bridge already passes caller by env | read | `integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py:53` | `WD_ENV = {"WAGGLEDANCE_CALLER": "wd"}` |
| 5 | The installed skill is written by setup from the embedded files | read | `crates/waggledance/src/setup.rs:29-34` | `include_str!("../../../integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py")` |
| 6 | The schema is at version 15 | read | `crates/waggledance-core/src/repository.rs` | `pub const SCHEMA_VERSION: i64 = 15;` |

## Cells

- tod-1 (code): origin on the task row, set from `WAGGLEDANCE_ORIGIN` at the wd
  hand-off, and the wake's per-row delivery choice.
- tod-2 (code): `wd-bridge.py handoff --origin` and the orchestrator SKILL.md.
- tod-3 (docs): `docs/knowledge/patterns/wd-direct-leader.md` names the origin rule.
- tod-1t, tod-2t, tod-3t (test): the separate tester or checker of each cell above.
  Added at plan rev 1: the testers ran under the implementer cells, and merge needs a
  capped test-role dependent per cell.
- tod-1t, tod-2t, tod-3t (test): the separate tester or checker of each cell above.
  Added at plan rev 1: the testers ran under the implementer cells, and merge needs a
  capped test-role dependent per cell.

```json
[
 {
  "id": "tod-1",
  "feature": "telegram-origin-delivery",
  "title": "Deliver wd's inbox to Telegram only for tasks asked on Telegram",
  "lane": "small",
  "role": "code",
  "depends_on": [],
  "files": [
   "crates/waggledance-core/src/domain.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/wake.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Implement D1-D6 of docs/history/telegram-origin-delivery/CONTEXT.md; data shape in docs/history/telegram-origin-delivery/plan.md. (1) waggledance-core: a closed enum TaskOrigin {Telegram, Board, Cron, Session} with as_str and a parse that refuses any other string naming the four values; migration 16 adds nullable TEXT column `origin` to `tasks` (append to MIGRATIONS, bump SCHEMA_VERSION to 16, additive like every step); WdTask gains `origin: Option<TaskOrigin>` (a stored value that does not parse reads None); the task insert records the origin once (an Option; NULL when absent) — keep existing insert_task call sites compiling (add a sibling or a parameter, worker's choice) and expose it through Engine the way insert_task already is. (2) crates/waggledance/src/mcp.rs: in the wd hand-off branch (`let hand_off = request_id.filter(|r| caller == Some(paseo::WD_CALLER) && !r.contains(':'))`), read env WAGGLEDANCE_ORIGIN the same way WAGGLEDANCE_CALLER is read; parse it at the dispatch boundary BEFORE any run is queued: unknown non-empty value -> tool_error naming telegram, board, cron, session and no run row written; empty/absent -> origin None. Only a wd hand-off stores it; reply/redo (`<corr>:<n>`) never touch origin. (3) crates/waggledance/src/wake.rs: enum Delivery {Telegram, Silent}; a pure fn deciding it from (kind, Option<&WdTask>): Telegram iff kind != \"board\" and task.origin == Some(TaskOrigin::Telegram). tick() looks the task up by message.corr (a lookup error or no row -> Silent). report_argv takes the Delivery: Telegram keeps today's argv exactly (`agent --agent <id> --message <m> --deliver --channel telegram --json` [+ `--reply-to <telegram_to>`]); Silent is `agent --agent <id> --message <m> --json` with no --deliver, no --channel, no --reply-to. The frame's instruction line follows the same Delivery: Telegram reports keep REPORT_INSTRUCTION unchanged; a Silent report gets a new Vietnamese instruction: compare the report with the exact task wd handed to waggledance and process it where the task came from (e.g. move the result to the agent-works board); this turn's reply is not sent to the user, so do not message the user on Telegram about it; the board instruction keeps its list wording but drops 'viết cho người dùng trên Telegram' in favour of the same do-not-message rule. Frame shape `[waggledance#<corr> #<seq>] <project> — <label>: <body>` unchanged. Ack/retry/dead/order unchanged (D6). Tests (behavior, not structure): migration from a v15 DB keeps rows and adds origin NULL; parse refuses an unknown origin; hand-off with WAGGLEDANCE_ORIGIN=telegram stores Telegram, absent stores None, bogus refuses with no run; wake argv for a telegram-origin task row has --deliver/--channel telegram/--reply-to; for a NULL-origin task, a non-telegram origin, a corr with no task, and a board row the argv has none of the three and the message carries the silent instruction; existing wake tests updated only where they asserted Telegram delivery for a row whose task now has no origin. No code comments.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core task && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance wake && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mcp",
  "read_first": [
   "docs/history/telegram-origin-delivery/CONTEXT.md",
   "docs/history/telegram-origin-delivery/plan.md",
   "docs/knowledge/patterns/wd-direct-leader.md",
   "crates/waggledance/src/wake.rs"
  ],
  "must_haves": {
   "truths": [
    "A wake turn for a row whose task origin is telegram carries --deliver --channel telegram (and --reply-to when telegram_to is set)",
    "A wake turn for a board row, a corr with no task, or a task whose origin is NULL/board/cron/session carries none of --deliver, --channel, --reply-to and its message holds the silent instruction",
    "A wd hand-off with WAGGLEDANCE_ORIGIN=bogus is a tool error naming telegram, board, cron, session, and writes no run row",
    "A v15 database migrates to v16 keeping every tasks row with origin NULL"
   ],
   "artifacts": [
    {
     "path": "crates/waggledance-core/src/domain.rs",
     "substantive": "TaskOrigin enum and WdTask.origin"
    }
   ],
   "key_links": [
    "wake tick reads the task by message.corr and passes one Delivery to both frame and report_argv"
   ],
   "prohibitions": [
    "No change to ack, retry, dead-letter or seq order",
    "No field added to the waggledance_dispatch tool schema",
    "No code comments"
   ],
   "open_choices": [
    "insert_task gains a parameter vs a sibling insert"
   ]
  }
 },
 {
  "id": "tod-2",
  "feature": "telegram-origin-delivery",
  "title": "Make wd name a task's origin channel at hand-off",
  "lane": "small",
  "role": "code",
  "depends_on": [],
  "files": [
   "integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py",
   "integrations/openclaw/waggledance-orchestrator/SKILL.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Implement D3 and the wd-facing half of D4/D5 of docs/history/telegram-origin-delivery/CONTEXT.md. wd-bridge.py: `handoff` gains a REQUIRED `--origin` with choices telegram, board, cron, session (help text: the channel the owner used to ask for this task); hand_off passes it as env WAGGLEDANCE_ORIGIN alongside WAGGLEDANCE_CALLER=wd (extend the env for this call only; reply/redo/accept/permit stay unchanged); --dry-run prints `WAGGLEDANCE_CALLER=wd WAGGLEDANCE_ORIGIN=<origin> waggledance mcp` then the request; the printed JSON result gains \"origin\". SKILL.md (section 6 handoff and 'Message shapes'/'Handling a report or a board'): every example carries --origin; say wd picks telegram only when the owner asked on Telegram in this conversation, board for agent-works board items, cron for heartbeat/cron work, session when another leader or session asked; say that only telegram-origin tasks come back as turns whose reply goes to the user on Telegram, every other frame (and every board) arrives as a turn whose reply is not delivered — wd processes it (checks it against the task, moves the result to the board) and must not message the user about it. Replace the current sentence 'Your reply to that turn goes to the user on Telegram.' accordingly. Keep the language mix the file already uses. No code comments in the .py.",
  "verify": "python3 integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py handoff --project p --task x --origin telegram --dry-run && ! python3 integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py handoff --project p --task x --dry-run && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance setup",
  "read_first": [
   "docs/history/telegram-origin-delivery/CONTEXT.md",
   "integrations/openclaw/waggledance-orchestrator/SKILL.md"
  ],
  "must_haves": {
   "truths": [
    "handoff without --origin exits non-zero with an argparse error",
    "handoff --origin telegram --dry-run prints WAGGLEDANCE_CALLER=wd WAGGLEDANCE_ORIGIN=telegram waggledance mcp",
    "SKILL.md tells wd that only telegram-origin replies reach the user"
   ],
   "artifacts": [
    {
     "path": "integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py",
     "substantive": "--origin required with four choices"
    }
   ],
   "key_links": [
    "hand_off sets WAGGLEDANCE_ORIGIN in the env of its waggledance mcp child"
   ],
   "prohibitions": [
    "reply, redo, accept, permit unchanged",
    "No code comments"
   ],
   "open_choices": []
  }
 },
 {
  "id": "tod-3",
  "feature": "telegram-origin-delivery",
  "title": "Document the origin rule for wd's Telegram delivery",
  "lane": "small",
  "role": "docs",
  "depends_on": [
   "tod-1",
   "tod-2"
  ],
  "files": [
   "docs/knowledge/patterns/wd-direct-leader.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "action": "Sync docs/knowledge/patterns/wd-direct-leader.md with D1-D7 of docs/history/telegram-origin-delivery/CONTEXT.md as merged in tod-1/tod-2: the Hand-off row names --origin and env WAGGLEDANCE_ORIGIN; the Wake row and 'The wake and its ack rule' say Telegram delivery (--deliver --channel telegram, --reply-to) happens only for a non-board row whose corr's task has origin telegram, every other row wakes wd without delivery and with the silent instruction; the heartbeat section's tasks columns gain origin (migration 16); add docs/history/telegram-origin-delivery/CONTEXT.md to sources and cite telegram-origin-delivery D1-D7 in the opening 'Locked by' line. Pointers keep naming real symbols (verify each with grep). No other files.",
  "verify": "grep -n 'WAGGLEDANCE_ORIGIN' docs/knowledge/patterns/wd-direct-leader.md && .bee/bin/bee knowledge check",
  "read_first": [
   "docs/history/telegram-origin-delivery/CONTEXT.md",
   "docs/knowledge/patterns/wd-direct-leader.md"
  ],
  "must_haves": {
   "truths": [
    "wd-direct-leader.md states Telegram delivery only for telegram-origin non-board rows"
   ],
   "artifacts": [
    {
     "path": "docs/knowledge/patterns/wd-direct-leader.md",
     "substantive": "origin rule documented, sources list the new CONTEXT.md"
    }
   ],
   "key_links": [],
   "prohibitions": [
    "No other files"
   ],
   "open_choices": []
  }
 },
 {
  "id": "tod-1t",
  "feature": "telegram-origin-delivery",
  "title": "Verify the origin-gated Telegram delivery independently",
  "lane": "small",
  "role": "test",
  "depends_on": [
   "tod-1"
  ],
  "files": [
   "crates/waggledance/src/mcp.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/telegram-origin-delivery/CONTEXT.md"
  ],
  "must_haves": {
   "truths": [
    "Only a telegram-origin non-board row carries --deliver --channel telegram --reply-to on the real binary",
    "reply/redo never change a task's origin"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "No rewrite of the implementation"
   ],
   "open_choices": []
  },
  "action": "Separate tester for tod-1 (no shared context with its implementer): add the tests the implementation left unpinned and drive the wake live on the real binary in a scratch HOME with a recorder openclaw cli.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core task && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance wake && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mcp"
 },
 {
  "id": "tod-2t",
  "feature": "telegram-origin-delivery",
  "title": "Verify wd-bridge handoff --origin independently",
  "lane": "small",
  "role": "test",
  "depends_on": [
   "tod-2"
  ],
  "files": [
   "integrations/openclaw/waggledance-orchestrator/SKILL.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/telegram-origin-delivery/CONTEXT.md"
  ],
  "must_haves": {
   "truths": [
    "handoff without --origin exits non-zero",
    "the embedded setup copies pass cargo test -p waggledance setup"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "No rewrite of the implementation"
   ],
   "open_choices": []
  },
  "action": "Separate tester for tod-2: run the full cell verify including the cargo setup leg and check reply/redo/accept/permit stay unchanged.",
  "verify": "python3 integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py handoff --project p --task x --origin telegram --dry-run && ! python3 integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py handoff --project p --task x --dry-run && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance setup"
 },
 {
  "id": "tod-3t",
  "feature": "telegram-origin-delivery",
  "title": "Check the origin docs against the code",
  "lane": "small",
  "role": "test",
  "depends_on": [
   "tod-3"
  ],
  "files": ["docs/knowledge/patterns/wd-direct-leader.md"],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/knowledge/patterns/wd-direct-leader.md"
  ],
  "must_haves": {
   "truths": [
    "Every origin and wake statement in wd-direct-leader.md matches the code"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "Read-only"
   ],
   "open_choices": []
  },
  "action": "Second worker for the docs cell: read-only parity check of wd-direct-leader.md against wake.rs, mcp.rs, repository.rs and wd-bridge.py.",
  "verify": "grep -n 'WAGGLEDANCE_ORIGIN' docs/knowledge/patterns/wd-direct-leader.md && .bee/bin/bee knowledge check"
 }
]
```


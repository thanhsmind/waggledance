# supervisor-board — CONTEXT

Request: spec-drop sup-20261209-8aa6 from beehive@14396b963, execute mode. The owner
wants every human-opened session to act as a supervisor: it routes work to leaders,
reports from durable records, and relays leader asks. A `/clear` must lose nothing.
bee owns the role text, the doctrine and the SessionStart hook. waggledance owns W1
(role signal), W2 (`waggledance board`) and W3 (the supervisor skill template).

## Locked decisions

D1. **W1 role env rides `paseo run --env`.** Every leader waggledance starts goes
through `paseo::run_args`. That argv gains `--env WAGGLEDANCE_ROLE=leader`,
`--env WAGGLEDANCE_RUN_ID=<run id>` and, when the run has a request id,
`--env WAGGLEDANCE_CORR=<corr>`. The corr is the request id without a trailing
`:<n>`. A follow-up sent with `paseo send` into a live leader keeps that leader's
first env, so `WAGGLEDANCE_RUN_ID` names the run that started the leader. The board
names the leader's newest run. Paseo 0.19.1 on this host documents `--env` (`paseo run
--help`). An older Paseo without the flag would fail every leader start. That risk is
accepted, because this host is the only one.

D2. **The role lookup has three sources, and any one of them makes a leader.**
`waggledance board` takes `--agent-id`, falling back to `$PASEO_AGENT_ID`. The
session is a leader when any of these holds:
- `WAGGLEDANCE_ROLE=leader` is in its env;
- a run's pane is `paseo:<agent id>`;
- Paseo's agent record `<PASEO_HOME>/agents/*/<agent id>.json` carries the label
  `waggledance.role=leader`.

The agent record covers the race at SessionStart, when delivery may not have written
the pane yet. It also covers leaders started before W1 shipped. `run_id` comes from
the first source that has one, in this order: the newest run on that pane,
`WAGGLEDANCE_RUN_ID`, then the `waggledance.run` label. Any other session is a
supervisor.

D3. **The board reads the registry directly.** It opens `registry.db` itself and never
goes through MCP or the daemon. It reads Paseo's agent records read-only. It never
calls the `paseo` CLI, so it stays well inside bee's 3 s timeout and works while the
daemon is down.

D4. **project_id.** The board canonicalizes `--cwd` (default: the current dir). A
linked git worktree maps to its main root through the `gitdir:` line of its `.git`
file. The board then takes the longest registered root that holds that path. With no
match, `project_id` is null.

D5. **requests.** One row for each run whose status is `queued`, `working` or
`blocked`, across every project, newest first. Steer notes (`paseo::is_steer`) are
left out. `corr` is the request id without its `:<n>` suffix, null when the run has no
request id. `summary` is the same `task_summary` the leader runs in `ask_state`
use.

D6. **asks: the kinds that wait on the human are `question` and `permission`.** The
three sources are:
- (a) Inbox rows of kind `question` with no `answered_at`, unless their corr's task
  row is closed. The id is `q-<seq>`.
- (b) `permission_requests` rows with neither `answered_at` nor `closed_at`. The id is
  `p-<req_id>`, and `req_id` is set.
- (c) A `blocked` run whose corr has no such (b) row. These are non-wd leaders, which
  the permission watcher does not track. The id is `b-<run_id>` and `req_id` is null.

`result`, `progress`, `error`, `closed` and `board` are not asks. `answer_with` is
`waggledance task <corr> reply --text "<answer>"` for a question, and
`waggledance task <corr> allow` for a permission, with `--req-id <id>` when the
request id is known. Deny is the same line with `deny`.

D7. **A question is answered when its corr gets `reply`, `redo` or `accept`.** Inbox
gains `answered_at` in a new migration. `waggledance task` stamps every unanswered
question row of that corr. The migration backfills `answered_at = created_at` for
question rows whose task is closed, or whose corr family got a newer run after the
question, because that run was the answer.

D8. **`waggledance task` works for a corr that has no task row.** Today only wd
hand-offs get a `tasks` row. A corr without one now resolves through its runs: the
newest run whose request id is `<corr>` or starts with `<corr>:`.
- `reply` and `redo` queue a leader run `<corr>:<n>` with `follow_up_of` set to that
  newest run. The caller is the root run's caller. The generic follow-up routing then
  takes the run to the family's leader.
- `accept` stamps the corr's questions answered and closes nothing. The idle sweep
  archives the leader.
- `allow` and `deny` resolve the leader from the newest family run with a `paseo:<id>`
  pane. Without `--req-id`, they take the newest of that leader's pending requests
  from `paseo permit ls`. A wd corr keeps its current path unchanged.

D9. **Plain board.** Without `--json` the board prints one human-readable block:
role, project, requests, asks, and the answer line of each ask.

D10. **W3.** `docs/waggledance-supervisor-skill-template.md` is rewritten as the
standing role of every human-opened session. It keeps the routing tiers, the mode
gate and steer notes. It adds the board-first start and `/clear` recovery, ask relay
through `waggledance task`, read-only answers, and the never-edit rules.
`waggledance doctor --fix` installs it from the binary. The hub copy goes through its
own project.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-direct-leader.md | pattern | inbox, tasks, task verbs and the permission watcher the asks read |
| docs/knowledge/patterns/paseo-leader-dispatch.md | pattern | the leader start argv, follow_up_of, steer and run statuses |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/paseo.rs` | `run_args`, the one leader argv builder |
| `crates/waggledance/src/delivery.rs` | the one site that builds a leader spec |
| `crates/waggledance/src/mcp.rs` | `task_action`, `task_summary`, `dispatch_to_leader` |
| `crates/waggledance-core/src/repository.rs` | inbox, tasks, permission_requests and runs tables |

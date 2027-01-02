---
type: bee.pattern
title: A human-opened session reads waggledance board to learn its role, its open requests and the asks that wait on the human
description: "Practice: every leader waggledance starts carries WAGGLEDANCE_ROLE=leader in its environment; every other session is a supervisor. waggledance board is the supervisor's one read: it opens registry.db and Paseo's agent records directly, names the session's role and project, lists the open requests and lists the asks (a question, or a permission) that wait on the human, each with the waggledance task line that answers it. A question stays on the board until its corr gets reply, redo or accept."
timestamp: 2026-12-09
bee:
  id: supervisor-board
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance/src/board.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/paseo.rs, crates/waggledance-core/src/repository.rs]
  sources: [docs/history/supervisor-board/CONTEXT.md, docs/history/supervisor-board/plan.md, docs/history/fleet-run-hygiene/CONTEXT.md, docs/history/open-ask-holds-leader/CONTEXT.md]
  polarity: practice
  signature: a session asks if it is a leader or a supervisor
---

# A human-opened session reads waggledance board to learn its role, its open requests and the asks that wait on the human

Read when: a session must know whether it is a leader or a supervisor, a `/clear` wiped what a supervisor knew, or a leader's question or permission request is waiting and you need the command that answers it.

Locked by supervisor-board D1-D10 (`docs/history/supervisor-board/CONTEXT.md`). bee owns the
role text and the SessionStart hook that runs the verb; waggledance owns the signal, the
verb and the skill template (`docs/waggledance-supervisor-skill-template.md`).
The path behind the asks is in [wd-direct-leader](wd-direct-leader.md) (inbox, tasks,
permission watcher, `waggledance task`) and [paseo-leader-dispatch](paseo-leader-dispatch.md)
(runs, the leader start).

## The role signal

Every leader waggledance starts goes through one argv builder, so it carries
`WAGGLEDANCE_ROLE=leader`, `WAGGLEDANCE_RUN_ID=<run id>` and, when the run has a request
id, `WAGGLEDANCE_CORR=<corr>` as `paseo run --env` pairs (D1). The corr is the request id
without a trailing `:<n>`. A follow-up sent with `paseo send` into a live leader keeps
that leader's first env, so `WAGGLEDANCE_RUN_ID` names the run that started the leader;
the board reports the leader's newest run.

The board takes `--agent-id`, falling back to `$PASEO_AGENT_ID`. The session is a leader
when any of three sources holds (D2): the env pair is set; a run's pane is
`paseo:<agent id>`; or Paseo's agent record `<PASEO_HOME>/agents/*/<agent id>.json`
carries the label `waggledance.role=leader`. The third covers the race at SessionStart,
before delivery has written the pane, and leaders started before the env existed. Any
other session is a supervisor. `run_id` comes from the first source that has one: the
newest run on the pane, then `WAGGLEDANCE_RUN_ID`, then the `waggledance.run` label.

The env alone is not enough: a leader started by an older build has none, and the pane
is written after the session starts.

## The board

`waggledance board [--json] [--cwd <dir>] [--agent-id <id>]` opens `registry.db` itself
and reads the agent records read-only. It never goes through MCP, the daemon or the
`paseo` CLI, so it stays inside bee's 3 s hook timeout and works with the daemon down
(D3). Without `--json` it prints one readable block: role, project,
requests, asks, and each ask's answer line (D9).

The JSON is `{role, project_id, run_id, requests, asks}`. Find the row fields in the
`Request` and `Ask` structs of `board.rs`; do not copy them here.

- **`project_id`**: `--cwd` (default the current dir) is canonicalized. A linked git
  worktree maps to its main root through the `gitdir:` line of its `.git` file; then the
  longest registered root holding the path wins. No match gives null (D4).
- **Row scope** (board-project-scope D1-D3): only the board whose `project_id` is
  `waggledance` lists every project's requests and asks; that is the fleet supervisor.
  Any other registered project's board keeps only rows whose `project_id` is its own,
  and drops an ask with a null `project_id`. A cwd that maps to no project gets no rows.
  A session outside waggledance never sees another project's work.
- **`requests`**: one row for each run whose status is `queued`, `working` or `blocked`,
  in the board's row scope, newest first. Steer notes are left out. `corr` is the request id
  without `:<n>`, null when the run has none (D5).
- **`asks`**: the kinds that wait on the human are `question` and `permission`; `result`,
  `progress`, `error`, `closed` and `board` mail are not asks (D6). Three sources:
  1. an inbox `question` row with no `answered_at`, unless its corr's task row is closed
     (id `q-<seq>`);
  2. a `permission_requests` row with neither `answered_at` nor `closed_at` (id
     `p-<req_id>`, `req_id` set);
  3. a `blocked` run whose corr has no open permission row (id `b-<run_id>`, `req_id`
     null). That covers a non-wd leader the permission watcher does not track (D6), and
     also a blocked run whose permission row was already answered or closed. A blocked run whose corr
     has an open permission row shows once, as that row. A question and a permission of
     one corr each show, and so does each blocked run of one family.

## The unpromoted list

On a supervisor session the JSON also carries `unpromoted` and `unpromoted_truncated`; a
leader's board leaves both out. `unpromoted` lists the fleet's worktrees whose verdict is
`unpromoted` or `orphaned`, each with the `waggledance dispatch` line that hands it to
that project's leader. The probe runs under its own deadline inside the 3 s hook budget,
and `unpromoted_truncated` true means the list is incomplete, not that the fleet is clean.
`kept` lists worktrees someone is working in, or whose owner is not certain, with the
reason and the leader's state. They carry no dispatch line: leave them alone.
The verdicts and what they never do are in
[fleet-worktree-ledger](fleet-worktree-ledger.md).

## Answering an ask

Each ask carries its `answer_with` line (D6): `waggledance task <corr> reply --text
"<answer>"` for a question, `waggledance task <corr> allow` for a permission, with
`--req-id <id>` when the request id is known. `deny` is the same line with `deny`. The
supervisor relays the human's answer through that line; it never answers for the human.

A `b-<run_id>` ask says `allow` only when its run's pane is a Paseo leader
(`paseo:<id>`, not `pending`), because `allow` and `deny` answer through that leader.
Any other blocked run (a herdr pane such as `wA:p3`, or a leader not yet started) says
`waggledance task <corr> dismiss`. `dismiss` moves every `blocked` run of the corr's
family to the terminal status `dismissed` on the ledger and does nothing else: no
permission is allowed or denied, nothing is sent to a pane or leader, and any wd task
and bee state stay as they are. `dismiss` also stamps `answered_at` on every open
question of the corr: ledger only, it starts no run and sends nothing. It refuses by name
only when the corr has no blocked run and no open question: `corr <corr> has no open ask
to dismiss`. Its reply lists the dismissed runs and the closed question seqs. It is how
the human clears a stale ask nobody can answer any more, or closes an ask whose work is
proven finished (dismiss-runid-ask D1–D3; open-ask-holds-leader D3).

A question is answered when its corr gets `reply`, `redo` or `accept` (D7): `waggledance
task` stamps `answered_at` on every unanswered question row of that corr. `waggledance
task` also serves a corr that has no task row, through its runs (D8; see
[wd-direct-leader](wd-direct-leader.md), "Follow-up commands"). Supervisor-session
dispatches have no task row, so without D8 their asks could not be answered.

## Known limits

- A `blocked` run with no request id (or an empty one) gives an ask whose corr is the run
  id: `runs_for_corr` also matches a run by its `id` and the `<run id>:` reply runs, so
  every task verb accepts a run id where it takes a corr. Dispatching with
  `--request-id` still keeps the family under one readable corr.
- A question stays on the board until `reply`, `redo`, `accept` or `dismiss`. An old wd
  task left open keeps its question there; `accept` or `dismiss` clears it.
- An open question holds the leader of its corr's newest run (open-ask-holds-leader D1,
  D2): `paseo::held_work` counts it beside a `waggledance hold` and live Paseo children, so
  the run stays `working`, the idle sweep keeps the leader and the heartbeat does not nudge
  it. The inbox has no sender column, so the newest run of the corr stands for the leader
  the answer goes to. The hold ends when the question is answered by `reply`, `redo`,
  `accept` or `dismiss`; the held run then ends `done` as before.
- The env rides `paseo run --env`. A Paseo without the flag would fail every leader
  start; accepted, because Paseo 0.19.1 on this host documents it. If a leader will not
  start after a Paseo change, check `paseo run --help` first.

## Pointers

- `crates/waggledance/src/board.rs` — `run`, `read`, `resolve_role`, `project_for_cwd`,
  `worktree_main`, `build_requests`, `build_asks`, `plain`.
- `crates/waggledance/src/mcp.rs` — `task_action`, `run_family_action`, `stamp_answered`,
  `permit_task`: the verbs `answer_with` names.
- `crates/waggledance/src/paseo.rs` — `leader_env`, `run_args`: the `--env` pairs of a
  leader start.
- `crates/waggledance-core/src/repository.rs` — migration 20 adds `inbox.answered_at`
  and backfills closed-task corrs and corrs whose family got a later run; the open-ask
  reads are `unanswered_questions`, `open_permission_requests`, `list_open_runs`,
  `runs_for_corr`. Find them by name.
- `docs/waggledance-supervisor-skill-template.md` — the role text a supervisor session
  loads; `waggledance doctor --fix` installs it from the binary.

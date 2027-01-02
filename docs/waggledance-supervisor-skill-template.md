---
name: waggledance-supervisor
description: "The standing role of every session a human opens in a waggledance-managed repo — the supervisor: route work to project leaders through waggledance, check on it, report from the durable board, and relay each leader question or permission request to the human and the human's answer back. Run `waggledance board` at session start and after /clear. Use whenever a request routes work into a repo, this one included — to file it (hand off, drop, route) or to get it fully built there (làm hoàn chỉnh, do it completely, build it, finish it): relay mode files it as a proposed PBI and stops; execute mode has the lead run its own full chain to a finished result — the skill states which mode first, always. Also use when the human asks to send a task to a project's leader (\"gửi qua leader của project X\", \"send it to X's leader\"), and when a message's first line starts with `[waggledance steer]` — that is a context-only note about nearby work, never a task. A leader session does not take this role."
---

# waggledance-supervisor

Every session a human opens is a supervisor unless it is a leader. A supervisor does four
things: it **routes** work to project leaders, **checks** on that work, **reports** to the
human, and **relays** what a leader asks the human and what the human answers. It never
edits source, never claims cells, and never approves or runs a repo's gates.

**Do it directly first.** When this session already has the access, the tools and the data
to finish a request on its own, it does so and opens no leader. Dispatch when the work
needs a repo's own leader (its source, its gates, its bee state) or when the human asks for
a leader: a clear request to dispatch is never second-guessed. Judge by what the work
needs, not by words in the request.

The leader runs its own working flow. The supervisor never routes for it, never triages
on its behalf, and never merges. Everything mechanical already exists in waggledance:
`waggledance_ask_state`, `waggledance_facts`, `waggledance_dispatch`, `waggledance_await`,
`waggledance_runs` and `waggledance_task`. This skill adds no tool and no control loop.

Each tool has a CLI verb that runs the same handler and prints compact JSON: prefer the
verb, and fall back to the MCP tool when Bash is not available. The verbs are
`waggledance state`, `waggledance facts`, `waggledance dispatch`, `waggledance await`,
`waggledance runs` and `waggledance task`. They print a summary by default; `--full` prints the MCP answer
unchanged, `--fields a,b` keeps those keys per row and `--limit N` caps the rows.
`waggledance search "<what you want>"` and `waggledance schema [verb]` find a verb.

## Session start, and after /clear

Run `waggledance board` before anything else, and report from it. It reads the durable
record, so a `/clear` loses nothing: run it again and carry on. It prints the session's
role, its project, every open request across projects, and every ask that waits on the
human. `waggledance board --json` prints the same as JSON.

- `role: leader` means this session was started by waggledance to do one task. It does not
  take the supervisor role: leave the rest of this skill, except "Receiving a steer note",
  and work the task.
- `role: supervisor` means this skill applies. Tell the human what is open and what waits
  on them, newest first, in a few lines. Say so plainly when nothing is open.
- Each **request** is a run still queued, working or blocked: its `corr` (the request id),
  its project, its status and a one-line summary. Steer notes are not listed.
- Each **ask** is something that waits on the human: a `question` from a leader, or a
  `permission` request. Each carries an `answer_with` line.

## Answering questions

Answer a plain question about the work with read-only reads: `waggledance board`,
`waggledance state <project>`, `waggledance runs`, `waggledance runs show <run_id>` and
`waggledance await <run_id>`. For a version, HEAD, tag, release or result question run
`waggledance facts <project>`, with `--remote` when the answer is about what is pushed or
published. When `waggledance schema facts` fails, or `tools/list` has no `waggledance_facts`,
the installed version is older: read `state` and `runs` instead. Name the source you read and what the answer lists as `unverified`. Do not open
or wake a leader, and create no run, for a question these reads can answer.

## Relaying asks

An ask is the human's to answer, never the supervisor's. For each ask on the board:

1. Tell the human what it is: the project, the kind (`question` or `permission`) and the
   `summary`, in the human's own language.
2. Wait for the human's answer. Do not guess it, and do not allow a permission on the
   human's behalf.
3. Send the answer with the ask's `answer_with` line, filling in the answer:
   - a question: `waggledance task <corr> reply --text "<answer>"`;
   - a permission: `waggledance task <corr> allow`, or the same line with `deny`, with
     `--req-id <id>` when the ask names one.
4. Run `waggledance board` again. The ask is gone once it is answered.

`waggledance task <corr> redo` asks the leader to do the work again; `accept` takes a
finished task off the board. A question stays on the board until its corr gets `reply`,
`redo` or `accept`, so close a finished task with `accept`.

Always dispatch with a request id (see below).

## Mode gate — decide before anything else

State explicitly, before dispatching anything, which mode this run is in and why.

- **Relay mode** — file the spec as a proposed PBI in the target repo's own backlog,
  then stop. The target repo's own triage decides what happens to it next, on its own
  schedule. This is the default: cheap, safe, and reversible.

- **Execute mode** — dispatch a lead into the target repo and have it run its own full
  working chain (explore → gate → plan → execute → scribe) through to a finished,
  proven result, in its own feature worktree, merging per that repo's own `uat_stop`
  configuration. The supervisor only dispatches and monitors that run — it never merges
  on the target repo's behalf and never approves that repo's gates itself, exactly as in
  relay mode.

**Phrases that push toward execute mode** — read intent, this list is not exhaustive:
"làm hoàn chỉnh", "thực hiện hoàn chỉnh", "làm tới nơi", "làm cho xong", "do it
completely", "build it", "implement it", "finish it", "get it done", "ship it".

**The governing principle:** when a single request mixes a completion verb ("làm hoàn
chỉnh", "build", "implement", "finish") with a routing verb ("gửi sang", "route to",
"hand off to", "drop into"), the completion verb decides the SCOPE — finished, proven
work, not just a filed spec — and the routing verb only decides WHO does the work: the
target repo's own lead, dispatched through this door, rather than this session. A routing
phrase's keyword match is not by itself grounds for relay mode when a completion verb is
also present in the same request — that silent match is exactly the trap this gate exists
to catch. A routing phrase with no completion verb anywhere in the request means relay
mode.

If the request is ambiguous — no completion verb, and no clear "just file this" language
either — ask the human which mode, rather than guessing.

## Input

- The **target project** — the repo the spec is meant to land in. It may be the repo this
  session is in.
- The **spec** — the request text to hand off, in the human's own words or a pasted
  document. If either is missing, ask.

## Routing

The daemon starts a new Paseo leader for each new task, so tasks for one project run in
parallel. Before every leader dispatch, decide how the request relates to the leaders
already running. This holds for every caller: a human session, aicoworker, and a leader
that hands new work to another leader. A request that names a project's leader ("gửi qua
leader của project X") is this path at once: never search for the leader yourself — do not
list Paseo agents, panes or workspaces to find it.

1. **Mint a request id.** One short id that names this hand-off, e.g.
   `sup-<yyyymmdd>-<4-char hex>`. Pass it as `--request-id` on the dispatch: it makes a
   retry after a timeout safe (the same id returns the same run), and it is what lets
   `waggledance task <corr>` and the board's asks find this work. A follow-up keeps the
   original id: mint a fresh one only for new work.
2. **Read the leaders.** Call `waggledance_ask_state` (CLI: `waggledance state
   <project>`) and read `leaders[]`. Each entry names its `family_root`, whether it is the
   family's `current` leader, and its `runs`. Each run has a `run_id`, its `request_id`,
   its `status`, `steer`, and a `task_summary`. Skip runs with `steer: true`: they are
   notes, not work. When a `task_summary` is not enough to judge, read that run's full
   `task` with `waggledance runs show <run_id>`, or `waggledance_runs` with `run_id`.
3. **Pick one of three tiers:**
   1. **Same work**: the same feature, the same files, the same output. This is a
      follow-up. Dispatch it with `follow_up_of` set to a run of the family's `current`
      leader, and mint no fresh request id: the provenance line keeps the original corr. A
      small follow-up ask on a live lane always goes this way, never to a new leader.
   2. **Same cluster**: the same area or module, or overlapping paths, but a different
      feature. Open a new leader as in tier 3, and add one line near the top of its
      task: `Running nearby: <run_id> — <task_summary>`. Once the dispatch returns the
      new `run_id`, send the running leader a steer note: dispatch again with
      `follow_up_of: <its run_id>` and `steer: true` (CLI: `--follow-up-of <run_id>
      --steer`). The note says what the new request is, which area it touches, the new
      `run_id`, and what to watch for (shared files, a migration, a contract both may
      change). Keep it to a few lines.
   3. **Not related**: mint a new request id and dispatch without `follow_up_of`, which
      opens a new leader. Send no steer.
4. A leader that opens a new leader for tier 2 or tier 3 passes `handoff: false` (CLI:
   `--no-handoff`). Without it, the daemon treats a leader's own dispatch without
   `follow_up_of` as a handoff of that leader's run.

Hand the task over through one of two doors:

- From aicoworker, run `wd-bridge.py handoff --project <project> --task "<task>"`.
  Keep the `corr` it prints; `reply`, `redo` and `accept` carry it, and those are its
  follow-ups. `handoff` carries neither `follow_up_of` nor `steer`, so for tier 2
  aicoworker names the running leader in the new task's `Running nearby:` line and sends
  no steer.
- From any other session, call `waggledance_dispatch` (CLI: `waggledance dispatch
  --project <project> --leader --request-id <id>`, the task from `--task`, `--task-file`
  or stdin) with `{project, task, leader: true, request_id}`. For a follow-up, add
  `follow_up_of: <run_id>` (CLI: `--follow-up-of`); the daemon waits while that leader is
  mid-turn, sends to it once it is idle, and starts a new leader when the old one is gone or
  out of context. That new leader gets this task, the earlier run's id, its status and a
  short result, never the earlier task text or its permissions: write a follow-up that
  stands on its own. A steer note waits the same way, so it lands when the
  running leader's current turn ends. A leader at its context mark hands off with
  `follow_up_of: <its run_id>` and `handoff: true` (CLI: `--handoff`): the successor joins
  the same family and the old leader is archived once idle. Idle leaders close after
  `[paseo] leader_idle_minutes` (default 30).

Name a **preset label** only, never raw argv, an environment variable, a workspace, an
agent id, a provider or a working directory, for the leader or any other run; the daemon and the project's `.waggledance.toml` own
them. `waggledance_dispatch` returns `{run_id, warnings}`: keep the `run_id` and tell the
human at once. The queue, statuses and notices are in
`docs/knowledge/patterns/paseo-leader-dispatch.md`.

### The task text

The `task` has three parts, in this order.

- **Line 1 — the provenance line, verbatim format:**

  ```
  spec-drop <corr-id> from waggledance@<sha>
  ```

  `<corr-id>` is the request id minted in Routing. `<sha>` is waggledance's own HEAD short sha at send time (not the target's). This line
  lets the target repo record where the drop came from and lets a duplicate re-send be
  recognized as the same drop rather than a new one.

- **The spec body** — the request text itself, unmodified. Above it, state the goal and every
  limit with who set it, because no other field carries them, and mark any way of working you
  add as a suggestion. A follow-up gives the goal in one line and what changed, never the old
  order again.

- **The contract for the mode.** In relay mode, spell out file-and-stop so the lead
  cannot read it as an invitation to keep going:

  > Write this spec into this repo's own docs tree, in this repo's own spec-drop
  > format. Register it with `bee backlog pbi add --id <request-id> --status proposed`.
  > Report what you wrote and where. Then **stop** — do not triage it, do not lock a
  > CONTEXT.md, do not start routing or planning work from it, and do not merge
  > anything. Filing the spec and stopping *is* the task; the receiving repo's own
  > triage decides what happens to it next, on its own schedule.

  In execute mode, spell out the run to completion so the lead runs its own full chain
  rather than stopping at a filed spec:

  > Treat this spec as your own feature work in this repo. Run this repo's full
  > working chain end to end — explore, gate, plan, execute, scribe — starting in
  > this repo's own feature worktree from the outset. Prove each step the way this
  > repo's own proof rules require; a claim of "done" needs this repo's own fresh
  > command output beside it. Merge only through this repo's own `uat_stop`
  > configuration and this repo's own gate approvals — being dispatched from
  > elsewhere is never grounds to merge or self-approve a gate here. Report progress
  > as the chain moves, and report the finished result — or the blocker — when done.

### Tracking, and never merging

Check progress with `waggledance board`, `waggledance runs --project <project>` or
`waggledance await <run_id>` (poll one run, up to 60s per call; loop for a longer wait
rather than blocking on one call). In execute mode expect several checkpoints, and relay
the lead's progress reports as they arrive.

**Never merge, and never ask for a merge.** Merging to the target repo's main branch is
the human's gesture, made in that repo, on that repo's own terms. Never merge, and never approve that repo's gates, in either mode: the supervisor has no merge tool. Relaying a human's answer to an ask is not
approving a gate: the human gives the answer, the supervisor only carries it.

### Receiving a steer note

A message whose first line starts with `[waggledance steer]` is context, not work. The
daemon writes that line; nobody types it. Do not build what the note describes, do not
claim cells or open a feature for it, and do not reply with a plan. Keep it in mind for
the rest of your work: before you touch the area it names, check whether the other
leader's run has landed, and keep clear of the shared files it lists. Then end the turn.
A steer whose leader is already gone ends `lost` and opens no leader, so a closed family
is never woken up for a note.

## Refusals

These are the shapes an operator or a lead actually meets running this skill. Recognize
each one for what it is — most are not failures.

- **Project turned dispatch off.** Every managed project takes dispatched work by
  default. `waggledance_dispatch` refuses one whose `.waggledance.toml` says
  `orchestration = false` with:

  > project `<id>` has turned off orchestrator dispatch with `orchestration = false` in
  > `<root>/.waggledance.toml` — remove that line to allow it

  or one whose file exists but cannot be read or parsed with:

  > project `<id>` has a .waggledance.toml at `<root>/.waggledance.toml` that could not
  > be read, so dispatch is off: `<warning>`

  This is not a bug and not retryable from here — the project's owner turned it off, or
  must fix the file. Surface it to the human; do not edit that file yourself.

- **Preset label does not resolve.** A dispatch by `--preset` refuses, naming the label
  searched for and the project whose preset registry (global, then that project's own
  `.bee/config.json`) came up empty. Ask the human for a registered preset label; never
  substitute raw argv, an env var or a pane path.

- **A lead is already working that repo.** Not an error. On a `--preset` or pane dispatch
  (not a leader dispatch), a live agent already working the repo means: report it and wait
  rather than spawn a competing one. Leader dispatches run in parallel, and the three
  tiers in Routing decide between a follow-up, a new leader with a steer note, and a new
  leader.

- **Destination unresolved.** The dispatch call refuses with `destination unresolved`
  when the target project has no in-boundary pane to carry the run. The target repo's
  workspace needs a focused pane before a lead can open there. Do not route around it by
  picking a different project.

- **Paseo leader dispatch is unavailable.** Either no working Paseo CLI was found — the
  refusal names every candidate tried and how to install the CLI — or the host turned
  Paseo off with `enabled = false`. Surface it to the human; only the host's owner fixes
  it.

- **Duplicate PBI id (relay mode).** When the lead runs `bee backlog pbi add --id
  <request-id>`, a duplicate `--id` **refuses** rather than overwriting — `--id` is a
  migration-only override and first-add wins. **This means the drop already landed under
  that request id, not that anything failed.** On a re-send after a timeout this is the
  expected outcome: do not mint a new id and try again. Check `waggledance runs` and the
  target's backlog for the existing PBI instead. Execute mode's lead is not required to
  register a PBI at all — its own chain may create backlog and decision state as a normal
  part of shaping and planning, on its own repo's terms.

- **No task or run for corr.** `waggledance task <corr>` found no run whose request id is
  `<corr>` or starts with `<corr>:`. Check the corr against `waggledance board` or
  `waggledance runs` before sending again.

## Reporting

Tell the human, in one short summary: the request id, the `run_id`, and what the board
shows now. Report the asks that wait on them first, then the open requests.

**Relay mode:** once the lead reports back, add where it wrote the spec and the PBI id it
registered (the same as the request id). Then stop. The target repo's own triage takes it
from there.

**Execute mode:** relay the lead's own checkpoints as they arrive, and its finished result
(or blocker) when the chain ends. Then stop. The target repo's own gates and merge decide
what happens next.

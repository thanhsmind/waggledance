# worktree-sweep — CONTEXT

## Request

Owner (anh Thành), 2026-12-09: package the worktree-cleanup safety rules as a
skill inside Waggledance. Create or reuse one command Dot can fire at 02:00
Vietnam time every day. Waggledance only selects the projects active in the last
48 hours, dispatches and records the result; each owning project leader runs the
skill in its own repo. Waggledance never runs cleanup itself. Version one is a
DRY RUN that only lists: no worktree or branch removal, no teardown, no schedule
installed on the leader side. Deliver the exact command and MCP contract,
per-day per-project idempotency, one verified loop from dispatch to a project
report, and output enough for Dot to keep the schedule. No deploy. Do not open a
duplicate feature.

## What exists (read 2026-12-09)

- `crates/waggledance/src/worktree_sweep.rs` and
  `crates/waggledance-core/src/worktree_sweep.rs`: a daemon timer, on by default
  (`[worktree_sweep] enabled = true, interval_hours = 6, older_than_days = 2`),
  that runs `bee worktree prune` for real in every registered bee project. The
  live config has no `[worktree_sweep]` table, so the timer is on.
- `bee worktree prune` removes with `git worktree remove --force` and
  `git branch -d`. A synthetic fixture showed it marks removable a worktree that
  holds ignored data (`.env`, `data/*.db`), a locked worktree, and a branch merged
  only into an unpushed local main.
- `waggledance upkeep daily`: 24 h window, current branch of the main checkout
  only, dispatches `knowledge` and `verify` kinds through `dispatch_kind`.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/work/worktree-auto-sweep/worktree-sweep.md | active | the daemon prune timer this feature retires |
| docs/knowledge/areas/supervisor-daemon.md | unverified | MCP tool list and agent verbs the new tool joins |
| docs/knowledge/patterns/wd-direct-leader.md | pattern | leader dispatch by request id and how a run's result comes back |
| docs/knowledge/patterns/prove-the-whole-path.md | pattern | the live loop proof from dispatch to report |
| docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md | pattern | the live proof must run the freshly built binary |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/upkeep.rs` | `dispatch_kind` idempotency, daily window, change probe, opt-out |
| `crates/waggledance/src/intake.rs` | `Dispatcher` / `McpDispatcher` leader dispatch |
| `crates/waggledance/src/worktree_sweep.rs` | the daemon timer being retired |
| `crates/waggledance-core/src/worktree_sweep.rs` | the prune call being retired |
| `crates/waggledance/src/agent_cli.rs` | `upkeep` verb wiring and JSON print |
| `crates/waggledance/src/mcp.rs` | tool registry and pinned tool list test |

## Decisions

- **D1 Replace, do not add.** The daemon worktree-sweep timer is retired: the
  daemon no longer runs `bee worktree prune` or any other cleanup. The
  `[worktree_sweep]` table stays parseable; `enabled` and `interval_hours` are
  dropped and ignored if present. The table now holds `since_hours` (default 48)
  and `older_than_days` (default 30, passed to the leader as the idle signal).
- **D2 Command.** `waggledance upkeep sweep` under the existing `upkeep` agent
  verb (no new top-level verb):
  `waggledance upkeep sweep [--dry-run] [--since-hours N] [--project ID]... [--day YYYY-MM-DD]`
  and `waggledance upkeep sweep --report [--day YYYY-MM-DD] [--project ID]...`.
  `--dry-run` selects and prints, dispatches nothing and writes nothing.
  `--report` reads the recorded rows and dispatches nothing.
- **D3 MCP.** One tool, `waggledance_upkeep_sweep`, arguments
  `{dry_run?, since_hours?, projects?, day?, report?}`, returning the same JSON
  as the CLI.
- **D4 Day and idempotency.** `day` defaults to today in
  `[upkeep] daily_utc_offset` (UTC when unset). Dispatch reuses `dispatch_kind`
  with kind `worktree-sweep` and window `<day>`, so the request id is
  `upkeep-<project>-worktree-sweep-<day>`. A second call the same day returns
  `same-window`; a call while the last run is open returns `running`; the
  `(project_id, request_id)` unique index in `runs` is the backstop.
- **D5 Selection.** A registered project is selected when it is a git main
  checkout with at least one linked worktree and, inside `since_hours`, either a
  commit on any ref (`git log --all`, upkeep-only paths excluded) or a status
  entry touched in the main checkout or any linked worktree. Outcomes per
  project: `selected`, `inactive`, `no-worktrees`, `not-git`, `opted-out`,
  `skipped` (git error).
- **D6 The skill is the task.** The rules live in
  `docs/worktree-sweep-skill.md`, embedded with `include_str!` and sent inline in
  the dispatched task with a header naming project, day, since, request id and
  `older_than_days`. Nothing is installed in the leader's repo.
- **D7 Report.** The leader ends its run with one fenced `json` block in the
  shape the skill defines. `--report` returns, per project, the request id, run
  id, run status and the parsed block from the run's final transcript (`null`
  plus a note when absent or unparsable).
- **D8 Dry run only.** The skill forbids every mutating step: no prune without
  `--dry-run`, no `git worktree remove|prune|lock|unlock`, no branch deletion, no
  reset, no checkout, no teardown or hooks, no file written in the repo. The
  command has no apply mode.

## Out of scope

Apply mode, scheduling (Dot owns 02:00), deploying the binary, changing bee's
prune primitive (its gaps go to the beehive leader), Facebook Reels.

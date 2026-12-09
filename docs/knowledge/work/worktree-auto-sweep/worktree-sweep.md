---
type: bee.area
title: worktree-sweep — a daily dry-run sweep each project leader runs, replacing the daemon prune timer
description: "Waggledance no longer deletes worktrees. `waggledance upkeep sweep` selects the projects active in the last 48 hours and hands each leader the dry-run worktree-sweep skill once per project per day; the leader reports, nothing is removed. Replaces the daemon prune timer."
timestamp: 2026-12-09
bee:
  id: worktree-auto-sweep
  lifecycle: active
  areas: [daemon]
  sources: [docs/history/worktree-sweep/CONTEXT.md, docs/history/worktree-auto-sweep/plan.md]
  anchors: [crates/waggledance-core/src/worktree_sweep.rs, crates/waggledance/src/worktree_sweep.rs, crates/waggledance/src/upkeep.rs, crates/waggledance/src/cli.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/main.rs, crates/waggledance-core/src/config.rs]
---

# worktree-sweep — a daily dry-run sweep each project leader runs

Read when: you are changing what the daemon does about stale worktrees, or
debugging why `waggledance upkeep sweep` selected, skipped or re-dispatched a
project.

## Why the daemon timer is gone

The earlier design ran `bee worktree prune` from a daemon timer in every
registered bee project. A fixture showed prune marks removable a worktree
holding ignored data (`.env`, `data/*.db`), a locked worktree, and a branch
merged only into an unpushed local main, and the timer was on by default.
Waggledance now selects and dispatches only; the owning leader runs the skill
in its own repo, dry run only, and no code path in the binary invokes prune.
Apply mode and scheduling (Dot fires the command at 02:00) are out of scope.

## Contract

- CLI `waggledance upkeep sweep` and MCP `waggledance_upkeep_sweep` share one
  entry, `worktree_sweep::run`; both flags and arguments are listed by
  `waggledance schema upkeep` and the tool schema.
- `--report` reads recorded rows and dispatches nothing; it conflicts with
  `--dry-run` and `--since-hours`.
- Dispatch reuses `upkeep::dispatch_kind` with kind `worktree-sweep` and
  window `<day>`, so the request id is
  `upkeep-<project>-worktree-sweep-<day>`: a repeat the same day is
  `same-window`, an open run is `running`. `day` is YYYY-MM-DD in
  `[upkeep] daily_utc_offset`.
- The task is a header plus `docs/worktree-sweep-skill.md` embedded with
  `include_str!`; nothing is installed in the project.

## Selection

A project is selected when it is a git main checkout with at least one linked
worktree and, inside the window, either a commit on any ref (`git log --all`)
or a `git status` entry touched in the main checkout or a linked worktree.
Upkeep-owned paths never count (`core::is_upkeep_path`, shared with the daily
upkeep probe). Other outcomes: `inactive`, `no-worktrees`, `not-git` (also a
registered linked worktree), `opted-out`, `skipped` on a git error,
`unknown-project` for an id that is not registered.

## Report

The leader ends with one fenced `json` block with `"skill":"worktree-sweep"`.
`--report` returns the last such block of the run's final transcript, or null
with `no-report-yet` / `unparsable-report`. A leader that never produced the
block is indistinguishable from one still running: read the run status beside
the note.

## Configuration

`[worktree_sweep]` in `~/.waggledance/config.toml` holds `since_hours`
(default 48) and `older_than_days` (default 30, handed to the leader as the
idle signal). Old `enabled` and `interval_hours` keys still load and are
ignored: the table has no `deny_unknown_fields`.

## Pointers

- `crates/waggledance-core/src/worktree_sweep.rs`: `activity` selection and
  the git helpers shared with upkeep.
- `crates/waggledance/src/worktree_sweep.rs`: `sweep_pass`, `sweep_report`,
  the task text.
- `crates/waggledance/src/upkeep.rs`: `dispatch_kind`, opt-out, offset.
- `crates/waggledance/src/mcp.rs`, `agent_cli.rs`, `cli.rs`: the tool and verb.
- `crates/waggledance-core/src/config.rs`: `WorktreeSweepConfig`.

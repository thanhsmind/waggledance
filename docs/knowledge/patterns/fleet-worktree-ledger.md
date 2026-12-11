---
type: bee.pattern
title: A worktree a lost leader left behind shows as unpromoted or orphaned on state, ask_state and the supervisor board
description: "Practice: waggledance reads the linked git worktrees of each registered project and gives every one a verdict — in_flight, orphaned, unpromoted or promoted — from git and the runs table alone. A leader that crashed or ran out of tokens leaves commits main lacks or uncommitted edits; the ledger names them on waggledance state, the ask_state one-project answer and the unpromoted list on the supervisor board. It never prunes, merges or deletes anything."
timestamp: 2026-12-11
bee:
  id: fleet-worktree-ledger
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance-core/src/worktree_ledger.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/board.rs]
  sources: [docs/history/fleet-run-hygiene/CONTEXT.md, docs/history/fleet-run-hygiene/plan.md]
  polarity: practice
  signature: a leader vanished and its wt branch still holds work main lacks
---

# A worktree a lost leader left behind shows as unpromoted or orphaned on state, ask_state and the supervisor board

Read when: a run ended `lost` or a leader ran out of tokens and you must know whether its `wt/<feature>` worktree holds work that never reached main, or whether a worktree is only residue.

Locked by fleet-run-hygiene D1-D3 and D8 (`docs/history/fleet-run-hygiene/CONTEXT.md`). The runs table already caps a vanished leader `lost` (see [paseo-leader-dispatch](paseo-leader-dispatch.md)); what no surface showed was the git worktree it left. No dispatch journal exists because the runs table is the journal.

## The verdicts

Each linked worktree of a project (the main checkout excluded) gets one verdict. The first rule that holds wins, in this order:

1. `in_flight` — a live owner holds it: a `working` run whose feature is the branch's `wt/<feature>` slug, or a live bee session recorded in the worktree's own `.bee/`.
2. `orphaned` — dirty and no live owner. Uncommitted work whose leader is gone.
3. `unpromoted` — clean, ahead of main, no live owner. Finished-looking work main lacks.
4. `promoted` — clean and the branch tip is an ancestor of main's HEAD. The work is proven on main; the worktree is residue.

Order matters: a live owner beats dirty and ahead, and dirty beats ahead. When the newest run of the feature ended `lost`, an `unpromoted` or `orphaned` row says so in its reason. Nothing is inferred from why the leader stopped, only from git and the runs table, so a crash and a token cutoff read the same.

The owner is the one fact git cannot give. The probe gathers git facts (`probe`), the caller supplies the owner lookup from the runs table and the bee session read, and `classify` is a pure function of the facts. Find the fact and row shapes in `worktree_ledger.rs`; do not copy them here.

## Where it shows

- `waggledance state`: per-project counts of non-promoted verdicts.
- `waggledance state <project>` and MCP `waggledance_ask_state` for one project: the `worktrees` rows, or `worktrees_error` when git fails for that project. One project's git failure never fails the whole answer.
- `waggledance board` on a supervisor session: an `unpromoted` list across the fleet (verdicts `unpromoted` and `orphaned`), each row with the dispatch line that hands it to that project's leader. A leader's board omits the list. See [supervisor-board](supervisor-board.md).

The board keeps its 3 s hook budget: the fleet probe stops at its own deadline, a constant in `board.rs`, and the board reports `unpromoted_truncated` instead of failing. Treat a truncated list as incomplete, not as clean.

## What it never does

It never mutates a worktree: no prune, no merge, no branch delete, no `git worktree remove`. The worktree belongs to its project's leader. `promoted` is reported as prunable and left alone; a proven-finished tree is still the leader's to remove. Automatic cleanup is out of scope, and a rule that tidies on the supervisor's own authority is the option this practice rejects.

## Known limits

- The facts are read at one moment; a leader that commits right after the probe flips the verdict on the next read.
- A worktree whose directory is gone, or that git marks prunable, is skipped, so it appears on no row.
- Dirty ignores untracked files, so an untracked-only tree reads as clean. Whether that hides real work is a guess to check against a live case.

## Related

[workload-tier](workload-tier.md) is the other fleet-run-hygiene dial: it limits how many leaders an upkeep pass starts, where this ledger only reports what leaders left behind.

## Pointers

- `crates/waggledance-core/src/worktree_ledger.rs` — `probe`, `classify`, `ledger`, `bee_session_live`, `feature_of`; its tests build real git repositories for each verdict.
- `crates/waggledance/src/mcp.rs` — the `ask_state` digest and rollup that attach `worktrees` and the counts; find them by `worktrees`.
- `crates/waggledance/src/agent_cli.rs` — the `state` summary that trims the rows.
- `crates/waggledance/src/board.rs` — `fleet_unpromoted` and the `unpromoted` list.

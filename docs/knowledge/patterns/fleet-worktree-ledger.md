---
type: bee.pattern
title: A worktree a lost leader left behind shows as unpromoted or orphaned on state, ask_state and the supervisor board
description: "Practice: waggledance reads the linked git worktrees of each registered project and gives every one a verdict — in_flight, unknown, orphaned, unpromoted or promoted — from git, the runs table, bee sessions and bee's cross-worktree holds. A leader that crashed or ran out of tokens leaves commits main lacks or uncommitted edits; the ledger names them on waggledance state, the ask_state one-project answer and the unpromoted list on the supervisor board. It never prunes, merges or deletes anything."
timestamp: 2027-01-02
bee:
  id: fleet-worktree-ledger
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance-core/src/worktree_ledger.rs, crates/waggledance-core/src/worktree_owner.rs, crates/waggledance/src/ownership.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/board.rs]
  sources: [docs/history/fleet-run-hygiene/CONTEXT.md, docs/history/fleet-run-hygiene/plan.md]
  polarity: practice
  signature: a leader vanished and its wt branch still holds work main lacks
---

# A worktree a lost leader left behind shows as unpromoted or orphaned on state, ask_state and the supervisor board

Read when: a run ended `lost` or a leader ran out of tokens and you must know whether its `wt/<feature>` worktree holds work that never reached main, or whether a worktree is only residue.

Locked by fleet-run-hygiene D1-D3 and D8 (`docs/history/fleet-run-hygiene/CONTEXT.md`). The runs table already caps a vanished leader `lost` (see [paseo-leader-dispatch](paseo-leader-dispatch.md)); what no surface showed was the git worktree it left. No dispatch journal exists because the runs table is the journal.

## The verdicts

Each linked worktree of a project (the main checkout excluded) gets one verdict. The first rule that holds wins, in this order:

1. `in_flight` — a live owner holds it: an open run on its feature, an open run whose leader session took bee holds here since the run started, a live bee session in the worktree or bound to it from main, or a live hold in `.bee/runtime/cross-worktree-holds.json` that matches this one worktree.
2. `unknown` — the owner is not certain: the holds file is unreadable, a hold matches several worktrees or has no readable expiry, a recent session record is broken, or an open run names no feature and its leader took no hold. The reason says which. Leave the worktree alone.
3. `orphaned` — dirty and no live owner. Uncommitted work whose leader is gone.
4. `unpromoted` — clean, ahead of main, no live owner. Finished-looking work main lacks.
5. `promoted` — clean and the branch tip is an ancestor of main's HEAD. The work is proven on main; the worktree is residue.

Leader runs store no feature, so a missing feature never proves a worktree ownerless. The link from run to hold is the bee session: the Paseo agent record of the leader carries the session id that each hold carries. When a hold is released or expires, nothing is removed: the next read decides again from runs, sessions and git.

The daily worktree-sweep run is read-only and is not counted as an owner, or it would make every worktree `unknown`.

Order matters: a live owner beats dirty and ahead, and dirty beats ahead. When the newest run of the feature ended `lost`, an `unpromoted` or `orphaned` row says so in its reason. Nothing is inferred from why the leader stopped, only from git and the runs table, so a crash and a token cutoff read the same.

The owner is the one fact git cannot give. The probe gathers git facts (`probe`), `worktree_owner.rs` resolves the owners for the whole list at once, and `classify` is a pure function of the facts. Find the fact and row shapes in `worktree_ledger.rs`; do not copy them here.

## Where it shows

- `waggledance state`: per-project counts of non-promoted verdicts.
- `waggledance state <project>` and MCP `waggledance_ask_state` for one project: the `worktrees` rows, or `worktrees_error` when git fails for that project. One project's git failure never fails the whole answer.
- `waggledance board` on a supervisor session: an `unpromoted` list across the fleet (verdicts `unpromoted` and `orphaned`), each row with the dispatch line that hands it to that project's leader. `in_flight` and uncertain worktrees go to `kept`, with the leader's state and no dispatch line. A leader's board omits both lists. See [supervisor-board](supervisor-board.md).

The board keeps its 3 s hook budget: the fleet probe stops at its own deadline, a constant in `board.rs`, and the board reports `unpromoted_truncated` instead of failing. Treat a truncated list as incomplete, not as clean.

- `waggledance upkeep sweep --report`: a `propose` is checked again when it is read and turned into `keep` when the worktree has an owner, an uncertain owner or new edits.

## What it never does

It never mutates a worktree: no prune, no merge, no branch delete, no `git worktree remove`. The worktree belongs to its project's leader. `promoted` is reported as prunable and left alone; a proven-finished tree is still the leader's to remove. Automatic cleanup is out of scope, and a rule that tidies on the supervisor's own authority is the option this practice rejects.

## Known limits

- The facts are read at one moment; a leader that commits right after the probe flips the verdict on the next read.
- A worktree whose directory is gone, or that git marks prunable, is skipped, so it appears on no row.
- Dirty ignores untracked files, so an untracked-only tree reads as clean. Whether that hides real work is a guess to check against a live case.

## Related

[workload-tier](workload-tier.md) is the other fleet-run-hygiene dial: it limits how many leaders an upkeep pass starts, where this ledger only reports what leaders left behind.

## Pointers

- `crates/waggledance-core/src/worktree_ledger.rs` — `probe`, `classify`, `ledger`, `feature_of`; its tests build real git repositories for each verdict.
- `crates/waggledance-core/src/worktree_owner.rs` — holds, owner resolution and the lane view.
- `crates/waggledance/src/ownership.rs` — open runs, leader sessions, and the replay of the 2027-01-02 16:48 case.
- `crates/waggledance/src/mcp.rs` — the `ask_state` digest and rollup that attach `worktrees` and the counts; find them by `worktrees`.
- `crates/waggledance/src/agent_cli.rs` — the `state` summary that trims the rows.
- `crates/waggledance/src/board.rs` — `fleet_unpromoted` and the `unpromoted` list.

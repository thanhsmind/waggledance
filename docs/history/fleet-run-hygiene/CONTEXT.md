# fleet-run-hygiene — CONTEXT

Spec drop sup-20261211-1b7b (2026-12-11). Owner request, verbatim: "Phân tách
ra cái gì liên quan tới waggledance thì yêu cầu waggledance improve, cái gì
liên quan tới bee thì nói bee làm". The owner had the reference repo talos
(evo-talos 0.22.0) studied; this is the waggledance share. The bee share went
to beehive as sup-20261211-678e.

Talos files read: `rules/crash-recovery.md` §14.2-14.4,
`rules/autonomous-loop.md` §15.2, `rules/workload-tier.md` §13,
`scripts/check-release-version.cjs`, `.claude-plugin/release-fingerprint.json`,
`hooks/lib/dispatch-promotion-state.cjs`.

## What already exists (so it is not rebuilt)

- A run whose leader vanished is already capped `lost`: the herdr reaper
  (`crates/waggledance/src/reaper.rs`, board-run-reaper) and the Paseo wait
  loop (`docs/knowledge/patterns/paseo-leader-dispatch.md`, "the leader is
  gone without a result"). Talos's journal + reconciliation exists because
  talos had no such status; waggledance's runs table already is the journal.
- What nothing covers: the git worktree a run's leader left behind. A `lost`
  run, or a leader that ran out of tokens, leaves `wt/<feature>` with
  commits main lacks or with uncommitted edits, and no surface shows it.
  That is where items 1 and 2 of the drop meet: one ledger answers both.

## Locked decisions

- D1. One read-only worktree ledger per project. For each linked git
  worktree of a registered project (`git worktree list --porcelain` at the
  project root, the main checkout itself excluded) waggledance gathers
  facts — path, branch, commits on the branch that the main checkout's HEAD
  lacks (`ahead`), whether the tree has uncommitted changes (`dirty`), the
  last commit time, and whether a live owner holds it — and a pure function
  turns the facts into one verdict:
  - `promoted`: ahead 0 and clean. The branch tip is an ancestor of main's
    HEAD, so the work is proven on main; the worktree is residue.
  - `in_flight`: a live owner holds it (a `working` run whose feature is the
    branch's `wt/<feature>` slug, or a live bee session recorded in the
    worktree's own `.bee/`).
  - `unpromoted`: ahead > 0, clean, no live owner. Finished-looking work
    that main lacks.
  - `orphaned`: dirty, no live owner. Uncommitted work whose leader is gone.
  A row also names the runs of that feature and, when the newest one ended
  `lost`, says so in its reason — the crash-reconciliation flag of item 1.
  Running out of tokens is treated exactly like a crash: nothing is
  inferred from why the leader stopped, only from git and the runs table.
- D2. Waggledance never mutates a worktree: no prune, no merge, no branch
  delete, no `git worktree remove`. The worktree belongs to its project's
  leader; the board only proves or flags. Talos's GC deletes journals only
  when proven finished; here the proven case (`promoted`) is reported as
  prunable and left alone.
- D3. Surfaces. `waggledance state` (summary) gains per-project counts of
  non-promoted verdicts; `waggledance state <project>` and the MCP
  `waggledance_ask_state` one-project answer gain the `worktrees` rows; the
  supervisor's `waggledance board` gains an `unpromoted` list (verdicts
  `unpromoted` and `orphaned` across the fleet), each row with the dispatch
  line that hands it to that project's leader. The board keeps its 3 s hook
  budget: the fleet probe stops at a deadline and reports `truncated`.
  A git failure in one project degrades that project to an `error` note,
  never the whole answer.
- D4. Release fingerprint. One algorithm, sha256 over sorted
  `(path, bytes)` pairs of the shipped surface: the workspace `Cargo.toml`
  and `Cargo.lock`, each crate's `Cargo.toml`, `build.rs` and `src/**`, and
  every file an `include_str!`/`include_bytes!` in those sources pulls from
  outside them (found by scanning, never a hand list). Path segments
  `tests` and `testdata` are excluded; docs are excluded unless included
  into the binary.
- D5. `release-fingerprint.json` at the repo root records
  `{version, shipped, files}`. A workspace dev tool (`cargo xtask
  release-check`, crate `xtask`, `publish = false`, never shipped) hashes
  the committed tree at HEAD (`git ls-tree`/`git cat-file`, not the working
  tree) and fails when the recorded version equals `Cargo.toml`'s but the
  hash differs, or when the versions disagree. `--update` records; it
  refuses to record a new hash under an already-recorded version.
  `release.yml` runs the check before it builds (an owner-first path:
  the merged gate waits for the owner). Because CI has never run in
  this fork (ci-has-never-run-in-this-fork), a workspace test also asserts
  the file's version equals the workspace version, so `bee test` catches a
  bump that forgot to re-record.
- D6. The binary carries its own fingerprint: a `build.rs` hashes the
  working-tree files with the same D4 function and `waggledance version`
  prints it beside the version, so two builds that both say 0.5.7 can be
  told apart — the lever the-binary-you-ran-is-not-the-one-you-built asks
  for. On a clean tree it equals the HEAD hash `release-check` computes.
- D7. Workload tier, waggledance's share only: how many automated leader
  dispatches the upkeep pass may start. Today one pass dispatches to every
  due project at once. Values:
  - `aggressive`: no cap; a project with a `working` run still gets its
    upkeep dispatch (today's behavior, the default, so nothing changes
    unless someone turns the dial).
  - `standard`: at most 3 upkeep dispatches per pass; a project with a
    `working` run is deferred to the next pass.
  - `conservative`: at most 1 per pass, same deferral.
  A deferred kind stays due and is reported as `deferred` with the tier in
  its reason. Source order for the fleet cap: env `WAGGLEDANCE_WORKLOAD_TIER`
  > global config `[fleet] workload_tier` > default. A project's
  `.waggledance.toml` `workload_tier` sets only that project's deferral
  rule. An unknown value is a config warning and falls back, never a
  failure. `waggledance state` shows the tier in effect.
- D8. What the tier never changes: an explicit dispatch by the owner, wd or
  a leader (`waggledance dispatch`, MCP `waggledance_dispatch`) is never
  capped or deferred; gates, holds, permission relays, the reaper and the
  Paseo wait loop are untouched. Bee's own worker parallelism is bee's
  share (sup-20261211-678e), not this feature's.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/supervisor-board.md | active pattern | the board's 3 s budget and registry.db-only read that D3 must keep |
| docs/knowledge/patterns/paseo-leader-dispatch.md | active pattern | runs already end `lost` when a leader is gone, so no journal is built |
| docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md | active pattern | the trap D6's source hash answers |
| docs/knowledge/patterns/ci-has-never-run-in-this-fork.md | active pattern | why D5 adds a workspace test beside release.yml |
| docs/knowledge/patterns/prove-the-whole-path.md | active pattern | the live proof owed at close |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/reaper.rs` | herdr runs capped `lost` |
| `crates/waggledance-core/src/worktree_sweep.rs` | existing git worktree probing style |
| `crates/waggledance/src/upkeep.rs` | the per-pass dispatch loop D7 caps |
| `crates/waggledance/src/mcp.rs` | ask_state digest and rollup D3 extends |
| `crates/waggledance/src/board.rs` | the supervisor board D3 extends |
| `crates/waggledance-core/src/project_settings.rs` | `.waggledance.toml` keys D7 adds to |

## Out of scope

- Any automatic cleanup of worktrees (D2).
- A dispatch journal file: the runs table is the journal.
- Queuing explicit dispatches behind a cap.

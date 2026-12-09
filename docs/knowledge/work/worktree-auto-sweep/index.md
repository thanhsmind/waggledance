<!--
GENERATED FILE — do not hand-edit.
Rendered by `bee knowledge index` from concept frontmatter inside docs/knowledge/ (okf-foundation D21).
Regenerate: `bee knowledge index`. Check freshness: `bee knowledge index --check`.
Deterministic: byte-identical for the same bundle contents — path-sorted entries, LF endings,
never a generation timestamp or any other wall-clock value.
-->

# work/worktree-auto-sweep/

## Concepts

- [worktree-sweep — a daily dry-run sweep each project leader runs, replacing the daemon prune timer](worktree-sweep.md) — Waggledance no longer deletes worktrees. `waggledance upkeep sweep` selects the projects active in the last 48 hours and hands each leader the dry-run worktree-sweep skill once per project per day; the leader reports, nothing is removed. Replaces the daemon prune timer.

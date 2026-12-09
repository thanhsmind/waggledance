# Knowledge upkeep 2026-12-09 — Context

**Feature slug:** knowledge-upkeep-2026-12-09
**Date:** 2026-12-09
**Shaping session:** complete
**Scope:** Quick
**Domain types:** ORGANIZE

## Feature Boundary

Correct five `docs/knowledge/` concepts that read-only source readers found drifted from their own sources; no file outside `docs/knowledge/` and this folder changes.

## Locked Decisions

| ID | Decision | Rationale (only if it changes implementation) |
|----|----------|-----------------------------------------------|
| D1 | Each correction is grounded only in the concept's own `bee.sources` and `bee.anchors`, as cited by the 2026-12-09 readers; a claim whose source cannot be read again is cut or marked unverified. | bee-knowledge-upkeep Revise rules |
| D2 | Concepts are revised in place, headline first; no correction is appended. | — |
| D3 | The owner-briefs tree/text conflict (internal briefs still carry an `Anh cần làm` paragraph) is reported to the owner, not decided here; the concept states the wd-self-triage D3 rule. | Product decision, not doc drift |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/supervisor-board.md | unverified | reported wrong by sb-8 |
| docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md | unverified | loaded 132 times, never used |
| docs/knowledge/patterns/a-private-index-commit-leaves-the-shared-one-lying.md | unverified | loaded 120 times, never used |
| docs/knowledge/patterns/assertions-that-pin-literal-adjacency.md | unverified | loaded 111 times, never used |
| docs/knowledge/patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md | unverified | loaded 5 times, never used |

### Code

| Path | Why |
|------|-----|
| crates/waggledance/src/board.rs | supervisor-board ask dedupe (line 250) |
| crates/waggledance-core/src/repository.rs | migration 14 drops the file store |

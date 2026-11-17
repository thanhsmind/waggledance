---
type: bee.area
title: Owner briefs for active features and owner-only work items
description: "One Vietnamese decision-ready brief per active feature and per owner-only PBI under docs/briefs/, read by the work.gogl.be mirror; the team triages every other proposal itself"
tags: [briefs, mirror]
timestamp: 2026-10-28
bee:
  id: owner-briefs-owner-briefs-for-every-open-work-item
  lifecycle: active
  areas: [owner-briefs]
---

## What it is

A brief lives at `docs/briefs/<id>.md`, one per active feature workflow and
one per PBI that needs the owner. The agent-works mirror reads these files and
renders them as decision-ready tasks on work.gogl.be (wd-briefs D1).

A proposed PBI no longer gets an owner brief by default: the project's team
triages it — build, park or drop — and only an owner-only item (money,
publishing outside, an irreversible action) keeps a brief whose `Anh cần làm`
paragraph asks him (wd-self-triage D1–D3, see
[team-triages-its-own-backlog](../../patterns/team-triages-its-own-backlog.md)).

## Shape

- Flat frontmatter, four keys only: `title` (Vietnamese, ≤ 80 chars, the
  outcome), `audience` (`owner`|`internal`), `size` (`S`|`M`|`L`), `ask`
  (`build`|`park`|`drop`|`answer`|`test`) (wd-briefs D2).
- Six Vietnamese paragraphs with bold labels in fixed order — Là gì, Vì sao,
  Nguồn gốc, Chi phí và rủi ro, Anh cần làm, Chuẩn xong — 120–220
  whitespace-split words, no ids, paths, slugs or function names in the body;
  the mirror adds the technical footer (wd-briefs D3). Vietnamese syllables
  count as words, so a draft aimed at about 180 syllables lands in range.
- Content is assembled from the item's linked sources — request file, owning
  or deferring feature's CONTEXT and plan, decisions, cell records, the main
  commit log — never from the one-line `cos` alone (wd-briefs D4).

## Classification

Tooling, bee mechanics, build, lint and debt are `internal`; anything the
owner sees is `owner`. Merged-but-unclosed and built-awaiting-acceptance work
asks `test`; stale or superseded work asks `drop` with its reason; a proposed
item worth doing asks `build` or `park` with a recommendation; a blocking open
question asks `answer` (wd-briefs D5). Since wd-self-triage D3, `build`,
`park` and `drop` on a proposed PBI are the team's own outcomes, never an owner
ask, unless the item is owner-only. A PBI bound to an active feature keeps
its own brief (wd-briefs D6); a PBI whose id equals a feature slug shares that
feature's brief (wd-briefs D8); the brief-writing feature itself gets none
(wd-briefs D7).

## Keeping them true

A brief is a snapshot: when an item's state changes, its brief is rewritten,
and a merge flag or a one-line summary is never trusted over the commit log.
On the first pass the inventory's merge flag missed work landed directly on
main, and three lint briefs claimed green gates that clippy showed red; both
were caught only by checking the tree.

## Pointers

- `docs/briefs/` — the briefs.
- `docs/history/wd-briefs/CONTEXT.md` — the locked decisions D1–D8.
- `docs/history/wd-self-triage/CONTEXT.md` — D1–D3 narrow the owner default.
- `.bee/spikes/wd-briefs/check_briefs.py` (in the wd-briefs worktree) — the format checker.

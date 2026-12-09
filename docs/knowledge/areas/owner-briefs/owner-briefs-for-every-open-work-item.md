---
type: bee.area
title: Briefs for open work items — owner briefs only for owner-only decisions
description: "One Vietnamese brief per open item under docs/briefs/, read by the agent-works mirror; only an owner-only item (money, publishing outside, irreversible) is audience owner with an Anh cần làm ask, every other item is a team brief, audience internal"
tags: [briefs, mirror]
timestamp: 2026-10-28
bee:
  id: owner-briefs-owner-briefs-for-every-open-work-item
  lifecycle: active
  areas: [owner-briefs]
  sources: [docs/history/wd-briefs/CONTEXT.md, docs/history/wd-self-triage/CONTEXT.md, docs/knowledge/patterns/team-triages-its-own-backlog.md]
---

Read when: you write or rewrite a file under `docs/briefs/`, or decide whether an open item needs the owner.

## What it is

A brief lives at `docs/briefs/<id>.md`, one per open work item; the agent-works
mirror reads these files (wd-briefs D1). The project's team triages a proposed
PBI itself — build, park or drop — and never waits for the owner
(wd-self-triage D1). Only an owner-only item (money, publishing outside, an
irreversible action) gets an owner brief, `audience: owner`, whose `Anh cần làm`
paragraph asks him; every other open item carries a team brief, `audience:
internal`, or none once dropped or parked (wd-self-triage D2–D3, which supersede
the owner default of wd-briefs D1/D5; see
[team-triages-its-own-backlog](../../patterns/team-triages-its-own-backlog.md)).

## Shape

- Flat frontmatter, four keys only: `title` (Vietnamese, ≤ 80 chars, the
  outcome), `audience` (`owner`|`internal`), `size` (`S`|`M`|`L`), `ask`
  (`build`|`park`|`drop`|`answer`|`test`) (wd-briefs D2).
- Six Vietnamese paragraphs with bold labels in fixed order — Là gì, Vì sao,
  Nguồn gốc, Chi phí và rủi ro, Anh cần làm, Chuẩn xong — 120–220
  whitespace-split words, no ids, paths, slugs or function names in the body
  (wd-briefs D3). Nothing in this repo checks the word range. Vietnamese syllables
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

## Pointers

- `docs/briefs/` — the briefs.
- `docs/history/wd-briefs/CONTEXT.md` — the locked decisions D1–D8.
- `docs/history/wd-self-triage/CONTEXT.md` — D1–D3 narrow the owner default.

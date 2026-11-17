---
type: bee.pattern
title: "A project's team triages its own proposals; the owner gets only the decisions only he can make"
description: "Practice: a proposed PBI is triaged by its project's leader (with wd for work handed in through wd) under that project's rules — build, park or drop — and never queues for the owner. Only money, publishing outside, or an irreversible action goes to the owner, and then decision-ready: the question, the options, the recommendation."
timestamp: 2026-11-17
bee:
  id: team-triages-its-own-backlog
  lifecycle: active
  areas: [orchestration, owner-briefs]
  sources: [docs/history/wd-self-triage/CONTEXT.md, docs/history/wd-self-triage/triage.md, docs/history/wd-self-triage/board.md]
  polarity: practice
  signature: a proposal, a board task or a leader question that asks the owner to approve, park or drop
---

# A project's team triages its own proposals; the owner gets only the decisions only he can make

Locked by wd-self-triage D1–D5 (`docs/history/wd-self-triage/CONTEXT.md`). It
narrows the owner-default of wd-briefs D1/D5 (see
[owner briefs](../areas/owner-briefs/owner-briefs-for-every-open-work-item.md)).

## The situation

The owner works with each project's leader directly. Proposals that waited
for him became a queue nobody worked: on 2026-11-17 the Agent Works board held
86 Backlog tasks assigned to wd, each a project's proposed PBI asking him to
"Chọn duyệt để làm, hoãn, hoặc bỏ", many untouched for three weeks. The board
wakes no Backlog task, so a task that waits for the owner waits for ever.

## The practice

1. **The team triages.** A proposed PBI is triaged by its project's leader —
   with wd when the work came in through wd — under that project's own rules.
   Three outcomes, all the team's call:
   - **build** — the team schedules it (the PBI stays `proposed` in bee, whose
     status set has no `ready`; its board task leaves the owner's queue and goes
     to the project's agent);
   - **park** — `bee backlog pbi status --to parked`, with the reason;
   - **drop** — `--to declined` (stale, duplicate, superseded) or `--to done`
     (already fixed on main), with the reason or the commit.
2. **The owner gets only what only he can decide:** money, publishing
   something outside, or an action that cannot be undone. Everything else —
   priority, scope, design, debt, tooling — is the team's.
3. **An owner item arrives decision-ready:** the question, the options, and the
   team's recommendation, so he can answer in one reply. A leader asks its own
   project's advisor first (wd-direct-leader D7) and sends the owner only what
   the advisor cannot settle.
4. **Briefs follow the triage.** A PBI brief with an `Anh cần làm` paragraph is
   written only for an owner item; a triaged team item carries no owner brief.

## How to apply it

- New proposal or spec drop: the receiving leader triages it in the same turn
  it files it. Filing is not a reason to wait.
- A board task that asks the owner to approve, park or drop a non-owner item is
  a defect of this rule: triage it, then close it or move it to the project's
  agent with a comment naming the outcome.
- When unsure whether an item is owner-only, it is not — unless it spends
  money, publishes, or cannot be reversed.

## Pointers

- `docs/history/wd-self-triage/CONTEXT.md` — D1–D6.
- `docs/history/wd-self-triage/triage.md` — the 2026-11-17 triage of this repo's PBIs.
- `docs/history/wd-self-triage/board.md` — the board cleanup across four projects.
- `integrations/openclaw/waggledance-orchestrator/SKILL.md` — wd's question rule (D6).

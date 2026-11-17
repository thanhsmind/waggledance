# wd-self-triage — Context

**Feature slug:** wd-self-triage
**Date:** 2026-11-17
**Scope:** Docs lane plus backlog and board triage; no Rust code
**Spec:** spec drop sup-20261117-a7d2 from agent-works@8434585

## Owner's words

"kiểm tra xem trên board các task mà thuộc team của Wd nên tự handle không nên
chuyển cho human task, vì human đã làm trực tiếp với team bên dưới rồi, tôi
thấy nhiều task ở backlog nhưng không thấy handle" — and — "gửi các leader ghi
lại workflow các phần này sau cứ vậy làm không nên để human làm điểm nghẽn".

## What was found

- On 2026-11-17 the Agent Works board held 86 Backlog tasks assigned to wd:
  BEEHIVE 55, WAGGLE 26, ANPGOGLBE 4, ABLOG 1, each a copy of a project's
  proposed PBI (ext `wd:<project>:pbi:<id>`), many untouched since 28–30/10.
- Each copy carries the owner brief of `docs/briefs/<id>.md` (wd-briefs D1–D5),
  whose `Anh cần làm` paragraph asks the owner to approve, park or drop. The
  board neither wakes Backlog tasks nor sweeps `wd:` ext tasks, so they stand
  still for ever.
- The shipped wd skill (`integrations/openclaw/waggledance-orchestrator/SKILL.md`)
  tells wd to put every leader question to the owner and never answer one on
  his behalf.

## Feature Boundary

Change who triages a proposal, record that rule durably, and clear the 86
existing tasks. The board's own mirror code lives in agent-works and is not
changed here.

## Locked Decisions

| ID | Decision |
|----|----------|
| D1 | A project's proposed PBI is triaged by that project's leader (with wd for work handed in through wd) under the project's own rules: build (ready), park, or drop. It never waits for the owner's approval. |
| D2 | Only an owner-only decision goes to the owner: money, publishing outside, or an irreversible action. It reaches him decision-ready: the question, the options, the recommendation. |
| D3 | An owner brief's `Anh cần làm` paragraph is written only for a D2 item. Every other open item carries a team brief (`audience: internal`) or no brief once dropped or parked. Supersedes the owner-default of wd-briefs D1/D5 (decision b8624bab). |
| D4 | Cleanup of the 86 tasks: each project's leader triages its own items (dispatched through waggledance, request ids `sup-20261117-a7d2-<project>`); waggledance's leader triages WAGGLE itself. The board side is applied once, from the leaders' reports, by waggledance: dropped or parked → closed with a comment naming the reason; build → reassigned to that project's agent member; owner → kept for the owner with the decision-ready text. |
| D5 | The rule is recorded as a knowledge pattern in this repo and a `bee decisions log` entry; each other leader records it in its own repo. |
| D6 | wd's shipped skill text changes to match D1–D2 (wd answers within the team's scope through the leader's advisor; escalates only D2 items). That file is held by the live telegram-origin-delivery worktree; the edit waits for its merge rather than writing through the hold. |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md | unverified | Its owner-default for every open PBI is what D3 narrows |
| docs/knowledge/patterns/wd-direct-leader.md | pattern | wd's hand-off path and the leader's advisor rule (D7) that D1 relies on |

### Code

| Path | What it decides |
|------|-----------------|
| `integrations/openclaw/waggledance-orchestrator/SKILL.md` | wd's rule for leader questions and boards (D6) |
| `docs/briefs/` | The `Anh cần làm` text the board copies show the owner |

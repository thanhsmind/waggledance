# wd-self-triage — Plan

Lane: small. One slice, four cells, serial where they share records. Playbook: `skills/bee-planning/playbooks/feature.md`. Covers D1–D6; wst-4 carries D6.

| Cell | Outcome | Depends on |
|------|---------|------------|
| wst-1 | The workflow lives in `docs/knowledge/patterns/team-triages-its-own-backlog.md` and a decision; the owner-briefs concept points at it | — |
| wst-2 | Every proposed waggledance PBI is triaged; table in `triage.md` | wst-1 |
| wst-3 | The 86 board tasks are closed, reassigned or kept per D4; outcomes in `board.md` | wst-2 and the three leader reports |
| wst-4 | wd's shipped skill escalates only owner-only decisions | wst-1, and telegram-origin-delivery's merge (it holds SKILL.md) |

Throughput checkpoint:
- Blocking first steps: the gate; the three leader triage runs (dispatched before the gate, read-only toward the board).
- Independent workstreams: each project's leader triages its own backlog in parallel; wst-1 and wst-2 run here meanwhile.
- Shared mutable state: the board — one writer (wst-3), applied once from all reports.
- Smallest safe decomposition: one lead here; the triage judgement is decide-altitude and stays with the lead.

Deviation: the feature playbook delegates implementation to a worker. Here the work is the record of an owner settlement and triage judgement, both decide-altitude, so the lead writes them; an evidence gather runs delegated.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | The board holds 86 wd Backlog tasks across four projects | ran | `taskboard list --project <P> --status backlog --limit 200` | `BEEHIVE 55 / WAGGLE 26 / ANPGOGLBE 4 / ABLOG 1` |
| 2 | Each task is a copy of a proposed PBI keyed by its ext | ran | `taskboard list --project ABLOG --status backlog` | `"ext": "wd:a-blog:pbi:sup-20261104-576e"` |
| 3 | The owner-briefs concept makes every open PBI an owner decision | read | `docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md:16-20` | `owner can approve, park, drop, answer or test without opening anything else` |
| 4 | wd's skill sends every leader question to the owner | read | `integrations/openclaw/waggledance-orchestrator/SKILL.md:140` | `Never answer a leader's question on the user's behalf, and never pick an option for them` |
| 5 | SKILL.md is held by the live telegram-origin-delivery cell | ran | `bee reservations list` | `waggledance--wt--telegram-origin-delivery \| cell tod-2 \| integrations/openclaw/waggledance-orchestrator/SKILL.md` |
| 6 | The taskboard CLI can set status and assignee and comment | ran | `taskboard --help` | `taskboard update <task> [--status S] [--assignee A]` |

## Cells

- **wst-1** — record the workflow: knowledge pattern, owner-briefs concept, index, decision.
- **wst-2** — triage waggledance's own proposed PBIs; `triage.md`.
- **wst-3** — apply the triage on the board; `board.md`.
- **wst-4** — wd's skill escalates only owner-only decisions (after telegram-origin-delivery merges).
- **wst-6** — an independent test-role check of triage.md, board.md and the briefs against the live backlog and board (rev 2: merge requires a test-role dependent for lead-written cells).
- **wst-5** — every waggledance brief marked team-owned (rev 1: the agent-works mirror turns exactly `audience: owner` into an owner task; feature briefs still asked the owner to test).

```json
[
 {"id":"wst-1","feature":"wd-self-triage","title":"Record that each project's team triages its own proposals","lane":"small","role":"docs","depends_on":[],
  "files":["docs/knowledge/patterns/team-triages-its-own-backlog.md","docs/knowledge/areas/owner-briefs/owner-briefs-for-every-open-work-item.md","docs/knowledge/index.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Write D1-D3 and D5 of docs/history/wd-self-triage/CONTEXT.md as a knowledge pattern, point the owner-briefs concept at it (owner ask only for owner-only decisions), index it, and log the decision superseding the owner-default of b8624bab.",
  "verify":".bee/bin/bee knowledge check && .bee/bin/bee knowledge search --text \"team triages its own proposals owner-only\"",
  "read_first":["docs/history/wd-self-triage/CONTEXT.md"],
  "must_haves":{"truths":["the pattern names the three owner-only kinds and the decision-ready form","the owner-briefs concept no longer says every open PBI asks the owner"],"artifacts":[{"path":"docs/knowledge/patterns/team-triages-its-own-backlog.md","substantive":"the workflow"}],"key_links":[],"prohibitions":["No code comments"],"open_choices":[]}},
 {"id":"wst-2","feature":"wd-self-triage","title":"Triage waggledance's own proposed PBIs","lane":"small","role":"docs","depends_on":["wst-1"],
  "files":["docs/briefs","docs/history/wd-self-triage/triage.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"For every proposed PBI of this repo decide build (ready), park or drop from fresh evidence, flip its status through bee backlog pbi status, remove the briefs of dropped or parked items, mark kept team items audience internal, and write the table to docs/history/wd-self-triage/triage.md.",
  "verify":".bee/bin/bee backlog pbi list --json shows no proposed PBI that triage.md does not list as owner",
  "read_first":["docs/history/wd-self-triage/CONTEXT.md"],
  "must_haves":{"truths":["no waggledance PBI stays proposed waiting for the owner unless it is owner-only"],"artifacts":[{"path":"docs/history/wd-self-triage/triage.md","substantive":"one row per PBI with reason"}],"key_links":[],"prohibitions":[],"open_choices":[]}},
 {"id":"wst-3","feature":"wd-self-triage","title":"Clear the owner's board queue from the leaders' triage","lane":"small","role":"docs","depends_on":["wst-2"],
  "files":["docs/history/wd-self-triage/board.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Apply D4 on the Agent Works board with the taskboard CLI for every wd: Backlog task of BEEHIVE, WAGGLE, ANPGOGLBE and ABLOG, from the triage of each project's leader; record each task's outcome in docs/history/wd-self-triage/board.md.",
  "verify":"taskboard list --status backlog for the four projects returns only tasks board.md lists as kept for the owner",
  "read_first":["docs/history/wd-self-triage/CONTEXT.md"],
  "must_haves":{"truths":["every remaining owner task carries question, options and recommendation"],"artifacts":[{"path":"docs/history/wd-self-triage/board.md","substantive":"outcome per task"}],"key_links":[],"prohibitions":[],"open_choices":[]}},
 {"id":"wst-4","feature":"wd-self-triage","title":"Let wd settle team questions and escalate only owner-only ones","lane":"small","role":"docs","depends_on":["wst-1"],
  "files":["integrations/openclaw/waggledance-orchestrator/SKILL.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"After telegram-origin-delivery merges, change the wd skill's question and board rules to D1-D2: a leader question inside the team's scope is settled by the leader's advisor and wd; only owner-only decisions go to the owner, decision-ready.",
  "verify":"PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance setup",
  "read_first":["docs/history/wd-self-triage/CONTEXT.md","integrations/openclaw/waggledance-orchestrator/SKILL.md"],
  "must_haves":{"truths":["SKILL.md no longer tells wd to send every leader question to the owner"],"artifacts":[],"key_links":[],"prohibitions":["No code comments"],"open_choices":[]}},
 {"id": "wst-5", "feature": "wd-self-triage", "title": "Mark every waggledance brief as team-owned", "lane": "small", "role": "docs", "depends_on": ["wst-2"], "files": ["docs/briefs"], "affects_skills": [], "affects_specs": [], "action": "Set audience: internal on every docs/briefs file that says audience: owner, since none of them is money, outward publishing or irreversible (D2); the agent-works mirror makes an owner task from exactly that key. bee's uat gates are unchanged.", "verify": "rg -l '^audience: owner' docs/briefs", "read_first": ["docs/history/wd-self-triage/CONTEXT.md"], "must_haves": {"truths": ["no waggledance brief says audience: owner"], "artifacts": [], "key_links": [], "prohibitions": ["no gate approved"], "open_choices": []}},
 {"id": "wst-6", "feature": "wd-self-triage", "title": "Check the triage records against the live backlog, board and briefs", "lane": "small", "role": "test", "depends_on": ["wst-1", "wst-2", "wst-3", "wst-5"], "files": ["docs/history/wd-self-triage/check.md"], "affects_skills": [], "affects_specs": [], "action": "Independently check, read-only except check.md: (1) .bee/bin/bee knowledge check is OK and docs/knowledge/patterns/team-triages-its-own-backlog.md names money, publishing outside and irreversible actions plus the question/options/recommendation form; (2) every row of docs/history/wd-self-triage/triage.md matches the PBI's current status in .bee/bin/bee backlog pbi list --json (build=proposed, park=parked, drop=declined or done); (3) rg -l '^audience: owner' docs/briefs returns nothing; (4) taskboard get <key> for every row of docs/history/wd-self-triage/board.md matches its outcome (drop/park/done -> status done; build -> status not done; owner -> assignee is the owner), except WAGGLE-298 which triage.md later moved to drop (done). Write the result per check, with counts and any mismatch, to docs/history/wd-self-triage/check.md and commit it with the cell trailer.", "verify": "python3 .bee/tmp/triage/drift.py && .bee/bin/bee knowledge check", "read_first": ["docs/history/wd-self-triage/CONTEXT.md", "docs/history/wd-self-triage/triage.md", "docs/history/wd-self-triage/board.md"], "must_haves": {"truths": ["all four checks reported with counts"], "artifacts": [{"path": "docs/history/wd-self-triage/check.md", "substantive": "per-check result"}], "key_links": [], "prohibitions": ["no board write", "no PBI status change", "no code comments"], "open_choices": []}}
]
```

Proof: docs → `bee knowledge check`; triage → `bee backlog pbi list` against `triage.md`; board → `taskboard list` against `board.md`; skill → `cargo test -p waggledance setup`, then the full suite once before merge.

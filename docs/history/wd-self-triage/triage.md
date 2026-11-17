# wd-self-triage — waggledance's own proposals, triaged 2026-11-17

Rule: `docs/knowledge/patterns/team-triages-its-own-backlog.md`. Evidence: a
read-only gather over the backlog store and main's history (job
`job-1794891096294-1328738-1`), plus the lead's own checks named below.

Outcome key: **build** — stays `proposed`, the team schedules it, no owner
brief; **park** — `parked`; **drop** — `declined`, or `done` when already fixed.
No item is owner-only: none spends money, publishes outside, or is irreversible.

| PBI | Outcome | Reason |
|-----|---------|--------|
| p-7329a3c8 | drop (done) | 'database is locked' fixed by registry-db-lock, merge fc0bd6a |
| sup-20261102-d1e4 | drop (done) | Same lock as p-7329a3c8, fixed by fc0bd6a |
| p-c67e8eb5 | drop (done) | `commands.test` now runs cargo clippy and cargo test for this workspace (`bee config get --key commands.test`) |
| p-0f60abae | drop (declined) | Superseded by leader-per-task D1: each dispatch gets its own leader, runs of a project go in parallel |
| p-6fab30aa | drop (declined) | Duplicate of p-ebd4ce69 |
| p-950905ce | drop (declined) | Duplicate of p-ebd4ce69 |
| p-cd0eadfc | drop (declined) | bee's own CLI, owned by beehive; re-check showed the four-flag form works, only refusal wording left |
| board-run-reaper | build | Live: board-run panes stay open after done; its feature brief stays |
| p-179a0d12 | build | Live defect in the observer tick |
| p-19c4995c | build | Live defect in the observer escalation path |
| p-1f6d0ebf | build | Live: await still infers done from screen stability |
| p-2f69f60c | build | Live: `CLAUDE.md` still says the binary is at `target/fast/waggledance`; AGENTS.md was corrected |
| p-31d113c2 | build | Live: dispatched panes are not reclaimed |
| p-498dd298 | build | Live: doctor rewrites key order in the user's `~/.claude.json` |
| p-6cd25610 | build | Live: a pasted but unsubmitted task reads healthy |
| p-7a220d92 | build | Small follow-up of global-bee-config: validate after set/unset |
| p-87c083c8 | build | Live: stale blocked notices are not dropped |
| p-9212cae8 | build | Live: herding.agents spawn conditions not honoured; DONE WHEN unmet |
| p-ebd4ce69 | build | Live: clippy `-D warnings` red on main (needless_borrow, 2026-11-05) — a red base blocks every merge |
| p-f738af40 | build | Check first whether leader-run-truth (eb73ab6) closed it; drop as done if so |
| sup-20261105-a7d3 | build | Small, asked for: await summary-only mode |
| p-30ca3505 | park | Discovery-sized (a cockpit repository), no locked decisions |
| p-457e3db4 | park | Idea, no reported incident |
| p-6be4d51f | park | Paseo-only feature while Paseo removal is pending |
| p-75c7b411 | park | Paseo-only feature while Paseo removal is pending |
| p-a541ffc2 | park | Optional grouping manifest, no current need |
| p-da42b8f5 | park | Supervisor-seat digest; wd-direct-leader replaced the seat's path |
| p-e19137ac | park | Weekly reports need discovery |
| p-e5b770fe | park | Windows CI parse, no Windows user waiting |
| p-e62c967c | park | Desktop crate build proof, no desktop release planned |
| p-f1b14b9b | park | Observer dry-run idea |
| p-fee218b5 | park | bee work-record drift; belongs with bee's own work-record design |
| sup-20261112-94df | park | Evaluation of outside ideas, no decision pending on it |

Totals: 7 drop, 14 build, 12 park, 0 owner. `sup-20260830-9c4e` is in-flight
(mailbox-inbox) and was not re-triaged.

Owner briefs removed for every triaged PBI that had one (28 files); the
`board-run-reaper` brief stays because it is also the active feature's brief.

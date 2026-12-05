# wd schedule: wakes, routines and the look — Context

**Feature slug:** wd-schedule
**Date:** 2026-12-06
**Shaping session:** complete
**Scope:** Standard
**Domain types:** RUN | ORGANIZE

## Feature Boundary

The Pi Durable wd (`integrations/wd`) can be woken at a time it or the owner chooses: one-shot wakes, repeating routines (every a duration, or a cron expression) and a default `look` routine that checks on the team's open work a few times a day. Entries are set through wd's own tools and a `wd wake` / `wd routine` CLI, kept in `spool.db`, and run as ordinary spool rows. It ends there: no shell-command routines, no child agents, no memory, and no daemon change. This is the first of three features the owner asked for on 2026-12-06, in order: wd-schedule, wd-memory, wd-children, modeled on Pots (pi-durable-bot, MIT).

## Locked Decisions

| ID | Decision | Store id |
|----|----------|----------|
| D1 | wd keeps two kinds of entry: a wake fires once at a set time (absolute, or a duration from now); a routine repeats every `<duration>` or on a five-field cron expression in the host's local time zone. Routine names are unique; setting a taken name overwrites that routine. | 873af0e9 |
| D2 | Wakes and routines live in tables of `spool.db` and survive restarts. When one comes due wd inserts exactly one spool row, key `wake-<id>` or `routine-<name>-<due ms>`, so a restart or a repeated check never runs one due time twice. | 8900fb99 |
| D3 | A wake whose time passed while wd was stopped fires once at start. A routine time more than one minute past (wd stopped, host asleep) is skipped, not made up; the next time counts from now. | 614095c2 |
| D4 | Each entry names its conversation: `owner` (answer goes to Telegram) or `ops` (silent). A wake wd sets defaults to the conversation it was set from. A scheduled owner-conversation answer that is empty or exactly `[im lặng]` is recorded done and not sent. | 8eb85840 |
| D5 | On first start wd creates routine `look`: cron `0 8-20/3 * * *`, owner conversation, note asking wd to review open handoffs, waggledance runs and the board and speak only about what needs the owner. Once `look` is removed or changed, wd never adds it again. | 1a27e5a3 |
| D6 | Model tools `wake_set`, `wake_list`, `wake_cancel`, `routine_set`, `routine_list`, `routine_remove`; CLI verbs `wd wake`, `wd routine add|list|remove` writing the same tables while wd runs; `wd status` shows the schedule count and next due time. | ff0ff435 |
| D8 | Refinements from the plan-step hat wave: a schedule row's handoff origin follows its conversation (owner gives telegram, ops gives cron); the one-minute lateness skip also applies while wd runs; a routine time is skipped while its previous row is pending or running; schedule rows show no typing; an owner-set wake (CLI default ops) carries who set it and its local due time and is always said; an every routine's next time is the next point on its created_at grid; the silence mark compares the trimmed answer. | c32f0432 |
| D7 | Only note entries (wake wd with a text). Shell-command routines (Pots `--run`) are not built; child routines (Pots `--child`) belong to wd-children. | 0de59d74 |

### Agent's Discretion

- Cron parsing: a small local parser or a dependency, chosen at planning; Pots' `routines.ts` is MIT and may be copied with its licence header.
- Duration grammar follows Pots (`90s`, `30m`, `2h`, `1d`).
- How often wd checks for due entries (Pots: at the earliest due time, at most every 30 s).

## Terms

| Term | Meaning in this feature |
|------|-------------------------|
| wake | a one-shot schedule entry; fires once, then is done or cancelled |
| routine | a named, repeating schedule entry |
| due time | the instant an entry should fire; with the entry's id or name it forms the spool key |
| silence mark | the exact answer `[im lặng]` (or an empty answer) on a scheduled owner row, meaning "nothing to tell the owner" |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-pi-durable-runtime.md | unverified | spool exactly-once keys, owner/ops conversations, delivery rule, `wd status` read-only rule |
| docs/knowledge/patterns/wd-direct-leader.md | unverified | the daemon heartbeat already mails wd `progress` and `board`; look must not duplicate it |

### Code

| Path | What it decides |
|------|-----------------|
| `integrations/wd/src/spool.ts` | schema, `INSERT OR IGNORE`, `meta` table the new tables sit beside |
| `integrations/wd/src/app.ts` | drain loop, `settle`, `deliver` (where the silence mark is honored), startup |
| `integrations/wd/src/harness.ts` | extension registration for new tools, `originOf` (which conversation a tool runs in) |
| `integrations/wd/src/tools/index.ts` | tool shape, replay-safety conventions |
| `integrations/wd/src/agent.ts` | CLI verbs (`submit`, `status`) the new verbs follow |
| `integrations/wd/src/status.ts` | `wd status` output |
| `integrations/wd/src/prompt.ts` | prompt rules for scheduler wakes and the silence mark |

## Specific Ideas And References

- Pots `docs/schedule.md`, `src/gateway/timers.ts` (timers table, `LATE_MS` 60 s, `CHECK_MS` 30 s, startup settle), `src/gateway/routines.ts` (`nextAfter`, `routineProblem`, duration format) at commit cc2ed45, scratch clone `/tmp/pdb-XbsH/repo`.
- The earlier research (`docs/history/research/pots-into-wd.md`) marked children as "do not take"; the owner now asks for them explicitly as part of making wd a team manager, so wd-children is planned as the third feature.

## Existing Code Context

### Reusable Assets

- `Spool.insert` / unique key — the exactly-once door every due entry goes through.
- `Spool.meta` — a place for the "look was seeded" mark.
- `outage.ts` `localTime` — local time formatting already used in owner lines.

### Established Patterns

- Tools derive idempotency keys from the tool call id (`handoff`, board writes).
- CLI verbs print one JSON object and never open `pi.sqlite`.
- `test/docs.test.ts` keeps README and runbook names true to the code.

### Integration Points

- `startWd` in `app.ts` starts a scheduler loop beside `drainLoop` and `pollLoop`.
- `deliver` skips a silence-marked scheduled answer.

## Canonical References

- `integrations/wd/README.md` — the user-facing contract that must list the new verbs and tools.

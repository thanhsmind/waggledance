# wd children: read-only helpers in the background — Context

**Feature slug:** wd-children
**Date:** 2026-12-06
**Shaping session:** complete
**Scope:** Standard
**Domain types:** ORGANIZE | READ

## Feature Boundary

The Pi Durable wd (`integrations/wd`) starts children: background conversations on a brief wd writes, which read across projects, runs, the board and memory while wd stays free to answer the owner. A child reports back into wd's own conversation, never to Telegram, and wd decides what the owner hears. Routines can start a child at each time. The owner lists and stops children with `wd children`. It ends there: children have no write tools, no grandchildren, no daemon change. Third of the three features the owner asked for on 2026-12-06 (wd-schedule, wd-memory, wd-children), modeled on Pots (pi-durable-bot, MIT, `docs/helpers.md`, `docs/schedule.md` `--child`). The earlier research row 17 of `docs/history/research/pots-into-wd.md` said not to take children; the owner chose to build them, kept read-only so leaders stay wd's only doers.

## Locked Decisions

| ID | Decision | Store id |
|----|----------|----------|
| D1 | One `task` tool: start {brief}, list, result {id}, message {id, text}, stop {id}. A child is its own pi-durable conversation on wd's model with its own short prompt and only read tools (projects, state, runs, board_me, board_standard, board_inbox, board_list, board_get, board_subtasks, memory_read, memory_list, wake_list, routine_list) plus the memory section. No handoff, reply, redo, accept, permit, board writes, memory or schedule writes, no task tool. | bf49abc3 |
| D2 | A child's brief and each message are spool rows in the child's lane `child-<n>`, recovered across restarts like owner and ops rows. A `children` table in spool.db holds id, parent lane, brief, status (working, done, failed, stopped), started, ended, last answer. At most 5 work at once; a start beyond is refused with the reason. A child's answer never goes to Telegram. | 0dca99ea |
| D3 | When a child's run ends, one report row goes to the parent lane headed `[con <n> xong]` with the answer, unless the answer is exactly `[im lặng]`; a failed run reports `[con <n> lỗi: <reason>]` once. wd decides what the owner hears. | a1ed894b |
| D4 | Routines gain a child mode (`routine_set` child true, `wd routine add --child`): each time starts a child with the note as brief, parent lane the routine's conversation, no row in that conversation; skipped while its previous child works. The seeded look keeps note mode. | 64b283bc |
| D6 | Hat-wave refinements: report rows carry source `child`, which deliver skips when wd answers `[im lặng]` and which shows no typing; an empty child answer reports as `(trống)`; a stopped child gets no report; one failure report per child; one `startChild` writing only spool.db, the conversation created lazily in drain and mapped before resume; report written before the row finishes; host default extension `wd`; a cap-skipped routine child leaves one row; `--child` routines default to owner; `wd children stop` says the stop is queued. | 2a6fb8af |
| D5 | `wd children` lists children as JSON; `wd children stop <n>` queues a stop the running wd applies (abort the child conversation, mark stopped). Neither opens pi.sqlite. `wd status` shows how many work. | b5f963ea |

### Agent's Discretion

- Column names and the stop-queue shape in spool.db; the child prompt wording within D1-D3.
- How a child lane's conversation id is found again after a restart (the children table is the precedent of `ops_conversation` in meta).

## Terms

| Term | Meaning in this feature |
|------|-------------------------|
| child | a background pi-durable conversation wd started with `task` start or a child-mode routine |
| parent lane | the wd conversation (owner or ops) the child reports into |
| child lane | `child-<n>`, the spool lane carrying the child's brief and messages |
| report row | the spool row in the parent lane carrying a child's result or failure |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-pi-durable-runtime.md | unverified | spool lanes, request ids, schedule and memory sections, CLI read-only rule |

### Code

| Path | What it decides |
|------|-----------------|
| `integrations/wd/src/spool.ts` | the `Conversation` lane type and the row parse that maps unknown lanes to owner |
| `integrations/wd/src/harness.ts` | extension install, conversation creation, `laneOf`, `runningOf`, `originOf` |
| `integrations/wd/src/app.ts` | drain, settle, deliver, fireDue |
| `integrations/wd/src/tools/index.ts` | the tool list a child's read set is cut from |
| `integrations/wd/src/schedule.ts` | routine rows and their fields |
| `integrations/wd/src/agent.ts` | CLI verbs |
| `integrations/wd/src/status.ts` | `wd status` report |

## Specific Ideas And References

- Pots `docs/helpers.md` and `src/agent/children.ts` at cc2ed45 (scratch clone `/tmp/pdb-XbsH/repo`): children work in the background on a brief, a child that finds nothing ends quietly, a cap of working children, `pots children --stop`.
- pi-durable README: "By default every conversation selects every installed extension" and "an array selects exactly these, in order", so owner, ops and children each select their own extension.

## Existing Code Context

### Reusable Assets

- `Spool` rows, attempts and `requestId = key#attempt`; `answerText`; the `[im lặng]` skip in deliver.
- `ops_conversation` in spool meta as the precedent for finding a created conversation again.

### Established Patterns

- CLI verbs print JSON and never open pi.sqlite; `test/docs.test.ts` keeps README names true.
- Tools return refusals as tool errors naming the problem; replay-safe tools key on `api.callId`.

### Integration Points

- `openWdHarness` installs a child extension and creates child conversations on demand.
- `drain` submits child-lane rows; `settle` writes the report row; `fireDue` starts child-mode routines.

## Canonical References

- `integrations/wd/README.md` — must document the task tool, child routines and `wd children`.

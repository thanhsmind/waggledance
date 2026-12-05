# Delivery: wd schedule — wakes, routines and the look

Feature `wd-schedule`, branch `wt/wd-schedule`. Plan: `plan.md`; locked decisions: `CONTEXT.md` (D1-D8). Knowledge: `docs/knowledge/patterns/wd-pi-durable-runtime.md` (extended with a schedule section, no new concept).

## What shipped

wd can be woken at a time. A wake fires once; a routine repeats every a duration or on a five-field cron in the host's local time. Both live in `spool.db` and fire as ordinary spool rows exactly once per due time, across restarts. A default `look` routine (cron `0 8-20/3 * * *`, owner conversation) is seeded once and has wd check open handoffs, runs and the board, speaking only when the owner is needed; an empty or `[im lặng]` answer on a scheduled owner row is recorded done and not sent. wd sets entries through six tools; the owner sets them with `wd wake` and `wd routine add|list|remove`; `wd status` shows the count and next due time. The Rust daemon is unchanged.

| Cell | What | Decisions | Commit |
|---|---|---|---|
| wsch-1 | Cron parser, schedule store, due check on the drain tick, silence mark, no typing for schedule rows | D1-D5, D8 | `3af0d16` |
| wsch-2 | Parser, DST, store and firing tests under `integrations/wd/test/schedule/` | D1-D5, D8 | `af2ef70` |
| wsch-3 | Schedule tools, CLI verbs, status lines, prompt rules, README | D6, D8 | `1a4df03` |
| wsch-4 | Tool, CLI, status and whole-path tests under `integrations/wd/test/schedule-surfaces/` | D6, D8 | `d10aea1` |
| wsch-5 | Knowledge consolidation and this record | | this commit |

## Proofs

- Fresh in this cell: `npm --prefix integrations/wd test` ran 172 tests, 172 pass, 0 fail.
- Cell-reported: wsch-2 added 24 tests (exactly-once across a crash, lateness and busy skips, look seed, silence); wsch-4 added 13 (tools, CLI, status lines, handoff origin, owner `wake_set` to Telegram whole path). They run on a fake Telegram server and a faux model.
- Not proven: any run against the owner's real bot or a real model answering a scheduled row; a real DST change on the owner's host (DST is proven on fixed zones in tests).

## What the owner checks live

1. Restart the wd unit on this build. Run `wd routine list`: `look` should be there, owner conversation, with its next time.
2. Set a wake two minutes out (`wd wake`, or ask wd on Telegram), check `wd status` shows it as the next due time, then see it fire once at that time and not again after a wd restart.
3. Let `look` run once in its window: a Telegram line only when something needs the owner; otherwise nothing arrives and the spool row is done.
4. Remove `look`, restart wd, and confirm it does not come back.

## Accepted guesses

- A routine time more than 60 s late is skipped, never replayed, so a host that slept through a window loses that run by design (D3).
- A tool call cannot see its submission's source, so a handoff's origin is read from the running spool row of its lane; two schedule rows running in one lane at once would be ambiguous, which the single drain prevents today.

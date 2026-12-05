# wd-schedule plan check (hat wave, three seats)

Seats: hat-facts-gaps (job-1796513547…, report in the control root's `.bee/mailbox/`), hat-alternatives, hat-user-impact. All three read CONTEXT.md, plan.md and the anchored wd code.

## Accepted and applied (decision c32f0432, CONTEXT D8)

| Seat | Level | Finding | Applied as |
|---|---|---|---|
| user-impact | BLOCKER | a handoff from a scheduled owner row got origin cron, so the daemon (wake.rs:63) delivered its results silently | origin follows the row's conversation; wsch-3 (b), wsch-4 test |
| facts-gaps | BLOCKER | the one-minute lateness skip ran only at start, so a host that slept while wd ran fired a stale routine | skip inside the running check; wsch-1, wsch-2 probe |
| alternatives, facts-gaps | WARNING | a separate scheduler loop fires CLI-set wakes up to 30 s late | due check on the 250 ms drain tick |
| alternatives | WARNING | a new schedule_meta table beside the existing spool meta | look mark in Spool.meta |
| alternatives, facts-gaps | WARNING | wsch-3 must edit app.ts but did not declare it | app.ts in wsch-3 files |
| alternatives, facts-gaps | WARNING | routine rows pile up during a usage-limit hold | busy skip like Pots timers.ts:324-333 |
| user-impact, facts-gaps | WARNING | silent look still shows typing | no typing for schedule rows |
| user-impact | WARNING | an owner reminder could be answered with the silence mark | set_by and due time on the first line, prompt rule |
| user-impact | WARNING | CLI default owner lets any agent message the owner | CLI default ops |
| user-impact | WARNING | no whole-path proof | wsch-4 case wake_set to fake Telegram |
| facts-gaps | WARNING | every-routine reading unclear | grid reading, pinned by a wsch-2 case |
| alternatives | WARNING | DST via calendar fields is fragile | instant stepping, one pinned DST case |
| alternatives | WARNING | five hats marked required on a standard lane | hat-risks and hat-value not-applicable |

## Left for the owner

- `look` runs every day including weekends (D5 cron). Without memory (wd-memory, next feature) it may repeat the same stuck item across looks.

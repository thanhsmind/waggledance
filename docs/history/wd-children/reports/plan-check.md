# wd-children plan check (hat wave, three seats)

Seats: hat-facts-gaps, hat-alternatives, hat-user-impact. All three read CONTEXT.md, plan.md, the anchored wd code at 3cbf90d and the pi-durable README.

## Accepted and applied (decision 2a6fb8af, CONTEXT D6)

| Seat | Level | Finding | Applied as |
|---|---|---|---|
| all three | BLOCKER | a session-source report row in the owner lane always delivers, so wd could not stay quiet (app.ts:166) | report rows carry source child; deliver skip and no typing cover child; prompt rule |
| facts-gaps, alternatives, user-impact | BLOCKER/WARNING | a stop makes the aborted run settle as failed and post a lỗi row, flipping stopped to failed | settle does nothing for a stopped child; abort off the drain path; one failure row per child |
| facts-gaps, alternatives | WARNING | child conversations unmapped before harness.resume() read as owner | map working children before resume |
| alternatives | WARNING | a tool creating pi.sqlite conversations needs a late harness and leaves a crash window | one startChild writing only spool.db; conversation created lazily in drain |
| alternatives | WARNING | spool.finish before the report loses it on a crash | report and child status written first |
| facts-gaps | WARNING | finish rule contradicted "stays working while rows queue" | finish only when no other lane row is runnable |
| facts-gaps | WARNING | usage-limit hold path | a held row changes nothing |
| alternatives | WARNING | owner and ops each configuring [wd] | host default [wd], children [wd-child] |
| facts-gaps, user-impact | WARNING | a cap-refused routine child vanishes | one skip row until the next successful start |
| user-impact | WARNING | a --child routine from the shell lands in ops, unseen | --child defaults to owner |
| user-impact | WARNING | stop output and non-working children | prints queued, refuses non-working |
| user-impact | WARNING | raw child answers forwarded | prompt: short Vietnamese, no header |
| facts-gaps | WARNING | empty answer treated as quiet widened D3 | reports (trống) |
| facts-gaps | WARNING | usage line and old spool.db in status | named in wch-3 and tested in wch-4 |

## Left for the owner

- Whether look should switch to child mode (D4 keeps it in note mode).

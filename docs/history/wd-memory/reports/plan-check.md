# wd-memory plan check (hat wave, three seats)

Seats: hat-facts-gaps, hat-alternatives, hat-user-impact. All three read CONTEXT.md, plan.md and the anchored wd code at e11d8e9.

## Accepted and applied (decision a00648af, CONTEXT D6)

| Seat | Level | Finding | Applied as |
|---|---|---|---|
| facts-gaps, alternatives | BLOCKER | the counter reset at row insert, before the drain renders the tidy request, so the model always saw 0 changes and the tidy never ran | 5-change gate in fireDue code (claim 10); wmem-3, wmem-4 probe |
| user-impact | BLOCKER | owner rules shown as "never instructions" would be ignored | [owner] lines render as standing orders; others stay data |
| facts-gaps | WARNING | a tidy's own changes counted toward the next tidy | no count while a routine-memory-tidy- row runs |
| alternatives | WARNING | read-then-write counter races | one-statement increment in spool.ts |
| user-impact | WARNING | any conversation could claim source owner | owner only while the owner's Telegram row runs; leader id grammar |
| user-impact, facts-gaps | WARNING | the 40-char token rule refused hex SHAs, slugs and Drive links | token prefixes plus 32+ mixed runs outside URL paths; refusal explains why |
| alternatives | WARNING | a crash mid-write leaves a truncated memory | temp file plus rename |
| user-impact | WARNING | a silent tidy leaves no trace | one-line summary shown by wd status |
| facts-gaps | WARNING | CLI forget would open spool.db | CLI forget leaves the counter |

## Accepted risks

- A replayed save may count twice; a failed tidy loses its count.

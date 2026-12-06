# wd-look-child — plan

Lane small, one slice. The data shape does not change: `routines.child` already exists (wd-children D4), and only the seed's values change.

Throughput: blocking first steps n/a (no gate wave); independent workstreams n/a (one seed and its texts); shared mutable state n/a; the smallest decomposition is one implementer cell and then one tester cell, because the tester must share no context with the implementer.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | The look seed is one setRoutine call guarded by the look_seeded mark | read | integrations/wd/src/schedule.ts:284 | `if (spool.meta(LOOK_SEEDED) !== undefined) return;` / `this.setRoutine({ name: LOOK_NAME, cron: LOOK_CRON, note: LOOK_NOTE, conversation: "owner" }, now);` |
| 2 | A routine already carries a child flag | read | integrations/wd/src/schedule.ts:34 | `readonly child?: boolean;` |
| 3 | An existing test pins the seeded look to child false | read | integrations/wd/test/children-surfaces/cli.test.ts:148 | `test("the seeded look has child false", () => {` |
| 4 | A child report that is [im lặng] is not sent | read | integrations/wd/src/app.ts:173 | `if ((row.source === "schedule" \|\| row.source === "child") && [SILENCE, ""].includes(row.result.trim())) {` |
| 5 | The owner's host already holds a look row in note mode | ran | sqlite3 -readonly ~/.waggledance/wd/spool.db "SELECT name, cron, conversation, child FROM routines" | `look\|0 8-20/3 * * *\|owner\|0` |

## Cells

- **wlc-1 (code)**: in `integrations/wd/src/schedule.ts`, `seedLook` passes `child: true`, and `LOOK_NOTE` is rewritten as a child brief (D2). In the Schedule rules of `integrations/wd/src/prompt.ts`, the silence rule names only wd's own follow-ups, and the keep-look rule says that look runs as a child. Also update the look paragraph of `integrations/wd/README.md` and its sentence "The seeded `look` stays an ordinary routine", and the look sentence in `docs/knowledge/patterns/wd-pi-durable-runtime.md`. The existing test "the seeded look has child false" in `test/children-surfaces/cli.test.ts` flips to true.
- **wlc-2 (test)**: assert that the seeded look is a child routine in the owner conversation, and that a fired look starts a child and inserts no row in the owner conversation; mutation-check by reverting `child: true`.

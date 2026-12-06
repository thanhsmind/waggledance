# Delivery: wd children — read-only helpers in the background

Feature `wd-children`, branch `wt/wd-children`. Plan: `plan.md`; locked decisions: `CONTEXT.md` (D1-D6). Knowledge: `docs/knowledge/patterns/wd-pi-durable-runtime.md` (extended with a children section, no new concept).

## What shipped

wd starts children: background conversations on a brief wd writes, which read across projects, runs, the board and memory while wd stays free to answer the owner. A child has only read tools through its own extension, runs in its own spool lane, and reports back into wd's conversation as one row, never to Telegram, so wd decides what the owner hears. Routines can start a child at each time instead of adding a row. The owner lists and stops children with `wd children`, and `wd status` counts the working ones. At most five work at once. The Rust daemon is unchanged.

| Cell | What | Decisions | Commit |
|---|---|---|---|
| wch-1 | `task` tool, children store, child lanes and extension, report rows, cap | D1-D3, D6 | `6fb3234`; follow-ups `db541a2` (drop `board_subtasks`, fail a failed child's queued rows) and `9d6ff99` (hold queued rows in the spool while a row of the lane runs) |
| wch-2 | Store, tool and child lane tests with mutation checks | D1-D3, D6 | `bf1132b` |
| wch-3 | Child-mode routines, `wd children` verbs, status lines, README | D4-D6 | `5033210` |
| wch-4 | Routine, CLI and status surface tests | D4-D6 | `dbc0993` |
| wch-5 | Knowledge consolidation and this record | | this commit |

## Proofs

- Cell-reported: wch-2 added 11 store, tool and harness cases (the child request offers exactly the read tools, reports land once, a stop aborts the run, a restart resumes the child in its lane); wch-4 added 10 surface cases (child routine start, busy skip, quiet child, cap skip once, `wd children` list and stop beside a running wd, `wd status` line, `routine add --child`, `routine_set child`).
- Fresh in this cell: `.bee/bin/bee knowledge check` (output in the result file).
- Not proven: a real model choosing when to start a child, a real Telegram conversation, a child on the owner's host.

## What the owner checks live

1. Ask wd on Telegram for a status sweep of all projects. It should answer at once that it is looking, and the sweep result should arrive afterwards as a separate message, not as the first answer.
2. While it runs, `wd children` lists the child as `working`; afterwards it shows `done` with the answer cut short.
3. Start a long one and run `wd children stop <n>`: it prints `queued`, wd marks the child `stopped` on its next pass, and no report arrives.
4. Run `wd status`: the working children and waiting stops show.
5. Add a child routine with `wd routine add --child`, wait for its time, and confirm it leaves nothing in the conversation when it finds nothing.

## Accepted guesses and left to the owner

- Whether the seeded `look` routine should switch to child mode: D4 keeps it in note mode.
- A restart in the middle of an in-flight child run is proven only through a usage-limit hold; a killed process is not tested.

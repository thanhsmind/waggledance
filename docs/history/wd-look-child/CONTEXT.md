# wd-look-child — context

Owner ask, 2026-12-06: switch the seeded `look` routine to child mode (the open question wd-children D4 left).

## Locked decisions

| ID | Decision |
|---|---|
| D1 | The seeded `look` starts a child each time: `seedLook` writes `child: true`. Supersedes the wd-children D4 clause "the seeded look keeps note mode". |
| D2 | `LOOK_NOTE` becomes a child brief: it names the child's read tools (projects, state, runs, board) and asks the child to report only what needs the owner, naming where each finding is, or answer exactly `[im lặng]`. |
| D3 | Existing homes keep their `look` row: the `look_seeded` mark still means an owner edit sticks. The owner's host gets child mode through `wd routine add look --child` with the new cron and note. |

# wd-self-triage — independent check, 2026-11-17

Read-only check of the triage records against the live backlog, board and
briefs. No board call wrote, no PBI status changed. Each row and task was read
fresh by a script written for this check, not by `drift.py`. Re-run live after
the cell was reopened for its dependency record: the same counts, one change
on BEEHIVE-304 noted under check 4.

| # | Check | Result |
|---|-------|--------|
| 1 | `bee knowledge check` and the rule's pattern | OK |
| 2 | `triage.md` rows against `bee backlog pbi list --json` | 33 of 33 match |
| 3 | `rg -l '^audience: owner' docs/briefs` | 0 files |
| 4 | `board.md` rows against `taskboard get <key>` | 86 of 86 match |

## 1. Knowledge

`bee knowledge check` ends `36 concept(s) in 40 file(s), 0 OKF error(s), 0
profile error(s), 68 profile warning(s) — OK`, exit 0.
`docs/knowledge/patterns/team-triages-its-own-backlog.md` names money,
publishing something outside and an action that cannot be undone (rule 2), and
the question, the options and the recommendation (rule 3).

Two of the 68 warnings are on this pattern: `not_canonical` (frontmatter not
in the re-emitted form) and `missing_read_when` (no `Read when:` line). Neither
fails the check; both are left for the pattern's owner.

## 2. Backlog

33 rows: 13 build, 12 park, 8 drop, all matching. build = `proposed` 13/13, park = `parked` 12/12, drop (done) =
`done` 4/4, drop (declined) = `declined` 4/4. The worktree and the main
checkout return the same backlog list byte for byte.

## 3. Briefs

No file in `docs/briefs` (72 files, each with an `audience:` line) carries
`audience: owner`.

## 4. Board

86 rows read. Effective outcomes after moving WAGGLE-298 to drop: build 32,
drop 26, park 24, done 3, owner 1.

- drop, park, done (53): status `done` on every task.
- build (32): status not `done` and assignee is the member named in the row.
- owner (1): BEEHIVE-304 is assigned to the owner (`Thành`). It was `backlog`
  at the first run; at the re-run it is `done`, completed 2026-11-17 12:39:51
  +07:00 with no new comment. The check asks only that the owner holds it, so
  it still matches; who closed it and with what answer is not on the board.
- WAGGLE-298 (`wd:waggledance:pbi:p-ebd4ce69`): row says build, the board
  shows `done`, matching `triage.md`'s later drop (done) of p-ebd4ce69, which
  the backlog also shows as `done`.

Mismatches: none.

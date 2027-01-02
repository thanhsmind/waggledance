---
name: worktree-sweep
description: "A project leader runs this in its own main checkout to LIST worktree cleanup candidates: a dry run that only reports, and never removes, moves, locks, resets or writes anything."
---

# worktree-sweep

The header above this skill gives these inputs: project id, day, since (RFC3339), request
id and older_than_days, and the line `Keep these worktrees`. Use them as given. Run every step below yourself, in order, and
finish with the one report in step 7.

## 1. Scope

- Run in this repo's main checkout only. Compare `git rev-parse --git-dir` with
  `git rev-parse --git-common-dir`. When they differ, stop and report the blocker
  `not-main-checkout` with an empty worktree list.
- Everything is read-only. Prefix every `git status` with `GIT_OPTIONAL_LOCKS=0`. The one
  tolerated write is the unreachable tree object that `git merge-tree` stores.
- Produce one report at the end. Send no mail and no progress notes.

## 2. Forbidden

Never run or do any of these, for any reason, including to "fix" a failed read:

- `bee worktree prune` without `--dry-run`
- `git worktree remove`, `git worktree prune`, `git worktree move`, `git worktree lock`,
  `git worktree unlock`, `git worktree repair`
- `git branch -d`, `git branch -D`, `git branch -m`
- `git push`, `git fetch`, `git fetch --prune`, `git reset`, `git checkout`, `git switch`,
  `git stash`, `git clean`, `git gc`
- `rm`, `mv`, any write or `touch` inside the repo or inside any worktree
- teardown scripts, hooks and companion stop commands
- installing a schedule or a cron entry
- dispatching other agents
- killing or messaging any process or session

`git fetch` is not run: evidence uses the refs already present. A refusal by a guard ends
that check: keep the worktree with reason `evidence-missing:<what>`.

## 3. Default branch

1. Run `git symbolic-ref --quiet --short refs/remotes/origin/HEAD` and strip the leading
   `origin/`.
2. When that prints nothing, take the first of `main`, `master` that exists as a local
   branch (`git rev-parse --verify --quiet refs/heads/<name>`).
3. When neither exists, add the blocker `default-branch-unknown`, set `default_branch` to
   null and mark every worktree `keep` with reason `default-branch-unknown`.

Below, `<default>` is the local branch `refs/heads/<default>`.

## 4. Enumerate

Run `git worktree list --porcelain`. List every worktree it names, registered with bee or
not. Skip the first entry, the main checkout; it never appears in the report.

When `.bee/bin/bee` is executable, also run:

```sh
.bee/bin/bee worktree prune --dry-run --older-than-days <older_than_days> --json
```

Set the report field `bee_prune` to `ran`. When the command fails or prints nothing
parseable, set it to `failed` and carry on. When `.bee/bin/bee` is not executable, set it
to `absent`. Attach each worktree's bee verdict as evidence `bee_prune`: `dead` when bee
calls it dead, `kept` for any other verdict, `null` when bee did not name it. A bee `dead`
verdict is never enough on its own to propose.

## 5. Evidence per worktree

Gather all of this for each worktree `<wt>` with branch `<branch>`. Record the exact
command output you relied on. A command that fails or prints nothing parseable means keep
with reason `evidence-missing:<what>`; the only exceptions are named below. A worktree
whose path no longer exists is `evidence-missing:worktree-path`.

| Evidence | How |
|----------|-----|
| locked | a `locked` line in its porcelain block |
| prunable | a `prunable` line in its porcelain block |
| branch or detached | the `branch refs/heads/<branch>` line, or a `detached` line |
| tracked changes | `GIT_OPTIONAL_LOCKS=0 git -C <wt> status --porcelain --untracked-files=no`, count the lines |
| untracked | `git -C <wt> ls-files --others --exclude-standard`, count the lines |
| ignored | `git -C <wt> ls-files --others --ignored --exclude-standard --directory` |
| in-progress operation | `git -C <wt> rev-parse --git-dir` (relative to `<wt>`), then test for `rebase-merge`, `rebase-apply`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `BISECT_LOG` inside it |
| ahead and behind | `git rev-list --left-right --count <default>...<branch>`: left is behind, right is ahead |
| merged | `git merge-base --is-ancestor <branch> <default>`: exit 0 is merged |
| squash proof | `git merge-tree --write-tree <default> <branch>`: true only when it exits 0 and its first line equals `git rev-parse <default>^{tree}` |
| upstream | `git rev-parse --abbrev-ref <branch>@{upstream}`: no upstream configured gives null and is not a failure |
| unpushed | `git rev-list --count @{upstream}..<branch>` (run in `<wt>`): null when there is no upstream or its ref is gone |
| base pushed | `git rev-list --count origin/<default>..<default>` is 0; with no `origin/<default>` ref it is unknown |
| last commit age | `git log -1 --format=%ct <branch>` |
| newest file mtime | `fd --hidden --no-ignore --type f --exclude .git . <wt> -X stat -c %Y`, take the largest |

Split the ignored entries. An entry is regenerable only when it starts with one of these
top-level names: `target/`, `node_modules/`, `.venv/`, `venv/`, `dist/`, `build/`,
`__pycache__/`, `.pytest_cache/`, `.next/`, `.turbo/`, `.cache/`, `.claude/skills/`,
`.agents/skills/`, `.opencode/skills/`. Everything else is protected, including `.env*`,
any database, and any data or upload directory.

Bee store signals, per worktree:

- `.bee/HANDOFF.json` is present.
- `.bee/capture-queue.jsonl` exists and is non-empty (`test -s`).
- `(cd <wt> && <main checkout>/.bee/bin/bee status --json)` shows a gate approved while uat
  or review is not approved, or shows open cells. Skip this one when the main checkout has
  no executable `.bee/bin/bee`. When it runs and fails or its shape is unrecognised, that
  is `evidence-missing:bee-status`.

Live process: list every `/proc/<pid>/cwd` that resolves to `<wt>` or a path below it.

```sh
for p in /proc/[0-9]*; do d=$(readlink "$p/cwd" 2>/dev/null); case "$d" in "<wt>"|"<wt>"/*) echo "${p#/proc/} $d";; esac; done
```

Live agent or pane: run `waggledance state <project id>`. The worktree is live when the
output names its path or its branch. When that command fails, the evidence is missing:
`evidence-missing:waggledance-state`.

Owner: read the `worktrees` rows of that same answer. A verdict `in_flight` gives the keep
reason `live-owner` and `unknown` gives `owner-unknown`. A worktree the header line names
gets the same reason, also when its hold has ended since. Waggledance checks the owner
again when the report is read and turns a propose back into a keep.

Activity: convert `since` with `date -d "<since>" +%s`. A worktree has recent activity
when its last commit time or its newest file mtime is at or after that number. `idle_days`
is whole days from the later of the two to now.

## 6. Verdict

`propose` only when every one of these holds:

1. It is not the main checkout.
2. Its branch is not the default branch and is not named `main`, `master`, `develop` or
   `release/*`.
3. It is not locked.
4. It is on a named branch, not detached.
5. It has zero tracked changes.
6. It has zero untracked files.
7. It has zero protected ignored entries.
8. It has no bee store signal.
9. It has no in-progress operation.
10. It has no live process, no live agent or pane, and no `in_flight` or `unknown` owner.
11. It has no commit and no file change since `since`.
12. It is merged into the default branch, or the squash proof is true.
13. Base pushed is 0 and, when an upstream exists, unpushed is 0. An unknown base pushed
    means keep.

Otherwise the verdict is `keep`. List every reason that applies, not only the first.
`idle_days >= older_than_days` is a signal only: report it in `idle_days` and never let it
turn a keep into a propose.

Reason codes are fixed. Keep reasons: `main-checkout`, `default-branch`,
`protected-branch`, `locked`, `detached`, `dirty`, `untracked`, `protected-ignored`,
`bee-handoff`, `bee-capture-queue`, `bee-open-work`, `in-progress-op`, `live-process`,
`live-agent`, `live-owner`, `owner-unknown`, `recent-activity`, `unmerged`, `squash-unproven`, `base-unpushed`,
`branch-unpushed`, `evidence-missing:<what>`, `default-branch-unknown`.

Propose reasons: `merged` (an ancestor with commits of its own), `squash-merged` (not an
ancestor, squash proof true), `no-own-commits` (ahead is 0), and `idle` (added to a
propose only when `idle_days >= older_than_days`). A propose carries at least one of the
first three. A branch that is not an ancestor of the default gets `unmerged`; when its
squash proof is also not true it gets `squash-unproven` too.

## 7. Report

End the run with exactly one fenced `json` block and nothing after it. Use this shape.
`default_branch` is null when unknown. Use null for any evidence value you could not
read. `bee_prune` at the top is `ran`, `absent` or `failed`; inside a worktree it is
`dead`, `kept` or `null`. A project with no linked worktree reports an empty list.

```json
{"skill":"worktree-sweep","version":1,"mode":"dry-run","project":"<id>","day":"<day>","request_id":"<id>","default_branch":"<name or null>","bee_prune":"ran|absent|failed","worktrees":[{"path":"...","branch":"... or null","verdict":"keep|propose","reasons":["..."],"idle_days":0,"evidence":{"ahead":0,"behind":0,"merged":true,"squash_proof":false,"upstream":null,"unpushed":null,"dirty":0,"untracked":0,"protected_ignored":[],"regenerable_ignored":[],"locked":false,"bee_prune":"dead|kept|null"}}],"counts":{"total":0,"keep":0,"propose":0},"blockers":[]}
```

`counts.total` equals the number of worktrees listed; `keep` and `propose` add up to it.
`blockers` holds the blocker names from steps 1 and 3 and is empty otherwise. Do not mail
anything: the run's final message is the record.

## 8. Closing rule

This skill only lists. A later apply mode needs the owner's approval and is not part of
this skill.

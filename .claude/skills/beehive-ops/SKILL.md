---
name: beehive-ops
description: Run Beehive (bee) maintenance across waggledance's registered projects — upgrade bee in the whole fleet or in one project, or onboard bee into a new project — with preflight, dry run, owner-approved apply, post-verify and a four-part report. Use when wd or the owner asks to upgrade bee/Beehive (nâng bee, upgrade Beehive, fleet upgrade, nâng cả fleet, nâng một repo) or to install bee in a new repo (cài bee, onboard Beehive, thêm project mới). Not for changing bee itself (the beehive repo's own work) or for a repo's business code.
---

# beehive-ops — upgrade and onboard bee across projects

Three readers use this skill:

- **wd** never runs it. wd cannot load a skill: it reads its prompt and its
  memory. wd keeps the short card `wd-card.md` (beside this file) as memory
  `beehive-ops` and follows it to hand the work off.
- **The waggledance leader** is the operator for upgrades. It holds the
  `waggledance bee upgrade` CLI and the `waggledance_bee_upgrade` MCP tool.
- **The beehive leader** owns the bee source and the release. It verifies the
  target version and performs onboarding of a new repo.

## Pick the flow

| The ask | Flow | Who runs it |
|---|---|---|
| "nâng bee cho cả fleet", a new bee release to roll out | A — fleet upgrade | waggledance leader |
| "nâng bee cho repo X", one repo is behind or was skipped | B — one project | waggledance leader |
| "cài bee cho repo mới", a repo with no `.bee/onboarding.json` | C — onboard | beehive leader, after registration |
| a repo skipped or blocked by its own state (dirty files, doctor, claims) | hand off | that repo's owning leader, or the owner |
| a change to bee's behavior or a bee bug | not this skill | beehive leader through `handoff` |

The bulk upgrade never installs bee: a repo without bee is skipped as
`no bee`. Onboarding is always flow C.

## Inputs to have before starting

- The scope: `all registered`, or exact project ids. An id that is not
  registered refuses the whole run (`UnknownProjects`).
- Whether the repos use the Skillstation hub (pass the skillstation flag only
  when they do, as deployer-tools did in the v2.129.0 run).
- The owner's approval of the exact project ids before any apply.
- For onboarding: the repo's absolute path and the owner's yes to register it.

## Tools that exist — verify, never guess

Before each run, re-read the help; the installed binary can trail the repo.
On 2026-12-06 the installed `waggledance bee upgrade --help` had no
`--timeout` flag although the repo source has one, so a flag named here is
used only after the help shows it.

| Surface | Command | Writes |
|---|---|---|
| registry | `waggledance projects`, `waggledance list` | no |
| state | `waggledance state [<project>]`, `--fields`, `--limit` | no |
| upgrade dry run | `waggledance bee upgrade --json [--project <id>]… [--skillstation]` | no |
| upgrade apply | `waggledance bee upgrade --apply --json --project <id>… [--skillstation]` | commits in each repo |
| MCP twin | `waggledance_bee_upgrade {apply, projects, skillstation}`; apply needs a non-empty, owner-approved `projects` | same |
| register | `waggledance register <PATH> [--name <name>]` | registry only |
| onboard | `bee onboard --repo-root <path> --json`, then `--apply` (run from the bee source) | the target repo |
| hand off | `waggledance dispatch`, `waggledance await`, `waggledance runs`, `waggledance task` | starts a leader |

wd's own tools: `projects`, `state`, `runs`, `handoff`, `reply`, `redo`,
`accept`, `permit`, board, schedule, memory, `task` (read-only children). wd
has no upgrade tool, no shell and no file read. Everything else is a handoff.

## Discovery and scope

1. The registry is the scope: `waggledance projects` (46 projects on
   2026-12-06). `waggledance state` shows each one's feature, phase,
   `waiting_on_live`, cell counts and `leader_count`.
2. A repo outside the registry is invisible to every tool here. wd has no
   filesystem tool, and a leader's cross-project guard refuses a scan of
   another repo's tree. Do not scan home or project folders to find them. Ask
   the owner for the paths, have the owner approve registering each one, then
   treat it as registered. A scan the guard stopped is reported as
   "not finished", never as "no more repos".
3. The bee source is found automatically: the first registered project whose
   root holds `packages/bee/AGENTS.block.md` and an executable `.bee/bin/bee`.
   With none, the run refuses with `NoSource`.

## Preflight, per project

The core classifies each row in this order and stops at the first match. The
reason text is exact; source: `docs/knowledge/work/bee-bulk-upgrade/bulk-upgrade.md`.

| Reason | Meaning | Next step |
|---|---|---|
| `root missing` | registered path is gone | owner: unregister or fix the path |
| `no bee` | never onboarded | flow C if the owner wants bee there |
| `bee source` | the beehive repo itself | beehive leader upgrades it from its own release |
| `not a git repository` | git cannot open it | owner |
| `linked worktree; upgrades through its main checkout` | a worktree entry | upgrade the main checkout instead |
| `detached HEAD` | no branch to commit on | owning leader checks out a branch |
| `live bee session` | a session is running there | see the next section |
| `merge or rebase in progress` | apply only | owning leader finishes it |
| `uncommitted edits in files bee would write` | apply only; `files` lists them | owning leader or owner commits or discards — never this run |

The bulk run does not check these, so read `waggledance state <id>` too and
hold the repo when any is true: cells `doing` or `stuck`, `waiting_on_live`,
a leader running a feature. Uncommitted files inside bee's own managed paths
(`.claude/skills/bee-*`, `.agents/skills/bee-*`, `.opencode/skills/bee-*`,
`.pi/extensions/bee-guard*`, `.bee/onboarding.json`) do not block: the upgrade
overwrites and commits them.

## A live session: maintenance or real work

A session counts as live while its heartbeat is at most 30 minutes old and
it was not closed after its last heartbeat (`crates/waggledance-core/src/bee.rs`,
`SESSION_LIVE_MINUTES`). A released session that takes another prompt
heartbeats again and is live again, so the release is that session's last act.
The skip protects a running agent from having its skills and hooks rewritten
under it.

The v2.129.0 run tripped on its own guard: wd handed each of 29 projects to
its owning leader to upgrade, and each leader's own session made its repo read
`live bee session`, so the upgrade skipped the repos it was meant to fix. So:

- Do not open a leader in a repo just to upgrade it. Run the dry run from the
  waggledance leader first; open an owning leader only for a repo-local
  blocker.
- A session the maintenance itself opened is ours when its run is in
  `waggledance runs` for this task's corr and its brief is this maintenance.
  Finish its preflight, have it release its bee session
  (`bee state session release`), confirm with a fresh dry run that the row no
  longer reads `live bee session`, then apply.
- Any other live session is real work: a business feature, a user's worker,
  agent-works or waggledance itself mid-feature. Leave the repo `BLOCKED: live
  session`, name the feature from `waggledance state`, never release, archive
  or steer that session, and retry after it ends.

## Flow A — fleet upgrade

1. **Pin the target.** Ask the beehive leader (handoff) for the release to
   roll out and its proof: the tagged version, the source HEAD, that the
   shipping files diff empty against the tag, and that the bee binary matches
   the release. Do not take "latest" or a version from memory. The dry run
   echoes `target_version`, `source_head`, `source_branch`, `source_dirty`;
   if they disagree with the pinned release, or the source moved between dry
   run and apply, stop. `target_version` is null when no row reached the
   plan (every row skipped); then the pin comes from the beehive leader only.
2. **Dry run the whole registry:** `waggledance bee upgrade --json`. Save the
   report.
3. **Classify every row** into READY (`pending`, preflight clean),
   UP TO DATE, SKIPPED (reason) or BLOCKED (state check). Count them; the sum
   must equal the number of registered projects.
4. **Ask the owner** to approve the READY ids, listing each with its
   `from_version` → `to_version`. Nothing is applied without that list.
5. **Apply only the approved ids:**
   `waggledance bee upgrade --apply --json --project <id> …`. The run is
   serial; one failed row does not stop the rest.
6. **Post-verify.** A fresh dry run over the same ids must show
   `up_to_date`; every `upgraded` row has a `commit`. Ask each repo's owning
   leader to run `bee doctor` only when the row carried notices.
7. **Report** with the template below.

## Flow B — one project

Flow A with `--project <id>` at every step. When the row skips, report the
reason and hand the blocker to its owner; do not retry in a loop.

## Flow C — onboard a new project

1. Owner gives the path and approves registering it.
2. The waggledance leader registers it: `waggledance register <PATH> --name <name>`,
   and checks `waggledance projects`.
3. Hand to the beehive leader: dry run `bee onboard --repo-root <path> --json`
   from the bee source, show the owner the plan (runtime, hooks, CLAUDE.md
   import, skillstation, design packs), then `--apply` on approval. The
   beehive leader re-reads `bee onboard --help` first. If its guard refuses
   writing into the target repo, stop and report; the owner opens a session in
   that repo, which runs the same commands there.
4. Verify: `waggledance bee upgrade --json --project <id>` reads `up_to_date`
   with `from_version` set, and `waggledance state <id>` shows bee state.
5. Report.

## Blocked, skipped, partial

- `skipped` and BLOCKED rows stay as they are, named with their reason and
  next owner. Never commit, stash, discard or reset a user's files to turn a
  row green.
- `applied_not_committed`: bee wrote files but git add or commit failed. The
  repo is half-upgraded; report it as partial with `files` and `error` and
  hand it to the owning leader. It is never "done".
- `failed`: bee onboard or git failed, or timed out; report the error line.
- A guard refusal, a reservation or a hold conflict stops that repo. Report
  the refusal text and the command or permission that would unblock it.
- An expired or stale claim in a repo is that repo's own state: report it;
  do not sweep or reclaim from outside.
- A repo already upgraded but with `bee doctor` red (happinessatwork in the
  v2.129.0 run, doctor hooks blocked) is the owner's: report, do not touch.

## Owner-only actions

Apply to any repo; registering or unregistering a project; any push, deploy,
release or daemon restart (`waggledance restart`, `systemctl --user`);
discarding a user's changes; releasing or stopping a session that is not the
maintenance's own; changing a guard, an allowlist or `gate_bypass`. Ask
through wd, with the exact command and repos; wait for the answer.

## Evidence and report

Every claim in the report comes with fresh command output from this run. A
version, a count or a commit is copied from the JSON report, never typed from
memory.

```
Done: <upgraded n of N | onboarded <id>>, target <version> from <source_head>
Proof: <command> — <result>; per repo: <id> <from>→<to> <commit|outcome>
Left: SKIPPED <id>: <reason> → <owner>; BLOCKED <id>: <state> → <owner>;
      PARTIAL <id>: <error>; not checked: <what and why>
Where: <dry-run report path or run ids>, repos: <ids>
```

The leader mails it with `waggledance mail send --to wd --corr <corr>
--kind result` on stdin; wd turns it into the owner's four lines.

## Lessons from the v2.129.0 fleet run (2026-12-05/06)

From wd's task briefs t-66a136 and t-5b6f7a (local bee session records).
v2.129.0 is the run they came from, not a pinned target.

- The upgrade's own owning-leader sessions made 29 repos skip as live.
- 32 of 46 registered repos used bee; repos outside the registry could not be
  found by wd or by a guarded leader scan.
- Dirty repos stay BLOCKED; four repos were refused for uncommitted edits and
  waited on their owners.
- agent-works and waggledance were busy with live business work and were not
  upgraded.
- Pin the release before every apply: shipping files diff empty against the
  tag and the binary matches the release.
- Repos on the Skillstation hub need the skillstation flag.
- Expired and stale claims are not swept from outside.

---
type: bee.area
title: bee-bulk-upgrade — upgrading bee across registered projects
description: "One core call upgrades bee in every registered project that already uses bee: a dry run by default, and on apply it runs bee onboard with apply in each project and commits only the files bee wrote. Two surfaces call it: the waggledance bee upgrade command and the waggledance_bee_upgrade MCP tool. Every subprocess gets a per-call timeout: 120s, 900s with skillstation, and the CLI timeout flag overrides it."
timestamp: 2026-12-23
bee:
  id: bee-bulk-upgrade
  lifecycle: active
  areas: [bee-cockpit, cli, mcp-surface]
  sources: [docs/history/bee-bulk-upgrade/CONTEXT.md, docs/history/bee-bulk-upgrade/plan.md]
---

# bee-bulk-upgrade — upgrading bee across registered projects

Read when: changing or debugging waggledance bee upgrade, the waggledance_bee_upgrade MCP tool, or a bee onboard or git call that timed out during an upgrade.

Locked decisions: bee-bulk-upgrade D1-D10 (`docs/history/bee-bulk-upgrade/CONTEXT.md`),
and bdc40074 (bee-managed paths, `docs/history/bee-upgrade-managed-paths/plan.md`).

## What it does

`bee_upgrade::run` takes the registered projects and an `UpgradeOptions`
(`apply`, `only`, `skillstation`, `skillstation_workspace`, `timeout`). It finds the bee source, then walks the projects
in a plain serial loop and returns an `UpgradeReport`: the source root, its
short HEAD sha (`source_head`), branch (`source_branch`) and dirty flag
(`source_dirty`), the `target_version`, whether the run applied, and one
`ProjectUpgrade` row per project. The report also echoes `skillstation`. A row carries `branch`, `from_version` (read
from the project's `.bee/onboarding.json`), `to_version`, bee's `notices`,
`outside_repo`, `skipped_skills`, and an `outcome`.

`skipped_skills` copies bee's own `skills.skipped` rows (`skill`, `target`,
`reason`), on a dry run and on apply. It holds the skills bee leaves alone
because the project changed them, and also blocked aliases and an unreadable
hub, which has no `skill`. bee keeps a changed skill only while that skill
root has no version marker; with the marker present bee plans a `sync_skill`
over the change and does not say that the skill was changed.

Without `apply`, the run calls `bee onboard` in dry-run form only and writes
nothing. With `skillstation`, both the dry-run and the apply `bee onboard`
calls also pass `--skillstation`, which publishes bee's skillstation skills
into the hub. `only` narrows the run to named project ids. An id that is not
registered refuses the whole run with `UnknownProjects`.

## Skillstation workspace

Every `bee onboard` call gets `SKILLSTATION_WORKSPACE`, with or without
`skillstation`. `skillstation_workspace` takes the environment variable first,
then `[skillstation] workspace` in `~/.waggledance/config.toml` (a leading
`~/` is expanded). A blank value counts as not set. The report echoes the path
and its `source` (`environment` or `config`). With no value, or a path that is
not a readable folder, the report's `warnings` says so; the text output and
the MCP text print it. The run still goes on.

## Surfaces

Both surfaces call the same core function (D1). There is no web surface:
the home page's Bee tab, `/api/bee/upgrade` and its `server.rs`/`views.rs`
handlers were deleted with the rest of the web server in a1518d2, when the
daemon became headless.

### CLI command

`BeeAction::Upgrade`, run as waggledance bee upgrade, handled by
`cmd_bee_upgrade`. It builds the engine directly; it does not go through the
daemon.

- The apply flag runs the upgrade. Without it the command is a dry run.
- The project flag names one project id. Repeat it to name several.
- The skillstation flag passes `--skillstation` to every `bee onboard` call.
- The timeout flag takes whole seconds (`--timeout <SECS>`, an unsigned
  integer; a negative, fractional or out-of-range value is a parse error).
  See Timeout.
- The json flag prints the `UpgradeReport` unchanged. Without it,
  `render_upgrade_text` prints a table.

### MCP tool

`waggledance_bee_upgrade`, schema `bee_upgrade_schema`, handler
`handle_bee_upgrade`. Arguments:

- `apply`: boolean, default `false`. Any other type is refused.
- `projects`: an array of project id strings. Anything else is refused.
- `skillstation`: boolean, default `false`. Any other type is refused.

The tool takes no timeout argument; it always uses the skillstation-aware
default (see Timeout).

`apply` set to `true` with no `projects`, or an empty list, is refused with
`apply true needs a non-empty projects list the human has approved` (D9). The
structured result is the core report.

## Source discovery

`find_source` returns the first registered project whose root holds
`packages/bee/AGENTS.block.md` and an executable `.bee/bin/bee` (D5). The
`bee onboard` call runs that binary with the source root as its working
directory. With no match, the run refuses with `NoSource`, which names the
marker file.

## Skip rules

A row is classified in this order. The first match ends it, and the reason is
the exact string in the row's `outcome`.

| Reason | Decision | When checked |
|---|---|---|
| `root missing` | D10 | every run |
| `no bee` | D2 | every run |
| `bee source` | D10 | every run |
| `not a git repository` | none: git cannot open the root | every run |
| `linked worktree; upgrades through its main checkout` | D6 | every run |
| `detached HEAD` | D10 | every run |
| `live bee session` | D8 | every run |
| `merge or rebase in progress` | D3 | apply only |
| `uncommitted edits in files bee would write` | D4, D7, bdc40074 | apply only |

The `no bee` skip never calls `bee onboard`, so it never installs bee.

The overlap skip splits the uncommitted files that fall `under` a planned path
into two sets (bdc40074). `is_managed` marks a file as bee-managed when it is:

- a skill marker file, `.bee-skills-version.json` or `.bee-render.json`,
  directly under `.claude/skills`, `.agents/skills` or `.opencode/skills`
- a path starting with `.claude/skills/bee-`, `.agents/skills/bee-`,
  `.opencode/skills/bee-` or `.pi/extensions/bee-guard` (`MANAGED_PREFIXES`)
- the exact path `.bee/onboarding.json`

Any other overlapping file skips the project, and the row's `files` names only
those other files. Bee-managed overlaps alone never skip: bee overwrites them,
and they are committed with the upgrade.

## Path expansion

`expand_paths` turns the dry-run `plan` into repo-relative paths (D7). A
`sync_skill` or `remove_skill` item joins its `path` onto the `target_root` of
the `skills/targets` entry whose `kind` matches the item's `target`. Any other
item uses its `path` as given. `repo_relative` drops an item that falls outside
the repo, and the item is listed in `outside_repo` only. `under` matches a
dirty path to a planned path by equality or by a directory prefix, so a skill
folder covers every file inside it. The bee-managed prefixes of bdc40074 are
matched against these expanded paths, never against the raw plan items.

## Commit isolation

On apply, `dirty_paths` reads `git status` before and after `bee onboard` with
apply. The commit set is the paths newly dirty after apply, plus the
bee-managed overlap paths still dirty after apply, kept only where they fall
`under` a planned path or a path in the apply's own `applied` list (D3, D7,
bdc40074). A file bee reports only on apply that already had uncommitted edits
and is not bee-managed stays uncommitted, and a notice names it. An existing
uncommitted skill marker file joins the commit even when bee does not report
it, because an older upgrade could leave one behind already current. `Upgraded` lists that set. Those paths go to git on stdin, NUL-separated, through
`--pathspec-from-file=-` and `--pathspec-file-nul`, first for add and then for
commit. `--literal-pathspecs` is passed as a top-level git option, so a path
is never read as a glob. The commit message is `Upgrade bee to` plus the
version. The commit passes `--only` with its pathspecs, so work the user
already staged stays staged and out of the commit.

Every git call sets `GIT_OPTIONAL_LOCKS=0`, so a read-only call such as
status never refreshes and rewrites a project's `.git/index`; a dry run leaves
the index untouched.

## Outcomes

`Outcome` serializes with a `status` tag.

| `status` | Meaning |
|---|---|
| `up_to_date` | bee reports nothing to do, or apply left no planned file changed |
| `pending` | dry run only: `files` lists the expanded planned paths |
| `upgraded` | applied and committed: `commit` and `files` |
| `applied_not_committed` | bee wrote the files but add or commit failed: `files` and `error` (D10) |
| `skipped` | a skip rule matched: `reason` and `files` |
| `failed` | `bee onboard` or git failed, or bee returned an unexpected status: `error`, `writes`, `files` |

Apply succeeds only when bee exits 0, its own status is `applied`, and
`.bee/onboarding.json` records the target version afterwards. Anything else is
`failed`, `write_failed` included. An `applied` run that changed no file while
bee's `recheck` is not `up_to_date` is `failed` too. `writes` lists each
`path` and `error` bee could not write. `files` lists what bee did write in
that run; it is left uncommitted.

When any row is `failed` or `applied_not_committed` (`unfinished`), the CLI
prints the report, names the projects on stderr and exits 1. The MCP tool sets
`isError` and puts the files and reasons in its text. `skipped` rows do not
change the exit code.

## Timeout

The timeout is a per-subprocess deadline, never a per-project or per-run
budget. Every child process the run starts goes through `run_with_deadline`
with the same `timeout` from `UpgradeOptions`: the dry-run and apply
`bee onboard` calls, and every git call — the source's HEAD, branch and dirty
reads, the per-project worktree, branch and status reads, and the apply's
add and commit. A project therefore makes several calls, each with its own
full deadline, and the serial run has no overall cap.

`onboard_timeout(skillstation)` picks the default: 120 seconds, or 900
seconds when `skillstation` is set, because a skillstation onboard publishes
skills into the hub and ran past 120s (cfc41f5). `UpgradeOptions::default()`
uses the 120-second value.

| Surface | Timeout used |
|---|---|
| CLI, no timeout flag | `onboard_timeout(skillstation)`: 120s, or 900s with the skillstation flag |
| CLI, `--timeout N` | N seconds for every call, with or without the skillstation flag |
| MCP tool | `onboard_timeout(skillstation)`; no override argument |
| web | none — no web surface exists |

The CLI help says "Seconds each bee onboard call may run", but the value
bounds every git call too. `--timeout 0` sets a deadline that has already
passed, so any call still running at its first poll is killed. The deadline
is polled every 10ms; a call past it is killed, and the error reads
`bee onboard timed out after Ns` or `git timed out after Ns`. A timed-out
`bee onboard` fails only its own row and the run goes on to the next project;
a timed-out git read degrades the way that read's other failures do (for
example, a failed worktree probe skips the row as `not a git repository`).

## Pointers

- `crates/waggledance-core/src/bee_upgrade.rs` — the core: `onboard_timeout`, `run`,
  `find_source`, skip rules, `expand_paths`, commit isolation, outcomes.
- `crates/waggledance-core/src/process.rs` — `run_with_deadline`, shared with
  `git_diff`.
- `crates/waggledance/src/cli.rs` — `BeeAction::Upgrade`, `cmd_bee_upgrade`,
  `render_upgrade_text`.
- `crates/waggledance/src/mcp.rs` — `bee_upgrade_schema`,
  `handle_bee_upgrade`.

# Agent CLI

Agents use the waggledance CLI in place of, or next to, MCP. There are ten agent verbs:
`projects`, `state`, `dispatch`, `await`, `runs`, `task`, `intake`, `upkeep`, `schema` and
`search`. This feature drives the read verbs: `search` finds the verb for a job, `schema`
describes the verbs and flags as JSON, `state` rolls up bee state for each project, and
`runs` lists dispatched runs. Output is JSON on stdout, and `--fields`/`--limit`/`--full`
shape it. `projects` is driven in `registry`; `dispatch`, `await` and `task` in
`leader-mail-and-dispatch`.

## Sub-features

- `agentcli-search` — `search <words>` ranks verbs as `{"matches":[{"verb":…}]}`.
- `agentcli-schema` — `schema` prints every agent verb as `{"verbs":[{"name":…}]}`, and
  `schema <verb>` one verb's flags and help.
- `agentcli-intake` (not driven) — `intake run` pulls code work from anphabe; `intake
  list` prints ledger rows. It needs the anphabe upstream.
- `agentcli-upkeep` (not driven) — `upkeep run` asks each project's bee what upkeep is
  due and hands it to that project's leader; `upkeep daily [--dry-run]` makes one pass now
  for projects with a git change in the last 24 hours. Both need a project with bee and a
  live leader.
- `agentcli-state` — `state` prints one summary row per project, and `state <project>`
  prints one project's digest (without `sessions`, and only the last three
  `recent_decisions`).
- `agentcli-fields` — `--fields a,b` keeps only those keys on each row of a list, or on
  the top level of a single object, with or without `--full`.
- `agentcli-runs` — `runs` lists runs, and `runs show <id>` prints one run in full,
  wrapped as `{"runs":[{…}]}`.
- `agentcli-unknown` — a misspelt verb is a clap error: exit 2 with usage on stderr. A tool
  error (for example `schema <unknown>`, `no such verb: …`) exits 1.

## How to get to it (user POV)

- Run `waggledance search list projects`, `waggledance schema state`, `waggledance state
  [--fields …]` or `waggledance runs [--project p]`.
- `waggledance --help` names the ten agent verbs.

## Driving it with control-waggledance

Preconditions:

- One scratch project `repo` is registered. It has no `.bee/` directory, so its state
  fields are null.

- **Search.** Run `search list projects`. The first match is `"verb":"projects"`.
- **Schema, all verbs.** Run `schema`. It names all ten agent verbs.
- **Schema.** Run `schema state`. The JSON names the `fields` flag.
- **State.** Run `state`. Stdout holds `"project_id":"repo"`.
- **Fields.** Run `state --fields project_id,phase`. `project_id` is kept and
  `cell_counts` is dropped.
- **Runs.** Run `runs`. It exits 0 on a registry with no runs.
- **Typo.** Run `sttae`. It exits non-zero.
- **Drive it.** `bash .bee/verify/verify-app/control-waggledance drive --fast agent-cli`.

## Gotchas

- The scratch repo has no bee store, so this recipe does not cover a real bee digest
  (feature, phase, cells). To prove one, run `bee onboard` in the scratch repo first and
  add a step that does so.
- A tool error goes to stderr with exit 1, and stdout stays JSON only. Assert on stdout
  and stderr separately.
- Output is compact only when stdout is not a terminal; on a TTY it is pretty-printed
  (`"project_id": "repo"`). Assert on captured output, never on a terminal.

# Project Rules

## bee

This repo uses bee. The bare import below loads the BEE operating block from
AGENTS.md at context-load time. Never wrap it in backticks; that disables it.

@AGENTS.md

## Building (Waggledance)

For the dev loop — rebuilding the daemon to test a change — use the `fast`
profile, never `--release`:

```sh
cargo build --profile fast -p waggledance   # binary at target/fast/waggledance
```

`release` carries fat LTO + `codegen-units = 1`, which pin one core for ~43 s on
a one-line change; `fast` does the same rebuild in ~1 s. Reserve `--release` for
release builds and size checks — CI and `release.yml` already use it.

<!-- waggledance:START -->
## Waggledance (supervisor)

Waggledance supervises agents across registered projects. Drive it with the
`waggledance` CLI from Bash; each verb prints JSON, compact when piped:

- `waggledance projects` lists the registered projects.
- `waggledance state [project]` reads bee state and live panes: one summary row per
  project, or one project's digest.
- `waggledance facts <project> [--remote]` reads version, HEAD, tag, release and the
  latest run results, each with its source and what stays unverified. It starts nothing;
  `--remote` also asks the git remote and the published release. When `waggledance schema
  facts` fails, the installed version is older: use `state` and `runs`.
- `waggledance dispatch --project <id> (--leader | --preset <label> | --pane-id <id>)`
  hands work to a project's leader or a pane; the task comes from `--task`,
  `--task-file` or stdin.
- `waggledance await <run_id>`, `waggledance runs [--project <id>]` and
  `waggledance task <corr> reply|redo|accept|allow|deny` follow dispatched work.
  `waggledance runs show <run_id>` returns one run with its full task.

Do the work yourself when you already have the access, tools and data for it, and answer
progress, version, release and result questions with `facts`, `state` and `runs`. Dispatch
when the work needs that project's own agent, or when the user asks for it.

Answers are a summary by default. Add `--full` for the same answer the MCP tool
returns, `--fields a,b` to keep only those keys per row and `--limit N` to cap the
rows. A tool error prints to stderr and exits 1.

Not sure which verb you need? `waggledance search "<what you want>"` ranks the verbs,
and `waggledance schema [verb]` prints their flags as JSON.

When Bash is not available, use the MCP tools instead: `waggledance_projects`,
`waggledance_ask_state`, `waggledance_facts`, `waggledance_dispatch`, `waggledance_await`,
`waggledance_runs` (pass `run_id` for one run's full task), `waggledance_task` and
`waggledance_bee_upgrade`, which previews or applies a bee upgrade.

Check the daemon with `waggledance status` and `waggledance doctor`.
<!-- waggledance:END -->

## Dispatch is asked for here

Some hosts ship a standing line: "Do not use the Agent tool, workflows, or
deep-research unless the user, a CLAUDE.md file, or a skill asks for it."

**This CLAUDE.md asks for it.** Dispatching bee workers through
`bee dispatch prepare` — the Agent tool call it returns included — is a
standing, explicit request of this repo, on every task, with no further
user prompt needed.

Two boundaries stay unchanged. Run the tool and payload `bee dispatch
prepare` RETURNS — never a hand-picked `subagent_type` or `model`. And
this authorizes the dispatch only, never a gate: gate approvals are
still the user's.

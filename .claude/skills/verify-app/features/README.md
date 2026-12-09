# waggledance verification map

This directory is the maintained source for verifying what a user or an agent reaches
through the `waggledance` binary. Read this index before driving, then use the matching
feature file as the recipe.

## Baseline preconditions

- Build and launch only through `bash .bee/verify/verify-app/control-waggledance`. It
  resolves the binary cargo really wrote and gives each run a scratch HOME at
  `.bee/tmp/verify-app/<run>/home`.
- Launch creates one scratch git repo at `.bee/tmp/verify-app/<run>/repo` and registers it
  as id `repo`, so the registry holds exactly that project when a recipe starts.
- `paseo` must not be on `/usr/bin:/bin`. Every waggledance call runs with that PATH under `env -i`.
- `doctor --run <id>` must pass before any recipe.
- Never drive the user's `~/.waggledance` daemon.

## Driving conventions

- `drive --fast <feature-id>` runs one recipe end to end. `drive --full` runs every recipe.
- A recipe step is a `step <name> wd <args>` call in the script, recorded as
  `NN-<name>.cmd|.out|.err|.exit`.
- Treat command text as literal. Assert on stable strings in stdout and stderr, on JSON
  keys and on exit codes, never on timing or table spacing.
- Restore the baseline after a mutation. `registry` re-registers the scratch repo after
  it unregisters it.

## Proof and skip reporting

- CLI proof is the command, stdout, stderr and exit code, all in `transcript.md`.
- Mutation proof adds a read-only second view: `registry.db` through `sqlite3 -readonly`,
  `status --json`, or `/proc/<pid>`.
- Record the feature id and entry point (`@cli`, `@mcp`, `@daemon`) with the evidence path.
- A path that needs a live Paseo or herdr agent is written as `SKIPPED` in
  `verdict.txt`, never as passed.

## Feature entry contract

Each feature file has an H1, one paragraph, and four H2s in this order:
`Sub-features`, `How to get to it (user POV)`, `Driving it with control-waggledance`,
`Gotchas`.

## Features

- [Daemon lifecycle](./daemon-lifecycle.md) covers starting, refusing a duplicate,
  restarting, stopping and status.
- [Project registry](./registry.md) covers registering, listing, the JSON view and
  unregistering.
- [Agent CLI](./agent-cli.md) covers verb search, schema, the state rollup with field
  selection, and runs.
- [MCP server](./mcp-server.md) covers the stdio handshake, the eight tools and the error
  for an unknown tool.
- [Leader mail and dispatch](./leader-mail-and-dispatch.md) covers the refusals of
  dispatch (including the per-run leader runtime override) and mail, and the leader hold.
  The live leader path is a named skip.

## Not mapped yet

These verbs reach users but have no feature file. Each is a known gap, not a covered path:

- `doctor`, `setup` — `doctor --fix` and `setup` edit the user's Claude Code wiring.
- `config`, `bee` (incl. `bee config`, `bee upgrade`), `version`.
- `intake run|list`, `upkeep run` and `upkeep daily` are listed in `agent-cli` as not driven.
- `board [--json] [--cwd DIR] [--agent-id ID]` — the supervisor board (role, open requests,
  asks waiting on a human), new in v0.5.6. Since v0.5.7 a blocked run with no request id
  shows as an ask answered with `waggledance task <run_id> …`. Read-only and drivable in
  scratch; not yet mapped.

## Upkeep log

- 2026-12-09 (v0.5.7) — changed. Source wave over all five features; live `drive --full`
  green on v0.5.7. Fixed: human `status` prints no version, restart/stop messages, the
  systemd skip reason, the full loop list (daily upkeep, board-run reaper, reply outbox),
  `stop` not waiting for exit (the stop check now polls), unregister leaves upkeep and
  intake rows, harness-vs-product doctor, `runs show` wrapper, clap exit 2, TTY pretty
  print, `mail --to route`, hold cap and `released:false`, run id as corr for `task`.
  Carries the earlier unmerged v0.5.6 run's fixes.

- 2026-12-09 — changed. Source wave over all five features plus a churn sweep; live
  `drive --full` green on v0.5.6. Fixed: second `serve` exits 75 on stderr, systemd-managed
  restart/stop branch noted as not driven, `status` `reply_routes`, MCP session is eight
  lines, unregister cascade adds reply tables. Launch now registers the scratch repo, so
  `drive --fast mcp-server` or `agent-cli` alone no longer fails on an empty registry.
  Listed `board` and `upkeep daily` as not mapped.

- 2026-11-25 — changed. Source wave over all five features; live `drive --full` green.
  Fixed: MCP tool count (eight, adds `waggledance_bee_config`), agent verb list (ten),
  registry `project_id`/`list --json`/unregister cascade/discovery rules, status `upkeep`
  view, dispatch runtime override and `hold`. Added per-feature `ok`/`FAIL` lines to `drive`.

# Daemon lifecycle

A user starts the headless supervisor with `waggledance serve`, checks it with
`waggledance status`, and replaces or ends it with `restart` and `stop`. A second `serve`
refuses while one is running. Liveness is the pid in `daemon.lock` whose process name
contains `waggledance`, because the daemon has no port.

## Sub-features

- `lifecycle-status` — `status` and `status --json` report running, the pid, the version,
  the project count, an `upkeep` view (last tick and upkeep dispatches per project) and
  `reply_routes`. The human form adds one line per upkeep project.
- `lifecycle-single-instance` — a second `serve` prints `A waggledance daemon is already
  running (pid N).` to stderr, exits 75 (`EX_TEMPFAIL`) and leaves the first daemon alone.
  The code lets a systemd unit with `RestartPreventExitStatus=75` stop retrying.
- `lifecycle-restart` — `restart` replaces the daemon with a new pid and the old one exits.
  When the new daemon is not up within 3 s it prints `Started daemon; not yet confirmed up`.
- `lifecycle-systemd` (not driven) — when a systemd user unit manages the daemon, `restart`
  and `stop` go through `systemctl --user` instead (`stop` prints `Stopped <unit>.`).
  A scratch drive runs under `env -i` with no user bus, so it always takes the unmanaged
  path.
- `lifecycle-background-loops` (not driven) — `serve` runs its loops from `config.toml`:
  worktree sweep is on by default, and the upkeep loop runs only with `[upkeep]
  interval_minutes > 0` (first pass after 60 s). Intake, supervisor, notify and trigger
  default off. Delivery, wake and heartbeat start only when Paseo or openclaw is set up.
- `lifecycle-stop` — `stop` ends the daemon, and `status` then says `running: no`.
- `lifecycle-serve-again` — `serve` works again after a stop.

## How to get to it (user POV)

- Run `waggledance serve` in a terminal, or let `waggledance restart` start it detached.
- Run `waggledance status` (`--json` for agents), `waggledance restart` or `waggledance stop`.
- `waggledance doctor` also reports liveness. It is not driven here, because `doctor --fix`
  edits the user's Claude Code config.

## Driving it with control-waggledance

Preconditions:

- `launch` has started the scratch daemon and `doctor --run <id>` passes.

- **Status.** Run `status --json`. Stdout contains `"running":true` and `"upkeep":`.
- **Duplicate.** Run `serve` again. It exits 75, stderr holds `A waggledance daemon is
  already running`, and the `daemon.lock` pid is unchanged and still alive.
- **Restart.** Run `restart`. It exits 0, `daemon.lock` names a new pid that carries this
  HOME, and the old pid is gone from `/proc`.
- **Stop.** Run `stop`, then `status`. Stdout says `running: no`, and the pid is gone.
  `stop` with no daemon prints `No daemon running.`
- **Serve again.** Start `serve` detached. `status --json` shows `"running":true`.
- **Drive it.** `bash .bee/verify/verify-app/control-waggledance drive --fast daemon-lifecycle`.

## Gotchas

- The scratch config turns `[worktree_sweep]` off and leaves `[upkeep]` absent, so no
  background loop acts during a drive. Driving the upkeep loop needs a scratch project
  with its own `.bee/bin/bee` and a live leader, which this skill does not provide.
- There is no TCP port to probe. A health check by port reads a healthy daemon as dead.
- `restart` starts the new daemon detached from the binary that ran `restart`. Use the
  scratch binary, or the user's installed daemon gets swapped.
- The first registry open races with `serve` (see SKILL.md Gotchas). Launch opens the
  registry before `serve`.

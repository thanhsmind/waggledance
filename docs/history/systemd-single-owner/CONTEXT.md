# systemd-single-owner — Context

**Feature slug:** systemd-single-owner
**Date:** 2026-11-26
**Scope:** When a systemd user unit runs the waggledance daemon, the CLI never starts or stops the daemon behind the unit's back, and a second `serve` stops looping
**Spec:** owner request in chat, 2026-11-26 ("Ok làm đi" on the leader's diagnosis)

## Owner's words

The leader found the daemon did not crash: `waggledance restart` stopped the
unit's process and spawned a new one outside `waggledance.service`, inside the
Paseo cgroup, while systemd retried `serve` every 3 s and each try printed
`already running` and exited. The owner approved moving to one owner, systemd,
and fixing the code so it does not recur.

## Reproduction (red, 2026-11-26, scratch HOME, transient unit)

`systemd-run --user --unit=wd-repro-red -p Restart=always -p RestartSec=1
--setenv=HOME=<scratch> waggledance serve`, then `waggledance restart` from a
shell:

```
after: lock pid=2143036  unit MainPID=0
lock pid cgroup: 0::/user.slice/.../app.slice/paseo-daemon.service
unit NRestarts after 3s: 2
== serve while running
A waggledance daemon is already running.
exit=0
```

## Locked Decisions

| # | Decision |
|---|----------|
| D1 | A daemon is unit-managed when `systemctl --user show <unit> -p LoadState` says `loaded` and the unit's HOME equals the CLI's `HOME`. The unit's HOME is the `HOME=` entry of the unit's `Environment` property, else the user manager's `HOME` from `systemctl --user show-environment`. The unit name is `WAGGLEDANCE_SYSTEMD_UNIT`, default `waggledance.service`. Not Linux, no `systemctl`, or any systemctl failure means not unit-managed and the old paths run unchanged. The HOME match keeps a scratch-HOME run (tests, verify-app) from touching the owner's real unit. |
| D2 | `waggledance restart` on a unit-managed daemon: when the lock names a live daemon whose pid is not the unit's `MainPID`, stop that stray first and wait for the lock to clear; then run `systemctl --user restart <unit>` and wait until the lock pid equals `MainPID`. It never spawns a detached daemon in this case. |
| D3 | `waggledance stop` on a unit-managed daemon runs `systemctl --user stop <unit>`, then stops a stray lock holder if one is still alive. A plain kill would only make `Restart=always` start it again. |
| D4 | `waggledance serve` with a live daemon already holding the lock prints to stderr which pid holds it and exits with code 75 (`EX_TEMPFAIL`), not 0. A unit sets `RestartPreventExitStatus=75` to stop retrying. |
| D5 | `waggledance doctor` gains a `service` check: Skip when not unit-managed; OK when the lock pid equals `MainPID`; Manual when a live lock holder is not `MainPID`, naming both pids and the remedy (stop the stray, then `systemctl --user restart <unit>`); Warn when the unit's `RestartPreventExitStatus` lacks 75. |
| D6 | The host's own unit file is not shipped by this repo; the recommended unit lines go into the supervisor-daemon knowledge concept. |

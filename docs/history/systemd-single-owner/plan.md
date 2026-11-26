---
mode: small
artifact_contract: bee-plan/v2
---

# systemd-single-owner — Plan

## Summary

When a systemd user unit owns the daemon, `restart` and `stop` go through
`systemctl --user` instead of killing and re-spawning behind the unit; `serve`
on a held lock exits 75 instead of 0; `doctor` names a lock holder that is not
the unit's `MainPID`. Playbook: `skills/bee-planning/playbooks/bugfix.md`,
situation `bugfix/bug-fix.md`.

## Requirements

- R1 restart on a unit-managed daemon leaves the lock pid equal to the unit's MainPID (D1, D2).
- R2 stop on a unit-managed daemon leaves no daemon running and the unit inactive (D3).
- R3 serve on a held lock exits 75 and names the holding pid on stderr (D4).
- R4 doctor reports the split (D5).
- R5 a scratch-HOME run never touches the owner's real unit (D1).

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | restart spawns a detached daemon unconditionally | read | `crates/waggledance/src/cli.rs:871` | `runtime::spawn_daemon_detached()?;` |
| 2 | serve returns Ok on a held lock | read | `crates/waggledance/src/cli.rs:727-731` | `println!("A waggledance daemon is already running."); return Ok(());` |
| 3 | The detached child stays in the caller's cgroup | ran | red repro, CONTEXT.md | `lock pid cgroup: ...paseo-daemon.service` |
| 4 | systemctl exposes the facts D1 needs | ran | `systemctl --user show waggledance.service -p LoadState -p MainPID -p Environment` | `LoadState=loaded` `MainPID=0` `Environment=` |

## Approach

One new module `crates/waggledance/src/service.rs` owns the systemd edge:
`fn managed() -> Option<Unit>` with `Unit { name, main_pid: u32, prevents_75: bool }`,
parsing `systemctl --user show` output once at the edge
(`bee-principle-boundary-discipline`); the parse is a pure function over the
`key=value` text so it is unit-tested without systemd. `cmd_restart`,
`cmd_stop`, `cmd_serve` and doctor's new check branch on `managed()`; with
`None` every existing path is byte-for-byte unchanged.

## Cells

1. **systemd-owner** (implementer, then a separate tester) — files:
   `crates/waggledance/src/service.rs` (new), `crates/waggledance/src/main.rs`
   (mod line), `crates/waggledance/src/cli.rs`, `crates/waggledance/src/doctor.rs`,
   `crates/waggledance/tests/e2e_daemon.rs`. Verify:
   `cargo test -p waggledance --test e2e_daemon` and `cargo test -p waggledance service`.
2. **knowledge** (docs) — `docs/knowledge/areas/supervisor-daemon.md`: the
   unit-owner rule and the recommended unit lines (`Restart=always`,
   `RestartPreventExitStatus=75`).

## Proof

The CONTEXT.md red repro rerun on the new binary with a transient unit and
`WAGGLEDANCE_SYSTEMD_UNIT=wd-repro-green.service`: after `restart`, lock pid ==
MainPID and the lock pid's cgroup is the unit's; after `stop`, unit inactive,
no lock; `serve` on a held lock exits 75.

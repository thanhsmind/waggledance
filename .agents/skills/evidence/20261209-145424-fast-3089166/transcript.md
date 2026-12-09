# verify-app drive 20261209-145424-fast-3089166
scope: fast; features: daemon-lifecycle
checkout: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09 @ 62fafd0
binary: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance
binary sha256: aeceb7d876253b201991750313f54e3da4b76f1a5959a45c0a59c4d70c52fec8  mtime: 2026-12-09T14:46:18+07:00
binary version: waggledance 0.5.6

doctor: ok pid=3089210 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145424-fast-3089166/home
== daemon-lifecycle
### 01 lifecycle-status-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance status --json 
{"running":true,"pid":3089210,"version":"0.5.6","project_count":1,"upkeep":{"enabled":false,"interval_minutes":null,"daily":{"state":"off"},"last_tick":null,"projects":[]},"reply_routes":{"registered":0,"pending":0,"delivered":0,"dead":0,"route_errors":0}}
```
### 02 lifecycle-second-serve  (exit 75)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance serve 
--- stderr
A waggledance daemon is already running (pid 3089210).
```
### 03 lifecycle-restart  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance restart 
Stopped daemon (pid 3089210).
Started daemon (pid 3089308).
```
### 04 lifecycle-stop  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance stop 
Stopped daemon (pid 3089308).
```
### 05 lifecycle-status-after-stop  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance status 
running: no
projects: 1
upkeep: off
daily: off
  last tick: never
reply routes: 0 registered; outbox pending 0, delivered 0, dead 0, route errors 0
```
### 06 lifecycle-serve-again  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance status --json 
{"running":true,"pid":3089435,"version":"0.5.6","project_count":1,"upkeep":{"enabled":false,"interval_minutes":null,"daily":{"state":"off"},"last_tick":null,"projects":[]},"reply_routes":{"registered":0,"pending":0,"delivered":0,"dead":0,"route_errors":0}}
```
doctor: ok pid=3089435 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145424-fast-3089166/home

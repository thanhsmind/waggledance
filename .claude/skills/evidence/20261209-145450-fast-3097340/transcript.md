# verify-app drive 20261209-145450-fast-3097340
scope: fast; features: leader-mail-and-dispatch
checkout: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09 @ 62fafd0
binary: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance
binary sha256: aeceb7d876253b201991750313f54e3da4b76f1a5959a45c0a59c4d70c52fec8  mtime: 2026-12-09T14:46:18+07:00
binary version: waggledance 0.5.6

doctor: ok pid=3097523 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145450-fast-3097340/home
== leader-mail-and-dispatch (refusal paths only; live agents are not driven)
### 01 dispatch-leader-paseo-off  (exit 1)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance dispatch --project repo --leader --task verify-app\ probe --request-id verify-app-1 
--- stderr
error: Paseo leader dispatch is off — `enabled = false` under `[paseo]` in ~/.waggledance/config.toml; remove that line to let waggledance detect the Paseo CLI
```
### 02 dispatch-provider-without-leader  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance dispatch --project repo --provider claude --task verify-app\ probe 
--- stderr
error: the following required arguments were not provided:
  --leader

Usage: waggledance dispatch --project <PROJECT> --leader --provider <PROVIDER> --task <TASK>

For more information, try '--help'.
```
### 03 hold-without-leader  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance hold --why verify-app\ probe 
--- stderr
error: PASEO_AGENT_ID is not set; run `waggledance hold` from inside the leader's own Paseo agent
```
### 04 hold-set  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb PASEO_AGENT_ID=verify-leader /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance hold --why verify-app\ probe --minutes 5 
{"hold":{"leader_id":"verify-leader","why":"verify-app probe","set_at":"2026-12-09T07:54:50.726854127Z","until":"2026-12-09T07:59:50.726854127Z"}}
```
### 05 hold-release  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb PASEO_AGENT_ID=verify-leader /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance hold --release 
{"released":true}
```
### 06 mail-send-unknown-corr  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance mail send --to wd --corr no-such-corr --kind result 
--- stderr
error: no run found for corr `no-such-corr`
error: the result body is missing the done-report parts: Proof, Left, Where
```
### 07 mail-send-bad-recipient  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance mail send --to someone --corr no-such-corr --kind gossip 
--- stderr
error: recipient `someone` is not accepted; accepted recipients: wd, route
error: kind `gossip` is not one a leader may send; accepted kinds: result, question, progress, error
error: no run found for corr `no-such-corr`
```
doctor: ok pid=3097523 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145450-fast-3097340/home

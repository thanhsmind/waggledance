# verify-app drive 20261209-145203-fast-3066081
scope: fast; features: registry
checkout: /mnt/data/Projects/goglbe/waggledance @ 47a56ee
binary: /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance
binary sha256: aeceb7d876253b201991750313f54e3da4b76f1a5959a45c0a59c4d70c52fec8  mtime: 2026-12-09T14:39:19+07:00
binary version: waggledance 0.5.6

doctor: ok pid=3066252 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/home
== registry
### 01 registry-unregister-baseline  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance unregister repo 
Unregistered 'repo'.
```
### 02 registry-list-empty  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance list 
No projects registered.
```
### 03 registry-register  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance register /mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/repo --name verify-scratch --json 
{"project_id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/repo"}
```
### 04 registry-list  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance list 
repo                 /mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/repo
```
### 05 registry-list-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance list --json 
{"projects":[{"id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/repo"}]}
```
### 06 registry-projects-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance projects 
{"projects":[{"id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/repo"}]}
```
### 07 registry-status  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance status 
running: pid 3066252
projects: 1
upkeep: off
daily: off
  last tick: never
reply routes: 0 registered; outbox pending 0, delivered 0, dead 0, route errors 0
```
### 08 registry-unregister  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance/target/fast/waggledance unregister repo 
Unregistered 'repo'.
```
doctor: ok pid=3066252 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance/.bee/tmp/verify-app/20261209-145203-fast-3066081/home

# verify-app drive 20261209-144948-fast-2978790
scope: fast; features: registry mcp-server
checkout: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09 @ 67bd0f4
binary: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance
binary sha256: aeceb7d876253b201991750313f54e3da4b76f1a5959a45c0a59c4d70c52fec8  mtime: 2026-12-09T14:46:18+07:00
binary version: waggledance 0.5.6

doctor: ok pid=2978836 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/home
== registry
### 01 registry-list-empty  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance list 
No projects registered.
```
### 02 registry-register  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance register /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/repo --name verify-scratch --json 
{"project_id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/repo"}
```
### 03 registry-list  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance list 
repo                 /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/repo
```
### 04 registry-list-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance list --json 
{"projects":[{"id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/repo"}]}
```
### 05 registry-projects-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance projects 
{"projects":[{"id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/repo"}]}
```
### 06 registry-status  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance status 
running: pid 2978836
projects: 1
upkeep: off
daily: off
  last tick: never
reply routes: 0 registered; outbox pending 0, delivered 0, dead 0, route errors 0
```
### 07 registry-unregister  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance unregister repo 
Unregistered 'repo'.
```
== mcp-server
### 08 mcp-stdio-session  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance mcp 
{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"waggledance","version":"0.5.6"}}}
{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"waggledance_projects","description":"List every registered project: id, name, root path, and when it was last seen.","inputSchema":{"type":"object","properties":{}}},{"name":"waggledance_bee_upgrade","description":"Upgrade bee in the registered projects that already use bee. Previews by default. With `apply: true` it runs `bee onboard --apply` and commits only bee's files. `apply` requires a non-empty `projects` list the human has approved.","inputSchema":{"type":"object","properties":{"apply":{"type":"boolean","default":false,"description":"Run the upgrade and commit; false previews"},"projects":{"type":"array","items":{"type":"string"},"description":"Project ids to narrow the run to; required with apply"},"skillstation":{"type":"boolean","default":false,"description":"Also pass --skillstation to bee onboard, publishing bee's skillstation skills into the hub"}}}},{"name":"waggledance_bee_config","description":"Read bee's user-global config file (BEEHIVE_CONFIG_DIR, else XDG_CONFIG_HOME/beehive, else ~/.config/beehive, config.json). Read-only: `show` returns the whole document, `get` one dotted `key`, `explain` the layer that supplies `key` in each project (global|tracked|team|local|unset). Precedence: built-in default < global file < project .bee/config.json < .bee/team.json < .bee/config.local.json. Writes stay on the owner's `waggledance bee config` CLI.","inputSchema":{"type":"object","properties":{"action":{"type":"string","enum":["show","get","explain"],"description":"What to read"},"key":{"type":"string","description":"Dotted key, e.g. herding.agents; required for get and explain"},"projects":{"type":"array","items":{"type":"string"},"description":"Project ids to narrow explain to"}},"required":["action"]}},{"name":"waggledance_ask_state","description":"Ask waggledance for a project's parsed bee state (active feature, phase, open/blocked cells, recent decisions, sessions, handoff, attention) without reading any .bee file yourself. Omit `project` to get a rollup across every registered project; each rollup digest drops `sessions` and `recent_decisions` and carries `session_count` instead, while a one-project answer keeps every field. Two fields describe the fleet rather than the store: `herding` names the agent kinds this project offers — {default, agents, resolvable} as LABELS, never the argv behind them, and a label listed in `agents` but absent from `resolvable` is one that will not start today; `panes` is the project's own live pane inventory (pane_id, kind, status, bee_state, bee_feature, workspace, tab), which is how you find an idle pane to reuse instead of spawning a new one. `panes` is ABSENT when the terminal surface is switched off, `null` beside a `panes_error` reason when herdr cannot be read — the bee state is complete either way — and an array otherwise. Seeing a pane grants nothing: dispatch is refused in a project whose .waggledance.toml says `orchestration = false`. `leaders` lists the Paseo agents labelled waggledance.role=leader whose cwd sits in the project's root or one of its worktrees, oldest first: {agent_id, status, cwd, created, via, labels, waiting_on, last_daemon_run, runs}, where `via` is `wd` for a leader carrying waggledance.via=wd and `daemon` otherwise, and `runs` is the work that leader carries, newest first, at most 5: {run_id, request_id, status, follow_up_of, steer, task_summary}, `task_summary` being the task's first line that is not a spec-drop or wd provenance line or the steer marker, cut to 200 characters, and `steer` true for a context note sent with `steer: true` rather than work. Read `runs` before every leader dispatch, leaders included, skipping steer rows, and pick one of three tiers: (1) same work — same feature, same files, same output — dispatch with `follow_up_o```
doctor: ok pid=2978836 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-144948-fast-2978790/home

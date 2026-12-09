# verify-app drive 20261209-145417-full-3088220
scope: full; features: daemon-lifecycle registry agent-cli mcp-server leader-mail-and-dispatch
checkout: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09 @ 62fafd0
binary: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance
binary sha256: aeceb7d876253b201991750313f54e3da4b76f1a5959a45c0a59c4d70c52fec8  mtime: 2026-12-09T14:46:18+07:00
binary version: waggledance 0.5.6

doctor: ok pid=3088273 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/home
== daemon-lifecycle
### 01 lifecycle-status-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance status --json 
{"running":true,"pid":3088273,"version":"0.5.6","project_count":1,"upkeep":{"enabled":false,"interval_minutes":null,"daily":{"state":"off"},"last_tick":null,"projects":[]},"reply_routes":{"registered":0,"pending":0,"delivered":0,"dead":0,"route_errors":0}}
```
### 02 lifecycle-second-serve  (exit 75)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance serve 
--- stderr
A waggledance daemon is already running (pid 3088273).
```
### 03 lifecycle-restart  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance restart 
Stopped daemon (pid 3088273).
Started daemon (pid 3088371).
```
### 04 lifecycle-stop  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance stop 
Stopped daemon (pid 3088371).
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
{"running":true,"pid":3088440,"version":"0.5.6","project_count":1,"upkeep":{"enabled":false,"interval_minutes":null,"daily":{"state":"off"},"last_tick":null,"projects":[]},"reply_routes":{"registered":0,"pending":0,"delivered":0,"dead":0,"route_errors":0}}
```
== registry
### 07 registry-unregister-baseline  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance unregister repo 
Unregistered 'repo'.
```
### 08 registry-list-empty  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance list 
No projects registered.
```
### 09 registry-register  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance register /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/repo --name verify-scratch --json 
{"project_id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/repo"}
```
### 10 registry-list  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance list 
repo                 /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/repo
```
### 11 registry-list-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance list --json 
{"projects":[{"id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/repo"}]}
```
### 12 registry-projects-json  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance projects 
{"projects":[{"id":"repo","name":"verify-scratch","root_path":"/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/repo"}]}
```
### 13 registry-status  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance status 
running: pid 3088440
projects: 1
upkeep: off
daily: off
  last tick: never
reply routes: 0 registered; outbox pending 0, delivered 0, dead 0, route errors 0
```
### 14 registry-unregister  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance unregister repo 
Unregistered 'repo'.
```
== agent-cli
### 15 agentcli-search  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance search list projects 
{"matches":[{"verb":"projects","score":7,"help":"List registered projects as JSON.","usage":"waggledance projects [OPTIONS]"},{"verb":"intake","score":4,"help":"Pull code work from anphabe: `intake run` makes one pass and prints the report; `intake list` prints ledger rows.","usage":"waggledance intake <COMMAND>"},{"verb":"upkeep","score":4,"help":"Run scheduled upkeep: `upkeep run` asks each project's bee what is due and hands it to the leader; `upkeep daily` re-runs upkeep for projects changed in the last day.","usage":"waggledance upkeep <COMMAND>"}]}
```
### 16 agentcli-schema  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance schema state 
{"name":"state","help":"Show bee state: one summary row per project, or one project's digest.","flags":[{"name":"project","positional":true,"required":false,"takes_value":true,"help":""},{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]}
```
### 17 agentcli-schema-all  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance schema 
{"verbs":[{"name":"projects","help":"List registered projects as JSON.","flags":[{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]},{"name":"state","help":"Show bee state: one summary row per project, or one project's digest.","flags":[{"name":"project","positional":true,"required":false,"takes_value":true,"help":""},{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]},{"name":"dispatch","help":"Dispatch a task to a project's leader, a fresh agent preset or a running pane; returns a run_id.","flags":[{"name":"--project","positional":false,"required":true,"takes_value":true,"help":"Registered project id"},{"name":"--leader","positional":false,"required":false,"takes_value":false,"help":"Hand the task to the project's Paseo leader"},{"name":"--preset","positional":false,"required":false,"takes_value":true,"help":"Spawn a fresh agent from this preset label"},{"name":"--pane-id","positional":false,"required":false,"takes_value":true,"help":"Send the task to this running pane id"},{"name":"--task","positional":false,"required":false,"takes_value":true,"help":"The task text"},{"name":"--task-file","positional":false,"required":false,"takes_value":true,"help":"Read the task text from this file; stdin when no task is given"},{"name":"--request-id","positional":false,"required":false,"takes_value":true,"help":"Caller-chosen id so a retry never sends twice"},{"name":"--follow-up-of","positional":false,"required":false,"takes_value":true,"help":"Run id or request id whose leader takes the task as a follow-up"},{"name":"--handoff","positional":false,"required":false,"takes_value":false,"help":"Start a fresh leader that takes over the follow-up's family"},{"name":"--no-handoff","positional":false,"required":false,"takes_value":false,"help":"Opt out of the automatic leader handoff"},{"name":"--steer","positional":false,"required":false,"takes_value":false,"help":"Send the task to the follow-up's leader as a context-only note"},{"name":"--provider","positional":false,"required":false,"takes_value":true,"help":"Paseo provider or provider/model for the leader (e.g. antigravity/gemini-4-hydrogen)"},{"name":"--mode","positional":false,"required":false,"takes_value":true,"help":"Paseo mode for the leader (overrides .waggledance.toml and global [paseo])"},{"name":"--thinking","positional":false,"required":false,"takes_value":true,"help":"Paseo thinking level for the leader (overrides .waggledance.toml and global [paseo])"}],"subcommands":[]},{"name":"await","help":"Wait for a dispatched run to finish or block; prints its status and transcript tail.","flags":[{"name":"run_id","positional":true,"required":true,"takes_value":true,"help":""},{"name":"--timeout","positional":false,"required":false,"takes_value":true,"help":"Max seconds to wait, clamped to 60"},{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]},{"name":"runs","help":"List dispatched runs with a one-line task summary; `runs show` prints one run in full.","flags":[{"name":"--project","posit```
### 18 agentcli-state  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance state 
{"projects":[{"project_id":"repo","feature":null,"phase":null,"mode":null,"waiting_on_live":false,"cell_counts":{"doing":0,"waiting":0,"stuck":0,"done":0},"leader_count":0}]}
```
### 19 agentcli-state-fields  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance state --fields project_id\,phase 
{"projects":[{"project_id":"repo","phase":null}]}
```
### 20 agentcli-runs  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance runs 
{"runs":[]}
```
### 21 agentcli-unknown-verb  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance sttae 
--- stderr
error: unrecognized subcommand 'sttae'

  tip: some similar subcommands exist: 'intake', 'status', 'state'

Usage: waggledance <COMMAND>

For more information, try '--help'.
```
== mcp-server
### 22 mcp-stdio-session  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance mcp 
{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"waggledance","version":"0.5.6"}}}
{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"waggledance_projects","description":"List every registered project: id, name, root path, and when it was last seen.","inputSchema":{"type":"object","properties":{}}},{"name":"waggledance_bee_upgrade","description":"Upgrade bee in the registered projects that already use bee. Previews by default. With `apply: true` it runs `bee onboard --apply` and commits only bee's files. `apply` requires a non-empty `projects` list the human has approved.","inputSchema":{"type":"object","properties":{"apply":{"type":"boolean","default":false,"description":"Run the upgrade and commit; false previews"},"projects":{"type":"array","items":{"type":"string"},"description":"Project ids to narrow the run to; required with apply"},"skillstation":{"type":"boolean","default":false,"description":"Also pass --skillstation to bee onboard, publishing bee's skillstation skills into the hub"}}}},{"name":"waggledance_bee_config","description":"Read bee's user-global config file (BEEHIVE_CONFIG_DIR, else XDG_CONFIG_HOME/beehive, else ~/.config/beehive, config.json). Read-only: `show` returns the whole document, `get` one dotted `key`, `explain` the layer that supplies `key` in each project (global|tracked|team|local|unset). Precedence: built-in default < global file < project .bee/config.json < .bee/team.json < .bee/config.local.json. Writes stay on the owner's `waggledance bee config` CLI.","inputSchema":{"type":"object","properties":{"action":{"type":"string","enum":["show","get","explain"],"description":"What to read"},"key":{"type":"string","description":"Dotted key, e.g. herding.agents; required for get and explain"},"projects":{"type":"array","items":{"type":"string"},"description":"Project ids to narrow explain to"}},"required":["action"]}},{"name":"waggledance_ask_state","description":"Ask waggledance for a project's parsed bee state (active feature, phase, open/blocked cells, recent decisions, sessions, handoff, attention) without reading any .bee file yourself. Omit `project` to get a rollup across every registered project; each rollup digest drops `sessions` and `recent_decisions` and carries `session_count` instead, while a one-project answer keeps every field. Two fields describe the fleet rather than the store: `herding` names the agent kinds this project offers — {default, agents, resolvable} as LABELS, never the argv behind them, and a label listed in `agents` but absent from `resolvable` is one that will not start today; `panes` is the project's own live pane inventory (pane_id, kind, status, bee_state, bee_feature, workspace, tab), which is how you find an idle pane to reuse instead of spawning a new one. `panes` is ABSENT when the terminal surface is switched off, `null` beside a `panes_error` reason when herdr cannot be read — the bee state is complete either way — and an array otherwise. Seeing a pane grants nothing: dispatch is refused in a project whose .waggledance.toml says `orchestration = false`. `leaders` lists the Paseo agents labelled waggledance.role=leader whose cwd sits in the project's root or one of its worktrees, oldest first: {agent_id, status, cwd, created, via, labels, waiting_on, last_daemon_run, runs}, where `via` is `wd` for a leader carrying waggledance.via=wd and `daemon` otherwise, and `runs` is the work that leader carries, newest first, at most 5: {run_id, request_id, status, follow_up_of, steer, task_summary}, `task_summary` being the task's first line that is not a spec-drop or wd provenance line or the steer marker, cut to 200 characters, and `steer` true for a context note sent with `steer: true` rather than work. Read `runs` before every leader dispatch, leaders included, skipping steer rows, and pick one of three tiers: (1) same work — same feature, same files, same output — dispatch with `follow_up_o```
== leader-mail-and-dispatch (refusal paths only; live agents are not driven)
### 23 dispatch-leader-paseo-off  (exit 1)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance dispatch --project repo --leader --task verify-app\ probe --request-id verify-app-1 
--- stderr
error: Paseo leader dispatch is off — `enabled = false` under `[paseo]` in ~/.waggledance/config.toml; remove that line to let waggledance detect the Paseo CLI
```
### 24 dispatch-provider-without-leader  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance dispatch --project repo --provider claude --task verify-app\ probe 
--- stderr
error: the following required arguments were not provided:
  --leader

Usage: waggledance dispatch --project <PROJECT> --leader --provider <PROVIDER> --task <TASK>

For more information, try '--help'.
```
### 25 hold-without-leader  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance hold --why verify-app\ probe 
--- stderr
error: PASEO_AGENT_ID is not set; run `waggledance hold` from inside the leader's own Paseo agent
```
### 26 hold-set  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb PASEO_AGENT_ID=verify-leader /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance hold --why verify-app\ probe --minutes 5 
{"hold":{"leader_id":"verify-leader","why":"verify-app probe","set_at":"2026-12-09T07:54:19.405171748Z","until":"2026-12-09T07:59:19.405171748Z"}}
```
### 27 hold-release  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb PASEO_AGENT_ID=verify-leader /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance hold --release 
{"released":true}
```
### 28 mail-send-unknown-corr  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance mail send --to wd --corr no-such-corr --kind result 
--- stderr
error: no run found for corr `no-such-corr`
error: the result body is missing the done-report parts: Proof, Left, Where
```
### 29 mail-send-bad-recipient  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance mail send --to someone --corr no-such-corr --kind gossip 
--- stderr
error: recipient `someone` is not accepted; accepted recipients: wd, route
error: kind `gossip` is not one a leader may send; accepted kinds: result, question, progress, error
error: no run found for corr `no-such-corr`
```
doctor: ok pid=3088440 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145417-full-3088220/home

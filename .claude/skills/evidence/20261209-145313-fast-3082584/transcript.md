# verify-app drive 20261209-145313-fast-3082584
scope: fast; features: agent-cli
checkout: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09 @ 62fafd0
binary: /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance
binary sha256: aeceb7d876253b201991750313f54e3da4b76f1a5959a45c0a59c4d70c52fec8  mtime: 2026-12-09T14:46:18+07:00
binary version: waggledance 0.5.6

doctor: ok pid=3082629 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145313-fast-3082584/home
== agent-cli
### 01 agentcli-search  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance search list projects 
{"matches":[{"verb":"projects","score":7,"help":"List registered projects as JSON.","usage":"waggledance projects [OPTIONS]"},{"verb":"intake","score":4,"help":"Pull code work from anphabe: `intake run` makes one pass and prints the report; `intake list` prints ledger rows.","usage":"waggledance intake <COMMAND>"},{"verb":"upkeep","score":4,"help":"Run scheduled upkeep: `upkeep run` asks each project's bee what is due and hands it to the leader; `upkeep daily` re-runs upkeep for projects changed in the last day.","usage":"waggledance upkeep <COMMAND>"}]}
```
### 02 agentcli-schema  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance schema state 
{"name":"state","help":"Show bee state: one summary row per project, or one project's digest.","flags":[{"name":"project","positional":true,"required":false,"takes_value":true,"help":""},{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]}
```
### 03 agentcli-schema-all  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance schema 
{"verbs":[{"name":"projects","help":"List registered projects as JSON.","flags":[{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]},{"name":"state","help":"Show bee state: one summary row per project, or one project's digest.","flags":[{"name":"project","positional":true,"required":false,"takes_value":true,"help":""},{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]},{"name":"dispatch","help":"Dispatch a task to a project's leader, a fresh agent preset or a running pane; returns a run_id.","flags":[{"name":"--project","positional":false,"required":true,"takes_value":true,"help":"Registered project id"},{"name":"--leader","positional":false,"required":false,"takes_value":false,"help":"Hand the task to the project's Paseo leader"},{"name":"--preset","positional":false,"required":false,"takes_value":true,"help":"Spawn a fresh agent from this preset label"},{"name":"--pane-id","positional":false,"required":false,"takes_value":true,"help":"Send the task to this running pane id"},{"name":"--task","positional":false,"required":false,"takes_value":true,"help":"The task text"},{"name":"--task-file","positional":false,"required":false,"takes_value":true,"help":"Read the task text from this file; stdin when no task is given"},{"name":"--request-id","positional":false,"required":false,"takes_value":true,"help":"Caller-chosen id so a retry never sends twice"},{"name":"--follow-up-of","positional":false,"required":false,"takes_value":true,"help":"Run id or request id whose leader takes the task as a follow-up"},{"name":"--handoff","positional":false,"required":false,"takes_value":false,"help":"Start a fresh leader that takes over the follow-up's family"},{"name":"--no-handoff","positional":false,"required":false,"takes_value":false,"help":"Opt out of the automatic leader handoff"},{"name":"--steer","positional":false,"required":false,"takes_value":false,"help":"Send the task to the follow-up's leader as a context-only note"},{"name":"--provider","positional":false,"required":false,"takes_value":true,"help":"Paseo provider or provider/model for the leader (e.g. antigravity/gemini-4-hydrogen)"},{"name":"--mode","positional":false,"required":false,"takes_value":true,"help":"Paseo mode for the leader (overrides .waggledance.toml and global [paseo])"},{"name":"--thinking","positional":false,"required":false,"takes_value":true,"help":"Paseo thinking level for the leader (overrides .waggledance.toml and global [paseo])"}],"subcommands":[]},{"name":"await","help":"Wait for a dispatched run to finish or block; prints its status and transcript tail.","flags":[{"name":"run_id","positional":true,"required":true,"takes_value":true,"help":""},{"name":"--timeout","positional":false,"required":false,"takes_value":true,"help":"Max seconds to wait, clamped to 60"},{"name":"--full","positional":false,"required":false,"takes_value":false,"help":"Print the tool's full structuredContent unchanged"},{"name":"--fields","positional":false,"required":false,"takes_value":true,"help":"Keep only these comma-separated keys on each row"},{"name":"--limit","positional":false,"required":false,"takes_value":true,"help":"Cap the number of rows"}],"subcommands":[]},{"name":"runs","help":"List dispatched runs with a one-line task summary; `runs show` prints one run in full.","flags":[{"name":"--project","posit```
### 04 agentcli-state  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance state 
{"projects":[{"project_id":"repo","feature":null,"phase":null,"mode":null,"waiting_on_live":false,"cell_counts":{"doing":0,"waiting":0,"stuck":0,"done":0},"leader_count":0}]}
```
### 05 agentcli-state-fields  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance state --fields project_id\,phase 
{"projects":[{"project_id":"repo","phase":null}]}
```
### 06 agentcli-runs  (exit 0)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance runs 
{"runs":[]}
```
### 07 agentcli-unknown-verb  (exit 2)
```
$ env -i HOME=$SCRATCH_HOME PATH=/usr/bin:/bin LANG=C.UTF-8 TERM=dumb RUST_LOG=info /mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/target/fast/waggledance sttae 
--- stderr
error: unrecognized subcommand 'sttae'

  tip: some similar subcommands exist: 'intake', 'status', 'state'

Usage: waggledance <COMMAND>

For more information, try '--help'.
```
doctor: ok pid=3082629 version=0.5.6 home=/mnt/data/Projects/goglbe/waggledance--wt--verify-upkeep-2026-12-09/.bee/tmp/verify-app/20261209-145313-fast-3082584/home

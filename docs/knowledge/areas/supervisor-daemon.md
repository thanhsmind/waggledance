---
type: bee.area
title: The supervisor daemon is headless and MCP serves nine tools
description: "waggledance serve runs the supervisor loops with no HTTP listener; waggledance mcp serves nine tools over stdio; nothing indexes or serves other projects' files"
tags: [supervisor, daemon, mcp]
timestamp: 2026-11-12
bee:
  id: supervisor-daemon
  lifecycle: active
  areas: [orchestration]
  anchors: [crates/waggledance/src/daemon.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/runtime.rs, crates/waggledance/src/cli.rs, crates/waggledance/src/service.rs, crates/waggledance/src/doctor.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/intake.rs, crates/waggledance/src/upkeep.rs, crates/waggledance/src/main.rs, crates/waggledance/src/board.rs, crates/waggledance/src/watcher.rs, crates/waggledance/src/reply.rs, crates/waggledance-core/src/repository.rs, crates/waggledance/src/delivery.rs, crates/waggledance/src/report.rs, crates/waggledance-core/src/engine.rs, crates/waggledance-core/src/agent_usage.rs, crates/waggledance-core/src/intake.rs, crates/waggledance-core/src/config.rs, crates/waggledance-core/src/bee_global_config.rs]
  sources: [docs/history/headless-supervisor/CONTEXT.md, docs/history/headless-supervisor/plan.md, docs/history/agent-cli/CONTEXT.md, docs/history/agent-cli/plan.md, docs/history/anphabe-intake/CONTEXT.md, docs/history/anphabe-intake/plan.md, docs/history/upkeep-tick/CONTEXT.md, docs/history/daily-upkeep/CONTEXT.md, docs/history/systemd-single-owner/CONTEXT.md]
---

# The supervisor daemon is headless and MCP serves nine tools

Read when: you look for the board, the terminal page, a docs or code viewer, `open`, `refresh`, `/health` or the Paseo sidebar plugin, or you wonder why `status` cannot dial the daemon.

## Boundary

waggledance supervises agents and nothing else. Locked by headless-supervisor D1-D5 (`docs/history/headless-supervisor/CONTEXT.md`).

- `waggledance serve` (`daemon.rs`) hosts the background loops and binds no socket, not even `/health`. Liveness is the lock file's pid, read through `waggledance status` and `waggledance doctor`; see [a TCP health probe reads a listenerless daemon as dead](../patterns/a-tcp-health-probe-reads-a-listenerless-daemon-as-dead.md).
- `waggledance mcp` (`mcp.rs`) is stdio and registers nine tools: `waggledance_projects`, `waggledance_ask_state`, `waggledance_dispatch`, `waggledance_await`, `waggledance_runs`, `waggledance_task`, `waggledance_bee_upgrade`, `waggledance_bee_config`, `waggledance_upkeep_sweep`. The last shares its entry with `waggledance upkeep sweep`; see [worktree-sweep](../work/worktree-auto-sweep/worktree-sweep.md). `waggledance_view_file` and `waggledance_search` are gone.
- Agents are driven through Paseo or herdr directly. Leader mail keeps flowing through `mail` and notify.
- The pi extension and the OpenClaw `wd-bridge` stay because they speak MCP over stdio. The Paseo plugin and the desktop app are gone.

- `waggledance board` (`board.rs`) is the supervisor's one read: it opens `registry.db` itself and reads Paseo's agent record files, so it works with the daemon down and never calls the `paseo` CLI or MCP (supervisor-board D2-D6, `docs/history/supervisor-board/CONTEXT.md`). A permission ask whose corr has no `permission_requests` row comes from a blocked run (a non-wd leader the watcher does not track), so the same corr never shows twice.

## Rejected

- Keep `/health` as the only listener: D2 forbids any port, and a listener is what the removed web surface hung from.
- Leave the `files`, `links` and `files_fts` tables unused: the old store was the registry lock source (see [the retired FTS5 pitfall](../patterns/an-fts5-delete-by-unindexed-column-scans-the-whole-table.md)); migration drops them. A version-gated migration is why an older binary on a migrated database sees empty recreated tables, not the old rows.
- Keep a `[server]` config section working: the key still parses and is ignored, so existing config files load.

## Pointers

- `crates/waggledance/src/watcher.rs` — the bee status watch trigger and notify keep using; it is not the removed file watcher.
- `crates/waggledance-core/src/repository.rs` — `SCHEMA` and `MIGRATIONS`; the file tables are dropped by migration, not by editing history.

## Agent CLI verbs

Read when: you wonder why `waggledance search` answers again after the viewer was removed, why a CLI verb prints less than its MCP tool, or where the verbs call into MCP.

- `projects`, `state`, `dispatch`, `await`, `runs`, `task`, `schema` and `search` (`agent_cli.rs`) are a thin layer over `mcp::call_tool`: each maps flags to the tool's arguments and shapes `structuredContent`. No tool logic lives in the CLI (agent-cli D1, `docs/history/agent-cli/CONTEXT.md`).
- `search` here is verb discovery ranked from the clap tree (D3), not the removed viewer search; `tests/e2e_daemon.rs` no longer lists it among removed commands.
- Default output is a summary; `--full` is the unchanged `structuredContent`, so a drift between CLI and MCP shows up in the `--full` equality tests (D2). `--fields` and `--limit` narrow rows after the summary, never before it.
- `schema` and `search` read the clap command tree, so a new verb is discoverable the moment it exists; no second list of verbs is kept (D3).
- The CLI builds its engine from the registry database like the stdio loop, so a verb works with the daemon down.
- A tool error goes to stderr with exit 1; stdout stays JSON only.

## Trimmed MCP payloads

Read when: a caller reads `task` from `waggledance_runs` and finds `task_summary`, finds only 20 runs, reads `sessions` and finds only live ones or `session_count`, finds a rollup attention `detail` ending in `…`, or finds an await `delta` cut with `delta_truncated`.

- `waggledance_runs` rows carry `task_summary`; the full `task` comes only from the `run_id` argument. `waggledance_ask_state` without `project` drops `sessions` and `recent_decisions` per project and adds `session_count` (agent-cli D4, `mcp.rs`).
- `waggledance_runs` answers the newest 20 rows by `updated_at` across the listed projects; `limit` (max 500) and `status` narrow it, and `total` and `truncated` say what was left out (mcp-output-budget D1). The CLI forwards `--limit` and `--status`. Each project is read at most 500 rows deep before the `status` filter and `total`, so a project past 500 runs undercounts both; on 2026-12-11 the largest held 233.
- One-project `waggledance_ask_state` lists only live `sessions` beside `session_count`; every other field stays whole (D2). The rollup cuts each attention `detail` to 200 characters with `…` (D3).
- `waggledance_await` keeps the last 8,000 characters of `delta`, starting at a line start, with `delta_truncated` and `delta_chars`; `max_delta_chars` sets the cap, 0 lifts it (D4). A cut that already lands on a line start keeps that line, and a last line longer than the cap falls back to the raw character tail rather than an empty `delta` (mob-2 found both).
- Why: on 2026-11-11 the rollup measured 324,669 bytes and the run list 587,737, mostly session lists and task text no caller needed to choose a next step. On 2026-12-11 the run list was still 405,830 bytes (955 rows) and one project's state 200,889 bytes (1,860 sessions, 3 live); see `docs/history/mcp-output-budget/CONTEXT.md`.
- Rejected: trimming only in the CLI left MCP callers paying the full cost; a separate `wg` binary duplicated install and logic. `wg` stays a user-made symlink because the name collides with WireGuard (D5).

## Intake ledger

Read when: an anphabe item is dispatched twice, a held item is announced again, or `intake_items` is missing from a fresh registry.

- `intake_items` (migration 15, `repository.rs`) is keyed by `<source>-<id>` and holds one verdict per item: `dispatched`, `held`, `skipped` (not code) or `covered` (twin of a dispatched key), the enum in `waggledance-core/src/intake.rs`; `insert_intake_item` is insert-if-absent and returns false on a repeat, so the first verdict and title stay and a retry cannot send twice (anphabe-intake D4).
- The table is created only by the migration, which also runs on a fresh database, the way `inbox` and `tasks` are; the cell asked for it in `SCHEMA` too, and a second definition would have been a duplicate home.
- `[intake]` in `config.rs` is off by default, and `user_email` stays empty in code: the pass refuses to run until the host sets it (anphabe-intake D2, D7).

## Intake pass

Read when: an intake item was dispatched to the wrong project, a pass records nothing, or you wonder why the model never calls `waggledance_dispatch`.

- One pass (`intake.rs`) runs Haiku through a runner trait, parses a JSON array, and decides each item in Rust: not code is skipped, a twin of a dispatched key is covered, a registered project at or above `min_confidence` is dispatched through `mcp::call_tool_on` with `leader: true` and `request_id` `intake-<key>`, everything else is held. Only code work is brought in, and a dispatched item is the leader's to do, not to file (anphabe-intake D1). The model only classifies (anphabe-intake D4).
- Unparseable output fails the pass before any ledger write; the error carries the first 300 characters. A dispatch error holds the item with the error as its reason, and a later pass skips it because the key is already in the ledger.
- The prompt is stdin because `--allowedTools` swallows a trailing prompt argument; the allowed list has only the three mcp-gateway tools, but `call_tool` proxies every anphabe tool, writes included, so keeping writes out (anphabe-intake D6) rests on the prompt until mcp-gateway offers a read-only profile.
- The daemon loop (`intake::run`, slot in `TerminalBackground` in `main.rs`) runs only with `[intake] enabled` and a non-empty `user_email`, first pass 60 seconds after start, then every `interval_minutes` (floor one minute), missed ticks skipped. The pass runs under `spawn_blocking` because the claude subprocess blocks; a failed pass logs a warning and the loop goes on (anphabe-intake D3, D5).
- Held items with `notified` false go out as one `intake` notifier message and are marked notified only after the send succeeds, so a failed send is retried on the next tick and a delivered item is never repeated. With no Telegram credentials the notifier is the null one, which only logs.
- `intake run|list` are agent verbs listed in `schema` and `search`; an empty `[intake] user_email` exits 1 naming it.

## Upkeep tick

Read when: a project's curator or other upkeep never gets dispatched, runs twice in an hour, or `waggledance status` shows a project skipped.

- bee owns when upkeep is due; waggledance owns the steady tick only. A pass (`upkeep.rs`) runs `.bee/bin/bee upkeep due --json` per project and dispatches each due item's `invoke` to the project's leader through the same `intake::Dispatcher` the intake pass uses (upkeep-tick D3, D4, `docs/history/upkeep-tick/CONTEXT.md`).
- Off unless `[upkeep]` is in `~/.waggledance/config.toml`; `interval_minutes = 0` is also off. First pass 60 seconds after start, missed ticks skipped, in its own `upkeep` slot in `TerminalBackground` (D1, D7).
- The per-project opt-out is `upkeep = false` in the project's `.waggledance.toml`, not a global list; `orchestration = false` or an unreadable file also skips, since dispatch would refuse it. bee's `curator.enabled` stays the main switch (D2).
- Exit 0 is nothing due, exit 10 is items due, any other exit, spawn error, timeout or unparseable JSON is `skipped` with one `warn` line. `RunOutput.code` exists so the probe can tell 10 from other failures (D3).
- Dispatch dedupes on `request_id` `upkeep-<project>-<kind>-<UTC hour>`, and a kind whose last dispatch is still open per `orchestrate::RunStatus::terminal_from_stored` (queued, working, pending or an unknown status) is not dispatched again whatever the window (D4, D5).
- `upkeep_ticks` and `upkeep_dispatches` (migration 17, `repository.rs`) hold the last outcome per project and the last dispatch per project and kind. The run's status is read from `runs` by `run_id`, never copied (D6).
- `waggledance status` carries an `upkeep` block; `waggledance upkeep run` runs one pass regardless of `[upkeep]`, still honors the opt-out, and prints JSON like every agent verb (D8).

Daily pass (`daily-upkeep`, `docs/history/daily-upkeep/CONTEXT.md`):

- Read when: a changed project got no nightly upkeep, an unchanged one got it, or the daily run fired twice or never.
- A second pass in `upkeep.rs`, not a second system: it reuses `opt_out`, `dispatch_kind`, the still-running guard, `Dispatcher` and the `upkeep_ticks`/`upkeep_dispatches` rows (D1). `[upkeep] daily_at = "HH:MM"` turns it on and `daily_utc_offset = "+HH:MM"` (default `+00:00`) fixes the zone; it runs whether or not `interval_minutes` is 0. A fixed offset states Asia/Ho_Chi_Minh exactly and avoids a tz-database dependency; a zone with daylight saving needs a different design (D2). An unparseable value turns the pass off, shows as `daily: invalid <reason>` in `waggledance status` and never panics.
- Change evidence is git only: `git log --no-merges` over the last 24 hours plus `git status` entries whose mtime (the parent directory's for a deletion) is in that window, so a stale uncommitted edit does not retrigger nightly. Paths under `.bee/`, `docs/knowledge/` and the three `skills/` dirs are ignored because upkeep itself writes them; without that the pass would trigger itself (D4, D5). An untracked directory that git collapses to one entry and that holds an ignored prefix (such as `.claude/`) is ignored whole, a deliberate coarse rule (a guess that it rarely hides source). Git runs read-only with `GIT_OPTIONAL_LOCKS=0`.
- Of the kinds bee reports `present` with a non-empty `invoke`, only `knowledge` and `verify` run, `due` or not (D3, D11, the `DAILY_KINDS` const in `upkeep.rs`). Any other present kind (the dry run found `fix-at`, a shell instruction, in three projects) is never dispatched and is named in the project detail as `not run daily: <kinds>`; with no `knowledge`/`verify` kind left the project is `skipped` with `no knowledge or verify upkeep present`. The hourly pass is unchanged. Order per project: opt-out, then git, then bee, so an unchanged project never launches bee. Outcomes are `opted-out`, `skipped` (not git, git error, bee error or no present kind, each named in the detail), `unchanged`, `no-bee`, `dispatched`, `running`, `failed` and, on a dry run, `would-dispatch`.
- Dedupe is `request_id` `upkeep-<project>-<kind>-daily-<YYYYMMDD in the configured offset>`; the loop passes `max(now, scheduled instant)` so an early wake cannot label the run with the previous day (D6). There is no catch-up: a missed time is skipped and the loop sleeps to the next one (D8).
- Each project's tick is recorded with detail prefixed `daily:` and overwrites that project's hourly tick row; a dry run writes no tick and no dispatch. The daemon logs one summary line and sends one `upkeep` notifier message only when something other than `unchanged` or `opted-out` happened (D9). Its slot (`daily_upkeep` in `TerminalBackground`) reads the schedule once at start, so editing `daily_at` needs a daemon restart.
- `waggledance upkeep daily [--dry-run]` runs one pass by hand using the configured offset (`+00:00` when absent) and prints the report JSON. `status` and its JSON carry `daily` with the next run in UTC and in the offset (D8, D10).

Run cost and the daily budget (`wd-goal-verification`, wg-32):

- Read when: `daily_budget_usd` never holds upkeep, `waggledance report` prints cost `unknown`, or `cost_unknown_runs` is not zero. A run's cost comes only from the runner's own usage record: a pi transcript event `usage.cost` or an opencode message `cost`, joined by exact id (run pane `paseo:<agent_id>`, the Paseo agent record, key `{provider}:{session_id}`, `agent_usage::paseo_window_cost`). It is the sum of that session's events inside the window from when delivery sent the prompt to when the run ended, and it is known only when the window holds at least one event and every one carries a cost. A leader session is reused across runs, so a window that overlaps one already recorded on the same session (`runs.cost_source`) records NULL rather than counting an event twice. claude, codex, herdr and `paseo:pending` give none; a restart between send and end loses the send time, so that run is NULL. Never read it from `cost_per_run_usd` (a policy estimate), a result payload, a mail body or task text: a leader writes those itself. The daily spend (`Engine::spend_since`) is `Known` only when every sent, ended run today has a cost, `AtLeast` when some do not (it holds upkeep only once the known part reaches the budget), and `Unknown` when none has one, which the older budget tests pin even with nothing sent. A runner transcript is a local file the runner writes, so a leader in bypass mode could edit it: the cost is as trustworthy as that file and no more. A session's directory must prove the session belongs to this project, because the Paseo record's sessionId alone does not (WD-08 D-38t-1): the cost is known only when the directory is absolute and resolved through its longest existing ancestor, then the tail is replayed one component at a time: `.` is skipped, a name that exists is followed through every symlink (`fs::canonicalize`) before the next component applies, and a `..` pops that physical path, never a lexical one, so `<root>/gone/../link-out/../proj-2/x` lands where the kernel puts it and not on `<root>/proj-2/x` (rev25 review P2-1; wg-44's `resolve(resolve(cwd))` was removed because a second resolve before the fold cannot undo a pop already made; the single resolve after the fold stays) (a symlink that cannot be followed, whether dangling, looping or unreadable, makes it unknown). When that resolved path is under the canonical root, only the components below the root are folded through the `--wt--` worktree suffix, never the root's own name, then resolved again; otherwise the whole resolved path is folded and resolved again. It is known only when the result is the canonical root or below it (`agent_usage::session_dir_is_local`). A raw spelling is never trusted, in any `..` spelling: a symlink inside the root that points into another project, a `--wt--` directory named after such a symlink (inside the root or beside it), a removed `../other` path, a `<root>/gone/../..` replay onto such a symlink and a relative directory all read unknown. A root registered through a symlink keeps its worktrees and removed subdirectories. A root named with `--wt--` keeps its own subdirectories and removed subdirectories, but its own `--wt--` worktrees read unknown (F-43t-2), because such a worktree lies outside the root (`<base>/proj-1--wt--a--wt--f` for root `<base>/proj-1--wt--a`), so the whole resolved path is folded at its first `--wt--`, which cuts inside the root's own name and lands on `<base>/proj-1`, a path that is not the root (rev26 review P3-2). Accepting anything that resolves under the root before folding was rejected: it broke D-41t-1, where a real `<root>/link-out--wt--f` with `link-out` pointing out must read unknown. A nested registered project stays a known limit (D-38t2-1..3, D-40t-1, D-41t-1, rev23 and rev24 reviews).

## Bee global config

Read when: a bee setting should apply to every project, `waggledance bee config` refuses a key, or you wonder why the MCP tool cannot write it.

- `waggledance bee config path|show|get|set|unset|explain|prune` (`cli.rs`, logic in `bee_global_config.rs`) edits bee's user-global file (and `prune` cleans project layers). The path is fixed by beehive D12: `$BEEHIVE_CONFIG_DIR/config.json`, else `$XDG_CONFIG_HOME/beehive/config.json`, else `~/.config/beehive/config.json`, an empty variable counting as unset. The directory also holds `performance.jsonl`, which this code never touches.
- The document has the keys of a project's `.bee/config.json`, written as 2-space pretty JSON plus a newline through `config::write_atomic`, key order kept. `set` parses the value as JSON and stores a string when it does not parse. A missing file reads as `{}`; a malformed or non-object file is an error naming the path and is never overwritten.
- `guards`, `gate_bypass` and `hooks` are per-project only. `set` of one is refused and `save` refuses any document still holding one; `unset` of one is allowed so a hand-edited file can be cleaned.
- `explain` runs each project's `.bee/bin/bee config explain --key <key> --json` through `run_with_deadline`; a project whose bee fails or lacks the verb reports the error on its own row. Precedence: built-in default < global file < project `.bee/config.json` < `.bee/team.json` < `.bee/config.local.json`.
- `prune <key> [--project <id>]... [--force] [--apply] [--json]` removes a dotted key (such as `team` or `herding`) and any parent objects the removal empties from each registered project's tracked (`.bee/config.json`), local (`.bee/config.local.json`) and team (`.bee/team.json`) layers so the global value applies. It refuses when the key is `guards`, `gate_bypass` or `hooks` or when the global file does not set it; a layer whose value differs from global is reported as `differs` and kept unless `--force`. Dry run unless `--apply`, writes atomically with 2-space pretty JSON and key order kept, and never commits in target repos.
- `waggledance_bee_config` (`mcp.rs`) is read-only (`show|get|explain`). Writes stay on the owner's CLI: an agent changing a setting for every project is the owner's call.

## Pointers (bee global config)

- `crates/waggledance-core/src/bee_global_config.rs` — path resolver, `KeyPath`, forbidden-key check, load/set/unset/save, `explain`, `prune`.
- `crates/waggledance/src/cli.rs` — `BeeConfigAction` and `cmd_bee_config`.
- `crates/waggledance/src/mcp.rs` — `bee_config_schema` and `handle_bee_config`.

## Systemd unit ownership

Read when: `waggledance restart` or `waggledance stop` spawns or kills a daemon outside `waggledance.service`, `serve` loops on `already running`, or `waggledance doctor` flags a `service` split.

- When a systemd user unit (`WAGGLEDANCE_SYSTEMD_UNIT`, default `waggledance.service`) is `LoadState=loaded` and its `HOME` (from `Environment`, else `systemctl --user show-environment`) matches the CLI's `HOME`, systemd is the sole owner of the daemon (`service.rs`, systemd-single-owner D1–D5). Scratch-`HOME` runs fail the `HOME` match and leave the owner's unit untouched.
- `restart` stops any stray lock holder whose pid differs from `MainPID` first, then delegates to `systemctl --user restart <unit>` and waits for lock pid == `MainPID`; `stop` runs `systemctl --user stop <unit>` then stops any stray lock holder.
- `serve` on a held lock prints the holding pid to stderr and exits `75` (`EX_TEMPFAIL`) so a unit configured with `Restart=always` and `RestartPreventExitStatus=75` stops retrying instead of looping. Recommended unit lines (not shipped by this repo, D6): `Restart=always` and `RestartPreventExitStatus=75`.
- `doctor` runs a `service` check (`Skip` when unmanaged, `Manual` on lock/MainPID split, `Warn` when `RestartPreventExitStatus` lacks `75`, `Ok` when aligned).
- `doctor` runs `binary drift` (daemon version and `/proc/<pid>/exe`, first `waggledance` on PATH, current exe; `Warn` on a version mismatch or a different file by size/mtime) and `bee hooks` (per registered project with a `.bee` dir: `.bee/bin/bee` present and executable, `.claude/settings.json` carrying the `hook session-init`, `write-guard`, `session-close` command strings). The daemon exe path is Linux-only because the lock file stores no path; the markers are a guess at what bee installs, so re-check them when bee renames a hook.

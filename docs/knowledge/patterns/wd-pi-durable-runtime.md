---
type: bee.pattern
title: The Pi Durable wd takes every outside request through a host spool and is the only opener of the Pi store
description: "Practice: integrations/wd runs one long-lived process that owns the Pi Durable SQLite store; Telegram updates and every other caller become rows in spool.db keyed by a unique key, drained in insert order into submit with requestId key#attempt; sends are keyed in an outbox by submission id and part index; the offset advances only after the spool insert."
timestamp: 2026-12-05
bee:
  id: wd-pi-durable-runtime
  lifecycle: active
  areas: [orchestration]
  anchors: [integrations/wd/src/app.ts, integrations/wd/src/spool.ts, integrations/wd/src/outage.ts, integrations/wd/src/status.ts, integrations/wd/src/agent.ts, integrations/wd/src/cli.ts, integrations/wd/src/prompt.ts, integrations/wd/src/telegram.ts, integrations/wd/src/harness.ts, integrations/wd/src/config.ts, integrations/wd/src/lock.ts, integrations/wd/src/auth.ts, integrations/wd/src/main.ts, integrations/wd/src/tools/index.ts, integrations/wd/src/tools/mcp.ts, integrations/wd/src/board.ts, integrations/wd/src/cron.ts, integrations/wd/src/schedule.ts, integrations/wd/src/tools/board.ts, integrations/wd/src/tools/schedule.ts, integrations/wd/src/memory.ts, integrations/wd/src/tools/memory.ts, integrations/wd/src/children.ts, integrations/wd/src/tools/children.ts, integrations/wd/test/memory/store.test.ts, integrations/wd/test/memory/tidy.test.ts, integrations/wd/test/memory/edges.test.ts, integrations/wd/test/memory/harness.test.ts, integrations/wd/test/memory-surfaces/tidy.test.ts, integrations/wd/test/board.test.ts, integrations/wd/test/late.test.ts, integrations/wd/test/tools/replay.test.ts, integrations/wd/test/tools/errors.test.ts, integrations/wd/test/tools/scratch.ts, integrations/wd/test/docs.test.ts, integrations/wd/test/status.test.ts, integrations/wd/test/schedule/firing.test.ts, integrations/wd/test/schedule/store.test.ts, integrations/wd/test/schedule-surfaces/tools.test.ts, integrations/wd/test/schedule-surfaces/path.test.ts, integrations/wd/test/children/brain.ts, integrations/wd/test/children/store.test.ts, integrations/wd/test/children/tool.test.ts, integrations/wd/test/children/harness.test.ts, integrations/wd/test/children-surfaces/support.ts, integrations/wd/test/children-surfaces/routine.test.ts, integrations/wd/test/children-surfaces/cli.test.ts, integrations/wd/wd.service]
  sources: [docs/history/wd-pi-durable/CONTEXT.md, docs/history/wd-pi-durable/plan.md, docs/history/wd-pi-durable/delivery.md, docs/history/wd-outage-status/CONTEXT.md, docs/history/wd-outage-status/plan.md, docs/history/wd-outage-status/delivery.md, docs/history/wd-schedule/CONTEXT.md, docs/history/wd-schedule/plan.md, docs/history/wd-schedule/delivery.md, docs/history/wd-memory/CONTEXT.md, docs/history/wd-memory/plan.md, docs/history/wd-memory/delivery.md, docs/history/wd-children/CONTEXT.md, docs/history/wd-children/plan.md, docs/history/wd-children/delivery.md]
  polarity: practice
  signature: a request for wd from Telegram, main or the board
---

# The Pi Durable wd takes every outside request through a host spool and is the only opener of the Pi store

Read when: you add a caller that must reach wd, change how wd answers on Telegram, or see a duplicate or missing wd reply after a restart.

Locked by wd-pi-durable D1, D2, D4-D7, D8, D9, D12, D13 (`docs/history/wd-pi-durable/CONTEXT.md`). The daemon side of the hand-off and wake is [wd-direct-leader](wd-direct-leader.md). What shipped and what the owner still does is `docs/history/wd-pi-durable/delivery.md`.

## Why it is shaped this way

- Pi Durable writes one storage from one process with no cross-process locking. So only the long-running wd process opens `pi.sqlite`, and `wd.lock` refuses a second process on the same home. A caller never opens the Pi store; it inserts a spool row.
- The spool is a separate SQLite file so a caller can insert while wd is down and the row runs when wd returns. The unique key plus `INSERT OR IGNORE` makes a retried insert a no-op; `requestId = key#attempt` makes a retried submit return the first submission. Together a restart between submit and the offset write runs an update once.
- Telegram has no idempotent send. The outbox records a part after Telegram's ok, so a crash in that gap can repeat one part. That window is accepted by the owner's plan, not closed.
- Only a row with `deliver` on is sent to Telegram; board and cron rows go to the ops conversation and stay silent. Spool `seq` never reuses a number (AUTOINCREMENT) because the daemon's inbox seq can.
- Secrets come only from the file `WD_ENV_FILE` names, which must sit outside the repo, and the logger redacts their values.
- The eight waggledance tools each spawn `waggledance mcp` per call, as `wd-bridge.py` does. `handoff` derives its corr from the tool call id as `t-<6 hex>` (a `:` in it skips the daemon's hand-off origin logic) and is the one replay-safe tool, because the daemon refuses a second run for the same request id; a 6 hex corr can collide across two different calls in one project, a guess accepted as rare. Its origin comes from the running spool row of the calling conversation, since a tool cannot see its submission's source. `permit` refuses without `req_id` before any call.
- `reply`, `redo` and `permit` must stay not replay-safe. The daemon's `reply` and `redo` dispatch with request id `corr:1`, `corr:2`, … and skip a taken number, so a rerun after a crash would queue a second leader run. Against Pi Durable 1.8.0 a crash in the middle of `reply` is not rerun on reopen: the model gets an error result "Tool reply was interrupted and may have partially run". A crash in the middle of `handoff` is rerun with the same call id and the daemon answers "request already accepted". The model may still call `reply` again after the interrupted result; that is the model's choice, not a replay, and nothing guards it today.
- The tool tests run the real `waggledance` binary in a scratch HOME. `[paseo] enabled = true` with a missing binary lets `reply` queue a run with no Paseo, and setting `tasks.leader_id` stands in for the daemon's delivery. A `waggledance` shim first on PATH logs each tool call, so a test can prove that no call was made.

## Model credential: the owner's ChatGPT login, not an API key

Locked by wd-pi-durable decisions 58376c1f and 386e86de. wd runs on the owner's ChatGPT subscription through pi-ai OAuth: the default model is `openai-codex/gpt-6.1-sol` since wd-outage-status D4, `gpt-6-astra` before (pi-ai 1.8.0 lists a model under both `openai` and `openai-codex`; only `openai-codex` has the subscription OAuth), and `OPENAI_API_KEY` is an optional fallback for `WD_MODEL=openai/...` only.

- The credential lives in `<WD_HOME>/auth.json`, written by `wd login` and refreshed by the running wd through the same file-backed store. The store takes a lock file around every read-modify-write, so a login and a refresh never interleave.
- A lock is never visible without its holder: the pid is written to a temp file and hard-linked onto the lock name, so a rival cannot read an empty lock and steal it. A lock whose text is not a pid counts as held until it is 10 s old, so a crash between steps cannot block forever.
- Never copy pi's or Codex CLI's `auth.json`: the refresh token rotates, so the first tool to refresh invalidates the other's copy. wd keeps its own login.
- Startup exits 2 with `wd: no credential for <provider>: run wd login` when the provider has neither a stored credential nor an API key. The store reports every secret it reads or writes to the logger's redaction list, because a refreshed access token is new after the logger was built.
- `wd login` refuses to run without a terminal, which also keeps the docs test from starting a real OAuth flow.
- pi-ai's login prompts are typed: a `select` prompt wants an option id back (openai-codex first asks for the login method), so the terminal interaction prints the options numbered and maps a number, an id or a label to the id, with Enter taking the first option. Returning the raw typed line made the library fail with `Unknown OpenAI Codex login method:` on an empty answer.

## Board tools

- wd talks to the agent-works board over HTTP from the process itself, not through `work` or `waggledance mcp`. The token comes from `TASKBOARD_TOKEN` (env, then `WD_ENV_FILE`), else from `TASKBOARD_TOKEN_FILE` read at each call (D12: wd loads it, no agent reads it). A missing token is a typed error shown as `board is not configured` when a board tool runs, never a startup failure, so Telegram and the waggledance tools work without it. Every token the client resolves, env or file, is handed to the logger's redaction list at call time (`hide`), because a file token is not known when the logger is built.
- `TASKBOARD_AGENT=wd` is in `wd.service` as an `Environment=` line and nothing in `integrations/wd/src` reads it: the agent-works contract names it for the `work` CLI, and wd's identity on the board is its token. It stays in the unit, not in `wd.env`, because the unit passes only `wd.service.env` to the process and `config.ts` picks known keys out of `wd.env` rather than exporting them. A runbook check that greps the journal for `board is not configured` cannot fail at start, since the token is read per call and board tools log nothing; only a board tool run proves the token.
- Every board write that takes a `request_id` derives it from the tool call id (`wd-<16 hex>`), so a rerun after a crash is deduped by the board. `board_update` and `board_subtasks` carry no `request_id` and stay not replay-safe. There is deliberately no react tool: the board reacts itself.
- The rules of agent-works contract section 2 live in `prompt.ts`; agent-works owns the contract (`docs/history/wd-pi-durable/agent-works-contracts.md`), so a change there means a change to that prompt section.

## Wake and submit contract

- `[openclaw] cli` can name any command, so the daemon's wake reaches wd by pointing it at `integrations/wd/src/cli.ts` with `agent_id` still set (heartbeat and the permission watcher stay off while it is empty). The wake argv shape is the OpenClaw one and must not change.
- `wd agent` acks the daemon only after the row's run ends: stdout `{"status":"ok"}` is what the wake reads as done. A failed run or a timeout exits non-zero, so the daemon retries and dead-letters. The wait defaults to 840 seconds because the daemon gives a turn 900.
- The spool key is `inbox-<seq>-<first 12 hex of sha256(frame)>`. The daemon can reuse a seq, so the frame hash makes a reused seq with a new frame a new row; seq and corr come only from the first `[waggledance#<corr> #<seq>]` tag, since a body can contain `#123`. A frame with no tag exits non-zero before the spool is opened.
- A repeat of a failed key resets the row to pending with attempt + 1, so the unit submits `key#2`; a repeat of a pending or running key waits on the same row rather than adding one; a done key answers ok at once.
- Only `--deliver --channel telegram` makes a wake row owner-delivered. Every other wake row is silent in the ops conversation. `wd submit` rows (main, board) are silent unless `--deliver`.
- Pitfall: `[openclaw] telegram_to` can be a negative Telegram group chat id, and the daemon sends it as a separate word after `--reply-to`. Node `parseArgs` in strict mode reads `-100777` as an unknown option and rejects the whole argv ("argument is ambiguous"), so every delivered wake would fail and dead-letter. `joinReplyTo` in `agent.ts` folds a dash-led value into `--reply-to=<value>` before parsing; the value itself is not used.
- Neither verb opens `pi.sqlite`, so they run while the unit is up. They need the unit's `WD_HOME`.

## Rejected

- A second writer for `wd agent` to the Pi store: single-writer storage, rejected in the plan.
- Advancing the Telegram offset before the spool insert: a crash then loses the update.

## A board answer that outlives its waiter

- The board waits 14 minutes on `submit --wait`; a longer run would lose its answer. On timeout a `board` waiter marks the row abandoned with one conditional insert into `meta` that holds only while the row is pending or running, so a row that finished first is printed instead. app.ts posts a finished abandoned row to `/chat` with `request_id` `late-<key>`, records it in `meta`, and counts failed tries there, so a restart neither reposts nor retries past `MAX_SEND_TRIES`.
- Marks live in `meta`, not new `spool` columns, because `CREATE TABLE IF NOT EXISTS` would not migrate a spool.db that already exists.

## The runbook parity test

- The cutover has no fallback (D10, D11), so a runbook that names a key, verb or flag the code no longer has fails during the owner's one sitting. `test/docs.test.ts` keeps `CUTOVER.md`, the README and the delivery record true to the code. A doc that names a key or flag the code lacks fails it, and so does a key or flag renamed in the code.
- It checks by behavior, not by reading the source: a key counts as read when setting or removing it changes what `loadConfig`, `wdHome` or `wd agent` does. A grep of the source for the key name was rejected, because a key can still appear in the source while nothing reads it. The test also accepts a key that `wd.service` sets as `Environment=` (`TASKBOARD_AGENT`) and a shell variable the runbook assigns itself (`export`, `read`).
- The `wd agent` probe runs in a child process with `HOME` and `WD_HOME` in a temp directory and a 5 second kill. If a key were renamed in the code, an in-process probe would fall back to the owner's real `~/.waggledance/wd` spool, or wait 840 seconds.
- A token-shaped hit (40 or more `[A-Za-z0-9_:-]` characters) is reported by offset and length only, never by value.

## An outage is one meta record, and a usage limit holds rows

Locked by wd-outage-status D1-D4 (`docs/history/wd-outage-status/CONTEXT.md`); what shipped and what the owner checks live is `docs/history/wd-outage-status/delivery.md`.

- Read when: wd goes quiet on Telegram or a leader report dead-letters while the model cannot answer. A run that fails with `model_error` or `no_model` is classified from its detail text (`src/outage.ts`) into usage limit, refused model, login, provider down or other; unknown text stays `other`. pi-durable hands the provider's message over as a plain string, so the cause and the resume time come from matching pi-ai's wording, which is a guess that holds only while pi-ai 1.8.0 keeps it.
- One outage is one `meta` record (cause, start, resume time, notified). It sends one owner line keyed by its start through the outbox, so a restart neither resends nor loses an unsent line, and the first run that succeeds marks it closed and queues one back line; the record is deleted only once the back line is recorded in the outbox, so a stop between the two re-queues the line on start (deleting it first lost the line). A closed outage never holds the drain or `wd agent` and never shows in `wd status`. The owner never sees the raw provider text.
- A usage limit with a known resume time puts the failed row back to pending (attempt still advances, since `requestId` is `key#attempt`) and the drain starts no run until that time. `wd agent` and `wd submit --wait` read the same record: `agent` answers ok once the row is in the spool, because waiting would spend the daemon's wake attempts and dead-letter the report; `submit --wait` exits non-zero naming the time. Every other cause keeps the fail path. A usage limit whose message carries no reset time also keeps the fail path, with the owner line still sent: a hold needs a time to resume at.
- Read when: you change what `wd status` prints or where it reads. It is the owner's one view of why wd is quiet, so it reads only `spool.db` (opened read-only), `auth.json` metadata, `wd.lock` and the env file's model, and never `pi.sqlite`, which only the wd process may open. A read-only open of a WAL database still creates the `-shm` and `-wal` side files when they are absent; the database file stays byte-identical, and a live wd already has them. Failure reasons are scrubbed of the env file's secret values and cut short. The default model is `openai-codex/gpt-6.1-sol` (wd-outage-status D4); the prompt must name only tools wd registers, so a tool name copied from another harness is a defect.

## Wakes, routines and the look

Locked by wd-schedule D1-D8 (`docs/history/wd-schedule/CONTEXT.md`); what shipped and what the owner checks live is `docs/history/wd-schedule/delivery.md`. Entries are note-only: a shell-command routine is not built, and a routine with the `child` flag starts a child instead of a row (below).

- Read when: a scheduled wake or routine fired twice, never, or flooded Telegram. `wakes` and `routines` live in `spool.db`, owned by `src/schedule.ts` on its own connection, and never touch `pi.sqlite`. The due check runs at the top of each drain tick and fires by inserting a spool row keyed `wake-<id>` or `routine-<name>-<due ms>` and only then marking or advancing, so a stop between the two re-inserts a no-op instead of a second run. A wake past due at start still fires; a routine time more than 60 s late is advanced without a row, at start and while running (a sleeping host must not replay a day of `look`), and a routine whose previous row is still pending or running skips that time. `look` is seeded once, remembered by the `look_seeded` meta mark so removing or editing it sticks. A `schedule` row answered empty or `[im lặng]` is recorded delivered with no send, and schedule rows start no typing indicator. `nextAfter` walks real local instants and reads calendar fields, so DST needs no special case; it is a guess-free search bounded at about five years.
- Read when: wd's schedule tools, `wd wake`/`wd routine` or the schedule lines of `wd status` misbehave, or a leader's result for scheduled work never reaches Telegram. The tools and the CLI verbs write the same tables through `Schedule`; the CLI opens `Spool` first so a fresh home has the full schema and `wd status` still works, and `wd status` reads the schedule through `Schedule.openReadOnly` only when both tables exist. `wake_set` takes its `request_id` from the tool call id, so a replay returns the first wake; its conversation defaults to the calling lane, so a wake set from the ops lane is silent unless `conversation` says owner. A tool cannot see its submission's source, so a handoff's origin is read from the running spool row of its lane: source `schedule` gives telegram in the owner lane and cron in ops (the daemon delivers a leader result to Telegram only for a telegram origin). The schedule tools are always registered and refuse with "the schedule is not configured" when no store is passed, because the prompt test needs every tool the prompt names.

## Find the current shape

Read `integrations/wd/src/spool.ts` for the table columns and `integrations/wd/README.md` for the run and state layout; `npm --prefix integrations/wd test` proves the guarantees on a fake Telegram server and a faux model. Conditions: holds while the package pins Pi Durable 1.8.0, an experimental API.

## Memory files and the index section

Read when: wd forgets a fact, a memory line looks wrong in the prompt, or a save is refused.

Locked by wd-memory D1-D6 (`docs/history/wd-memory/CONTEXT.md`); the secret rule is fixed by decision 1142b449; what shipped is `docs/history/wd-memory/delivery.md`.

- One markdown file per memory under `<WD_HOME>/memory/`, named by a lowercase-letters-digits-dash name, with `key: value` frontmatter between `---` lines (name, description, source, created, updated, optional expires) and a body; written by temp file and rename; the `memory` prompt section is built from the files by `Memory.renderIndex` before each request, so it changes only when a memory does (decisions in `docs/history/wd-memory/CONTEXT.md`).
- The index is capped in lines and characters (limits are constants at the top of `src/memory.ts`), newest first with a cut notice beyond; an expired memory is hidden from it but its file stays until the tidy. Owner-source lines render as standing orders, every other source as data, so a board or leader text saved as a memory is never read as an instruction.
- Source `owner` is accepted only while the running spool row came from Telegram, and the tools read that row through the harness, as `originOf` does; a refusal never echoes the value.
- The change counter is one `meta` increment (`Spool.bumpMeta`); saves and forgets made while a `routine-memory-tidy-` row runs do not raise it.
- The secret check is a heuristic, not a guarantee (decision 1142b449): token prefixes anywhere; per whitespace token, a URL found anywhere in it is checked only in userinfo, query and fragment, a scheme-less link or filesystem path only after `?` or `#`, and every other token by the 32+ mixed-case-and-digit run rule with `/` in the class. A lone base64 secret starting with `/` passes; that residual is accepted.
- The 5-change tidy gate lives in `fireDue`, not in the routine's note: below 5 the routine advances with no row (as for a busy skip), otherwise its row is inserted and the counter reset in the same pass. A model asked to decide whether there is enough to do would cost a run every night.
- `wd memory list|show|forget` and `wd status` open the `memory/` folder only when it exists and construct `Memory` without a spool, so a status call never creates a folder and the CLI `forget` never moves the counter.

## Children: read-only helpers in their own spool lane

Read when: a child never reports, a child's text reaches Telegram, a child shows write tools, or a report row makes wd type or answer twice.

Locked by wd-children D1-D6 (`docs/history/wd-children/CONTEXT.md`), with D1 amended by decision ea81d497; what shipped is `docs/history/wd-children/delivery.md`.

- A child is a `children` row plus rows in spool lane `child-<n>`; `Children.startChild` is the one way one starts, writing the child and its brief row in one transaction so a replayed start or a crash leaves one of each. Its conversation is created in `drain` (not at start) and its id is kept in the table, then mapped to its lane before `harness.resume()`, so a resumed child run still sees its own lane (decisions in `docs/history/wd-children/CONTEXT.md`).
- Each conversation selects exactly one extension: the host default is `[wd]` and a child selects `[wd-child]`, whose tools are cut by name from `createWdTools` (`CHILD_TOOLS`). Cutting by name means a new wd tool is invisible to children until it is added there; the reverse design, a deny list, would hand every new write tool to children.
- A child's end writes its report row into the parent lane with source `child` before the child's own row finishes, `INSERT OR IGNORE` on a key built from the row's seq, so a restart between the two repeats nothing. Source `child` takes the schedule path in `deliver` (no typing, `[im lặng]` and empty answers not sent). A child that still has a queued row behind a finished one stays working; only the last runnable row ends it.
- A stop request is applied in `drain` and the abort runs through `track`; awaiting it inline would hold the drain behind a conversation that is still settling.
- A child-mode routine inserts no spool row: `fireDue` calls `startChild` with start key `routine-<name>-<due ms>`, skips and advances while a child with that routine name works, and on a refused start (cap) leaves one `schedule` row in the routine's conversation, marked in meta so it repeats only after that routine next starts a child. Without the mark a full cap would fill the conversation every period, which is the noise child mode exists to remove. `wd children stop` only sets `stop_requested` in `spool.db`; the running wd aborts the conversation, because the CLI must never open `pi.sqlite`. `routines.child` is added by `ALTER TABLE` when missing, since `CREATE TABLE IF NOT EXISTS` leaves older databases without it.
- A child's queued rows wait in the spool while another row of its lane is in flight, and are handed to pi-durable one at a time. A failed child fails its other runnable rows unrun, so a message queued behind a failure does not run a turn after the failure report. Handing every row over at once let a queued row reach pi-durable behind the failure.
- `board_subtasks` is not a child tool: despite its name it only writes (adds or checks off subtasks), and `board_get` already returns the subtasks. The read set is the D1 list, and a test asserts the tools a child request offers, so a tool added to `CHILD_TOOLS` must be a read.
- The cap is the `MAX_WORKING` constant in `src/children.ts`, counted over `working` rows inside the `BEGIN IMMEDIATE` transaction of `startChild`, so two starts cannot both pass it.
- Pitfall for a restart test: `wd.stop` waits for in-flight settles, so a test that stops wd mid-run does not leave a run in flight. The children restart test uses a usage-limit hold; proving an in-flight restart needs a separate killed process.
- Tests: `test/children/` runs the store, tool and lanes on a faux model; `test/children-surfaces/` runs the routine, `wd children` and `wd status` surfaces through the binary against a running wd. Find the cases there, not here.

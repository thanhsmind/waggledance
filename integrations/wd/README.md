# wd on Pi Durable

wd is the orchestrator that takes work from the owner and hands it to project leaders through waggledance. This package is wd's long-running process: a Pi Durable harness (`@earendil-works/pi-durable` 1.8.0, `@earendil-works/pi-ai` 1.8.0, both pinned exactly), a host spool that every outside caller writes into, and a Telegram chat with the owner. Its tools and the `wd` command (below) are how the daemon and other callers reach it.

## Run it

Needs Node 22.19 or newer.

```sh
npm --prefix integrations/wd install
WD_ENV_FILE=$HOME/.config/waggledance/wd.env npm --prefix integrations/wd start
```

`WD_ENV_FILE` names a file outside the repo (wd refuses a path inside it) holding one `KEY=value` per line:

| Key | Meaning |
|---|---|
| `WD_TELEGRAM_TOKEN` | the bot token |
| `WD_OWNER_CHAT_ID` | the only chat wd answers |

A missing key stops wd with a non-zero exit and a line naming the key, never its value. No log line carries a secret.

Optional settings, from the environment or the same file: `WD_HOME` (state directory), `WD_MODEL` (`provider/model`, default `hive/deepseek-ai/DeepSeek-V4.1-Flash-1017` on TheHive), `HIVE_API_KEY` (the key for the default model, read from the env file), `OPENAI_API_KEY` (a fallback for the `openai` provider only), `WD_TELEGRAM_API` (Telegram base URL, for a fake in tests).

The default model runs on TheHive and needs only `HIVE_API_KEY` in the env file; `wd login` refuses for `hive`. To run on the owner's ChatGPT subscription instead, set `WD_MODEL=openai-codex/gpt-6.1-sol` and run `wd login` once in a terminal: it prints a sign-in URL or device code, takes the answer you type, and stores the credential in `auth.json` under `WD_HOME` (mode 600, never in the repo). wd refreshes it by itself. `wd login --provider <id>` signs in another provider. This is wd's own login, separate from pi or Codex CLI: never copy their `auth.json`, because a refresh by one tool invalidates the other's copy. With no credential and no `OPENAI_API_KEY`, wd exits 2 with `wd: no credential for <provider>: run wd login`.

As a service, copy `wd.service` to `~/.config/systemd/user/`, adjust `WorkingDirectory`, create `~/.config/waggledance/wd.service.env` with `WD_ENV_FILE=<path to your env file>`, then `systemctl --user enable --now wd`. The unit restarts wd on failure and sets `TASKBOARD_AGENT=wd`.

## The board

wd reaches the agent-works board over its HTTP API through the `board_*` tools. Board settings, none of them required, from the environment or the env file unless noted:

| Key | Meaning |
|---|---|
| `TASKBOARD_AGENT` | `wd`; set by `wd.service`, so it comes from the unit's environment and not from the env file. wd's own board calls take their identity from the token and do not read it. |
| `TASKBOARD_URL` | the board's address, default `http://127.0.0.1:8790` |
| `TASKBOARD_TOKEN_FILE` | the token file, default `~/.config/work-gogl-be/agents/wd.token` |
| `TASKBOARD_TOKEN` | a token given directly; it wins over the file, and the cutover does not use it |

wd reads the token file on each board call and never logs a token. With no token, wd still starts and answers on Telegram, and a board tool answers `board is not configured`. The cutover's board steps are in [CUTOVER.md](CUTOVER.md).

## Where state lives

Everything is under `WD_HOME`, default `~/.waggledance/wd/`:

- `pi.sqlite`: the Pi Durable store. Only the one wd process opens it; a second process on the same home is refused by `wd.lock`. Nothing else may open this file.
- `spool.db`: the host spool (SQLite, WAL). Every outside caller reaches wd by inserting a row here and never touches the Pi store. Rows are keyed by a unique `key`; inserting a key twice leaves one row. wd drains rows in insert order and submits each with request id `<key>#<attempt>`, so a restart never runs a row twice. A row stores `source`, `text`, `deliver` (whether the answer goes to the owner), `conversation` (`owner`, `ops` or a child's lane `child-<n>`), `attempt`, `status` (`pending`, `running`, `done`, `failed`) and `result`.
- `spool.db` also holds the `outbox` table (one row per Telegram part sent, keyed by submission id and part index), the stored Telegram offset, and the `wakes` and `routines` tables of the schedule and the `children` table (below).

- `memory/`: one markdown file per memory (below). wd writes it through its memory tools; the owner reads and removes memories with `wd memory`.

## Behavior

- Telegram text updates from `WD_OWNER_CHAT_ID` become spool rows `tg-<update_id>` in the owner conversation. Every other chat is ignored, and updates with no text are skipped. The offset is stored only after the row is inserted, so a crash in between replays the update into the same key and it runs once.
- A finished answer of a row with `deliver` on goes to the owner as plain text, split at 4096 characters, with a typing indicator while the run goes. A failed send retries and is marked dead after 5 tries with one log line. A row with `deliver` off sends nothing.
- Telegram has no idempotent send. A crash between Telegram's ok and the outbox write can repeat one message part; that window is accepted.
- Compaction is set explicitly in `src/harness.ts`. The ops conversation takes rows whose answers never reach the owner.

## Wake wd later: the schedule

wd can be woken at a time. A wake fires once; a routine repeats, every a duration (`90s`, `30m`, `2h`, `1d`) or on a five-field cron expression in the host's local time zone. Both live in `spool.db`, survive a restart and run as ordinary spool rows with source `schedule`: a due time inserts one row keyed `wake-<id>` or `routine-<name>-<due ms>`, so it never runs twice. Every entry names its conversation: `owner` (the answer goes to Telegram) or `ops` (silent). A scheduled message starts with `[lịch: ...]`, naming the due time and who set it.

On first start wd creates the routine `look` (cron `0 8-20/3 * * *`, owner conversation): each time it fires it starts a child (child mode) that reviews open handoffs, waggledance runs and the board, and reports back only when something needs the owner. Once `look` is removed or changed, wd never adds it again.

The silence mark: a scheduled answer in the owner conversation that is empty or, after trimming, exactly `[im lặng]` is recorded done and not sent. wd uses it when a follow-up of its own has nothing worth the owner. A wake the owner asked for is always said, and wd says it is late when its due time has passed.

A routine can instead start a child (below) each time: `routine_set` with `child` true, or `wd routine add --child`. The note becomes the child's brief, headed `[lịch: routine <name>, hẹn <time>]`, and the child reports into the routine's conversation. Nothing is added to that conversation when the routine fires, so a check that finds nothing leaves nothing. A child routine is skipped, and moves to its next time, while its previous child still works. When 5 children already work, the routine moves on and leaves one row `[lịch: routine <name> bỏ qua: đã đủ 5 con]` in its conversation, once until that routine next starts a child. A child routine defaults to the owner conversation on the command line as it does in the tool. The seeded `look` is a child routine; a home that already has a `look` keeps the one it has.

wd's tools: `wake_set` (`note`, one of `at` as a local time like `2026-12-07 08:00` or `in` as a duration, `for_owner` when the owner asked for the reminder or timed task, `conversation` defaulting to the conversation wd is in), `wake_list`, `wake_cancel`, `routine_set` (`name`, `note`, one of `every` or `cron`, `conversation` default owner, `child` to start a child each time; an existing name is replaced), `routine_list` and `routine_remove`. `wake_set` is replay safe: the same tool call adds one wake. Each answer states the entry's next time in local time, and a bad input comes back as a tool error naming the problem.

The same tables are written from a shell while wd runs. Both verbs open `spool.db` and never `pi.sqlite`, print one JSON object, and exit non-zero with the problem on a bad input:

```sh
wd wake --note <text> (--at <local time> | --in <duration>) [--conversation owner|ops]
wd routine add <name> --note <text> (--every <duration> | --cron <expr>) [--conversation owner|ops] [--child]
wd routine list
wd routine remove <name>
```

`--conversation` defaults to `ops` (`owner` for a `--child` routine), and a wake set this way records `cli` as who set it.

A scheduled wake and a daemon message wake are different things. `wd wake` sets a time-based wake in the schedule; it runs at its time as a row with source `schedule` and finishes by itself. `wd agent` answers the daemon's wake: it inserts a row with source `wake` at once and waits for that row's run to end. A leader's result for work that a scheduled owner run handed off reaches Telegram, because a schedule row's handoff origin follows its conversation (owner gives telegram, ops gives cron).

## Read in the background: children

A child is a background conversation on a brief wd writes, so wd stays free to answer the owner while it reads across projects, runs, the board and memory. A child has only read tools (`projects`, `state`, `runs`, `board_me`, `board_standard`, `board_inbox`, `board_list`, `board_get`, `memory_read`, `memory_list`, `wake_list`, `routine_list`): it cannot hand work to leaders, write to the board, memory or schedule, or start children of its own.

wd starts and follows children with one tool, `task`: `start` (`brief`), `list`, `result` (`id`), `message` (`id`, `text`) and `stop` (`id`). A child's brief and messages are spool rows in its lane `child-<n>`, so a restart resumes it; the `children` table of `spool.db` holds each child's parent conversation, brief, status (`working`, `done`, `failed`, `stopped`), times and last answer. At most 5 children work at once; a start beyond that comes back as a tool error naming the cap. A child's answer never goes to Telegram. When its run ends, one row headed `[con <n> xong]` with the answer goes to the parent conversation, `[con <n> lỗi: <reason>]` once when it failed, and nothing when the answer is exactly `[im lặng]` or the child was stopped. wd then decides what the owner hears.

The owner lists and stops children from a shell, while wd runs:

```sh
wd children
wd children stop <n>
```

`wd children` prints a JSON array of `id`, `parent`, `status`, `started`, `ended`, `routine`, `brief` and `answer` (the last two cut to 120 characters). `wd children stop <n>` prints `{"id":<n>,"stop":"queued"}`: it only marks the stop, and the running wd aborts the child's conversation and marks it `stopped` on its next pass. An unknown number, or a child that is not working, exits non-zero with the problem. Both verbs open only `spool.db`, never `pi.sqlite`, and exit non-zero when `WD_HOME` holds no `spool.db`.

## What wd remembers: the memory

wd keeps lasting facts and pointers (project owners and aliases, locations, people, key dates, decisions with who and when) and the owner's rules in the owner's words. It starts empty. Each memory is one file, `<WD_HOME>/memory/<name>.md`, with `key: value` lines between two `---` lines and then the body:

```text
---
name: alpha-owner
description: owner of project alpha is An
source: owner
created: 2026-12-06T09:00:00.000Z
updated: 2026-12-06T09:00:00.000Z
expires: 2027-01-31
---
An owns alpha; ask An before merging.
```

`name` is lowercase letters, digits and `-` (at most 64 characters) and is the file name. `description` is one line of at most 200 characters. `source` is `owner`, `wd`, `board` or `leader:<project id>`; `owner` is accepted only while the owner's own Telegram message is being answered. `expires` is optional, a date like `2026-12-31`. The body is at most 8192 bytes. Text that looks like a secret (a token prefix, or a 32-character run mixing upper case, lower case and digits outside a URL path) is refused, not saved.

Before every request wd is shown an index built from the files: a status line (count, size, expired count, changes since the last tidy) and one line per unexpired memory, newest first, at most 200 lines and 25 KB. An expired memory drops out of the index and its file stays until the tidy. Memory text is shown to wd as data; only `owner` lines are standing orders.

wd's tools: `memory_save` (`name`, `description`, `body`, `source`, optional `expires`; the same name overwrites), `memory_forget` (`name`), `memory_read` (`name`, the full file) and `memory_list` (every memory, expired included). A refusal comes back as a tool error naming the problem. The owner says `nhớ ...` on Telegram to have wd save something and `quên ...` to have it forget.

On first start wd creates the routine `memory-tidy` (cron `0 3 * * *`, ops conversation). When 5 or more memory changes have happened since the last tidy, the routine runs: wd forgets expired memories, forgets one of two that say the same thing, corrects the wrong one of two that contradict, shortens descriptions over one line, adds no facts, and answers one line saying what it changed. Below 5 changes the routine moves to its next time and inserts no row. Running the tidy resets the count, and changes the tidy itself makes do not count. Once `memory-tidy` is removed or changed, wd never adds it again.

The owner reads and removes memories from a shell, while wd runs:

```sh
wd memory list
wd memory show <name>
wd memory forget <name>
```

`list` prints a JSON array of `name`, `description`, `source`, `updated`, `expires` and `expired`; `show` prints one JSON object, the memory with its body; `forget` deletes the file and prints `{"status":"ok","forgotten":"<name>"}`. `show` and `forget` exit non-zero when the memory is absent. These verbs open only `<WD_HOME>/memory/`, never `spool.db` or `pi.sqlite`, and `forget` does not change the count of changes since the last tidy.

## Answer the daemon's wake: `wd agent`

The daemon wakes wd by running `[openclaw] cli` with the OpenClaw argv. Point it at this package's CLI and keep `agent_id` set, because the wake and the heartbeat stay off while it is empty:

```toml
[openclaw]
cli = "node /abs/path/to/integrations/wd/src/cli.ts"
agent_id = "wd"
```

`wd agent --agent <id> --message <frame> [--deliver --channel telegram] --json [--reply-to <to>]` takes the frame, inserts one spool row and waits for that row's run to end. A finished run prints `{"status":"ok"}` and exits 0; a failed run or a wait past `WD_AGENT_WAIT_SECS` (default 840, under the daemon's 900) prints `{"status":"error",...}` and exits non-zero, so the daemon retries and dead-letters as before. A frame without a `[waggledance#<corr> #<seq>]` tag exits non-zero and never opens the spool. `--deliver --channel telegram` makes the answer go to the owner; any other call runs silent in the ops conversation. The command never opens `pi.sqlite`; it needs the same `WD_HOME` as the unit (default `~/.waggledance/wd`), so set it in the daemon's environment if the unit uses another.

## Hand work in: `wd submit`

```sh
echo "text" | wd submit --key <key> --source <main|board> [--deliver] [--wait]
```

The text comes from stdin. It inserts one spool row (the key is unique, a repeat is a no-op) in the ops conversation, or the owner conversation with `--deliver`, and prints `{"status":"queued"}`. With `--wait` it waits like `wd agent` and prints the answer text. `npm install` links it as `wd` through `bin`; without that, run `node src/cli.ts submit ...`.

## See why wd is quiet: `wd status`

```sh
wd status [--json]
```

Read-only. It needs only `WD_HOME`, opens `spool.db` read-only, never opens `pi.sqlite`, changes no wd data and leaves `spool.db` byte-identical; when wd is stopped, SQLite may create the `spool.db-shm` and `spool.db-wal` companions. It prints whether the process holds `wd.lock`, the model in use (`WD_MODEL` from the environment or the env file, else the default), the open outage with its cause and expected end or `outage: none`, each stored login's provider and expiry (never a token), spool rows counted by source and status, the number of waiting wakes and routines with the next due time and its entry (zero when `spool.db` has no schedule tables yet), the number of children working and of stops waiting for wd to apply (zero when `spool.db` has no `children` table yet), the memory count, the expired count, the changes since the last tidy and the time and answer of the newest `memory-tidy` row (`never` before the first), the newest five failed rows with their key and reason, and the rows whose Telegram send died. It reads the `memory/` folder without creating it. `--json` prints the same as one JSON object. It exits non-zero when `WD_HOME` holds no `spool.db`.

## When the model cannot answer

When a run fails because the model cannot answer (usage limit, refused model, missing or expired login, provider down), wd sends the owner one plain Vietnamese line naming the cause and, when known, when it expects to answer again, and one more line when it answers again. During a usage limit with a known reset time wd holds its spool rows and resumes at that time. `wd status` shows the same outage.

## One poller per bot

Telegram allows one `getUpdates` consumer per bot. The real wd bot must not be polled by this process while OpenClaw still polls it. Prove wd on a throwaway bot or on the fake in the tests until the cutover stops OpenClaw's wd. The owner's single walk that stops OpenClaw's wd and starts this one is [CUTOVER.md](CUTOVER.md).

## Tests

```sh
npm --prefix integrations/wd test
```

Runs `node --test` against a fake Telegram HTTP server and a faux model. No network and no real secrets.

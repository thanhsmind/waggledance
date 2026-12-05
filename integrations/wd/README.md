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

Optional settings, from the environment or the same file: `WD_HOME` (state directory), `WD_MODEL` (`provider/model`, default `openai-codex/gpt-6.1-sol`), `OPENAI_API_KEY` (a fallback for the `openai` provider only; the default model uses the ChatGPT login below), `WD_TELEGRAM_API` (Telegram base URL, for a fake in tests).

wd runs on the owner's ChatGPT subscription. Run `wd login` once in a terminal: it prints a sign-in URL or device code, takes the answer you type, and stores the credential in `auth.json` under `WD_HOME` (mode 600, never in the repo). wd refreshes it by itself. `wd login --provider <id>` signs in another provider. This is wd's own login, separate from pi or Codex CLI: never copy their `auth.json`, because a refresh by one tool invalidates the other's copy. With no credential and no `OPENAI_API_KEY`, wd exits 2 with `wd: no credential for <provider>: run wd login`.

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
- `spool.db`: the host spool (SQLite, WAL). Every outside caller reaches wd by inserting a row here and never touches the Pi store. Rows are keyed by a unique `key`; inserting a key twice leaves one row. wd drains rows in insert order and submits each with request id `<key>#<attempt>`, so a restart never runs a row twice. A row stores `source`, `text`, `deliver` (whether the answer goes to the owner), `conversation` (`owner` or `ops`), `attempt`, `status` (`pending`, `running`, `done`, `failed`) and `result`.
- `spool.db` also holds the `outbox` table (one row per Telegram part sent, keyed by submission id and part index) and the stored Telegram offset.

## Behavior

- Telegram text updates from `WD_OWNER_CHAT_ID` become spool rows `tg-<update_id>` in the owner conversation. Every other chat is ignored, and updates with no text are skipped. The offset is stored only after the row is inserted, so a crash in between replays the update into the same key and it runs once.
- A finished answer of a row with `deliver` on goes to the owner as plain text, split at 4096 characters, with a typing indicator while the run goes. A failed send retries and is marked dead after 5 tries with one log line. A row with `deliver` off sends nothing.
- Telegram has no idempotent send. A crash between Telegram's ok and the outbox write can repeat one message part; that window is accepted.
- Compaction is set explicitly in `src/harness.ts`. The ops conversation takes rows whose answers never reach the owner.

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

Read-only. It needs only `WD_HOME`, opens `spool.db` read-only, never opens `pi.sqlite`, changes no wd data and leaves `spool.db` byte-identical; when wd is stopped, SQLite may create the `spool.db-shm` and `spool.db-wal` companions. It prints whether the process holds `wd.lock`, the model in use (`WD_MODEL` from the environment or the env file, else the default), the open outage with its cause and expected end or `outage: none`, each stored login's provider and expiry (never a token), spool rows counted by source and status, the newest five failed rows with their key and reason, and the rows whose Telegram send died. `--json` prints the same as one JSON object. It exits non-zero when `WD_HOME` holds no `spool.db`.

## When the model cannot answer

When a run fails because the model cannot answer (usage limit, refused model, missing or expired login, provider down), wd sends the owner one plain Vietnamese line naming the cause and, when known, when it expects to answer again, and one more line when it answers again. During a usage limit with a known reset time wd holds its spool rows and resumes at that time. `wd status` shows the same outage.

## One poller per bot

Telegram allows one `getUpdates` consumer per bot. The real wd bot must not be polled by this process while OpenClaw still polls it. Prove wd on a throwaway bot or on the fake in the tests until the cutover stops OpenClaw's wd. The owner's single walk that stops OpenClaw's wd and starts this one is [CUTOVER.md](CUTOVER.md).

## Tests

```sh
npm --prefix integrations/wd test
```

Runs `node --test` against a fake Telegram HTTP server and a faux model. No network and no real secrets.

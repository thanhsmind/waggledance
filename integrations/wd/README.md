# wd on Pi Durable

wd is the orchestrator that takes work from the owner and hands it to project leaders through waggledance. This package is wd's long-running process: a Pi Durable harness (`@earendil-works/pi-durable` 1.8.0, `@earendil-works/pi-ai` 1.8.0, both pinned exactly), a host spool that every outside caller writes into, and a Telegram chat with the owner. It has no tools yet; the waggledance tools come in a later cell.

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
| `OPENAI_API_KEY` | the OpenAI key |

A missing key stops wd with a non-zero exit and a line naming the key, never its value. No log line carries a secret.

Optional settings, from the environment or the same file: `WD_HOME` (state directory), `WD_MODEL` (`provider/model`, default `openai/gpt-6-astra`), `WD_TELEGRAM_API` (Telegram base URL, for a fake in tests).

As a service, copy `wd.service` to `~/.config/systemd/user/`, adjust `WorkingDirectory`, create `~/.config/waggledance/wd.service.env` with `WD_ENV_FILE=<path to your env file>`, then `systemctl --user enable --now wd`. The unit restarts wd on failure.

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

## One poller per bot

Telegram allows one `getUpdates` consumer per bot. The real wd bot must not be polled by this process while OpenClaw still polls it. Prove wd on a throwaway bot or on the fake in the tests until the cutover stops OpenClaw's wd.

## Tests

```sh
npm --prefix integrations/wd test
```

Runs `node --test` against a fake Telegram HTTP server and a faux model. No network and no real secrets.

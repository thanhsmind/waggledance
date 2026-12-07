# Cutover: move wd from OpenClaw to Pi Durable

You walk this once, in one sitting, in one shell. The switch is direct (D10) and wd keeps no OpenClaw fallback (D11): the old wd is gone at step 4, the new wd takes Telegram at step 7, the daemon's reports at step 8 and the board at step 9. Do steps 4 to 9 back to back: removing wd from OpenClaw and flipping the agent-works switch are one sitting, never two.

Every step gives its commands and a **Check** that proves it. Do not go on until the check holds. Values in `<angle brackets>` are yours to fill. No secret appears in this file; keys are named, values never. Never `cat`, `grep` or `diff` `openclaw.json` or the secrets file `wd.env` in a terminal, because they hold the bot token and the old API key.

Set two paths first and adjust them to your host:

```sh
export WD_REPO=$HOME/waggledance
export OPENCLAW_HOME=$HOME/aicoworker/openclaw
```

`WD_REPO` is your waggledance checkout on main; `wd.service` assumes `$HOME/waggledance`. `OPENCLAW_HOME` is `[openclaw] home` in `~/.waggledance/config.toml`, `~/aicoworker/openclaw` when that key is absent. The checkout path must contain no space, because the daemon splits `[openclaw] cli` on whitespace.

## 1. Preconditions

```sh
git -C "$WD_REPO" branch --show-current
test -f "$WD_REPO/integrations/wd/CUTOVER.md" && echo on-main
node --version
npm --prefix "$WD_REPO/integrations/wd" ci
npm --prefix "$WD_REPO/integrations/wd" test; echo "exit $?"
```

**Check:** the branch is `main`; `on-main` prints (this file exists on main, so the feature is merged); Node is v22.19.0 or newer; the test summary shows `fail 0`, and the last line is `exit 0`.

Then have the agent-works leader's hand-back in front of you. **Check:** it says the switch that sends main and the board to wd (through `wd submit`) is in place, names how to flip it, and its state is off. This runbook does not define that switch.

Last, check the board. The new wd keeps the token file `~/.config/work-gogl-be/agents/wd.token` where it is and reads it on every board call. Never `cat` or copy that file; the tests below read only its size.

```sh
test -s ~/.config/work-gogl-be/agents/wd.token && echo token-present
curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8790/api/v1/me; echo
```

**Check:** `token-present` prints, and the status is `401`: the board is up and refuses a call with no token, which is expected. `000` means nothing answers on that address: start the board before you go on. If your board is not at `http://127.0.0.1:8790`, use its address here and set `TASKBOARD_URL` to it in step 6.

## 2. List what the new wd will not remember

The new wd starts with no memory and no chat history (D8). Write down what is open now.

```sh
waggledance runs --limit 20
sqlite3 -readonly ~/.waggledance/registry.db "SELECT corr, project_id, origin, created_at FROM tasks WHERE state = 'open' ORDER BY created_at"
sqlite3 -readonly ~/.waggledance/registry.db "SELECT seq, corr, project_id, kind, attempts FROM inbox WHERE recipient = 'wd' AND acked_at IS NULL AND dead_at IS NULL ORDER BY seq"
```

`~/.waggledance` is the daemon's data directory. The first query lists dispatched runs, the second the open wd tasks, the third the reports waiting for wd.

**Check:** you hold a list of open tasks with corr, project and what you asked of each. Leaders keep their tasks and the daemon keeps tracking them, but the new wd learns of a task only when a frame about it arrives, with no conversation behind it. Waiting reports run on the new wd once step 8 is done. Finish or accept what you can through the old wd before step 4.

## 3. Back up the OpenClaw configuration

```sh
rg -n '^\s*(home|agent_id)\s*=' ~/.waggledance/config.toml
install -d -m 700 ~/.waggledance/backups
install -m 600 "$OPENCLAW_HOME/openclaw.json" ~/.waggledance/backups/openclaw.json.pre-wd-cutover
cmp "$OPENCLAW_HOME/openclaw.json" ~/.waggledance/backups/openclaw.json.pre-wd-cutover && echo same
jq -c '[.agents.list[].id]' ~/.waggledance/backups/openclaw.json.pre-wd-cutover
```

**Check:** `same` prints, and the id list includes wd's id, the `agent_id` the first command printed. The backup is where you read the three values for step 6, because step 4 removes them from the live file. It is also the undo for a mistaken edit to another agent's entry; it is not a way to bring wd back to OpenClaw (D11).

## 4. Stop OpenClaw's wd, and only wd

In an editor, open `$OPENCLAW_HOME/openclaw.json` and remove or disable, for the wd agent only:

- the wd entry in `agents.list`, the one whose `id` is `agent_id`;
- the wd Telegram account and any binding that routes the wd bot to wd.

Change nothing that belongs to main or any other agent.

```sh
jq empty "$OPENCLAW_HOME/openclaw.json" && echo valid-json
jq -c '[.agents.list[].id]' "$OPENCLAW_HOME/openclaw.json"
```

**Check:** `valid-json` prints, and the id list is the backup's list minus wd's id.

**Do NOT run `waggledance setup openclaw --remove`.** It does more than remove wd: `openclaw_remove` in `crates/waggledance/src/setup.rs` also removes every `bee-*` skill that setup installed in OpenClaw's global skills (`$OPENCLAW_HOME/skills`, each one carrying a `VERSION` file), which main uses, deletes the hook token, and restores `openclaw.json` from the newest `openclaw.json.bak-<n>` backup, which would undo your edit. Edit the file by hand as above.

Restart the OpenClaw gateway the way you normally do (setup never restarts it for you), then:

```sh
ps -eo pid,lstart,comm | rg openclaw-gatewa
```

**Check:** the gateway shows a start time after your edit. Send main a message on its own Telegram chat; main answers. Do not message the wd bot yet: Telegram holds the message and the new wd answers it when it starts.

From here to step 8 the daemon still wakes OpenClaw for `agent_id`, and OpenClaw no longer has that agent. A report woken in that gap fails and is retried; after 5 failures the inbox row is dead-lettered and not revived. What OpenClaw does with a wake for a removed agent is not specified here. From here to step 9 the board does the same: until the flip it still wakes the old wd. Go straight on, and do not stop between step 4 and step 9.

## 5. Check the wd bot has no webhook

The new wd long-polls (`getUpdates`), which Telegram refuses while a webhook is set. Enter the bot token without echo so it stays out of your history and the process list:

```sh
read -rs WD_BOT_TOKEN
curl -sS -K - <<<"url = \"https://api.telegram.org/bot${WD_BOT_TOKEN}/getWebhookInfo\"" | jq '{ok, has_webhook: (.result.url != ""), pending: .result.pending_update_count}'
```

**Check:** `ok` is `true` and `has_webhook` is `false`. If it is `true`, delete the webhook (pending updates are kept) and check again:

```sh
curl -sS -K - <<<"url = \"https://api.telegram.org/bot${WD_BOT_TOKEN}/deleteWebhook\"" | jq '{ok}'
curl -sS -K - <<<"url = \"https://api.telegram.org/bot${WD_BOT_TOKEN}/getWebhookInfo\"" | jq '{ok, has_webhook: (.result.url != "")}'
unset WD_BOT_TOKEN
```

## 6. Write wd's env file outside the repo and point the unit at it

Create the secrets file empty and mode 600, then fill it in your editor:

```sh
install -d -m 700 ~/.config/waggledance
install -m 600 /dev/null ~/.config/waggledance/wd.env
"${EDITOR:-nano}" ~/.config/waggledance/wd.env
```

Put these two keys in it, one `KEY=value` per line, each value copied from the OpenClaw wd configuration in the step 3 backup (D12). Open the backup in an editor; do not print it.

```text
WD_TELEGRAM_TOKEN=
WD_OWNER_CHAT_ID=
```

`WD_OWNER_CHAT_ID` is your chat with the wd bot; `[openclaw] telegram_to` in `config.toml` holds a chat id when set, so make sure they agree. wd runs `hive/deepseek-ai/DeepSeek-V4.1-Flash-1017` on TheHive by default: add `HIVE_API_KEY=<your Hive key>` to this file. To use your ChatGPT subscription instead, set `WD_MODEL=openai-codex/gpt-6.1-sol` and follow the login step. `OPENAI_API_KEY` is only an optional fallback for `WD_MODEL=openai/gpt-6-astra`; add it to this file only if you choose that. wd refuses an env file inside the repo, and `~/.config` is outside it.

Point the unit at the file. `wd.service` reads `~/.config/waggledance/wd.service.env`, which names the secrets file; systemd does not expand `~` or `$HOME` there, so the path must be absolute:

```sh
printf 'WD_ENV_FILE=%s\n' "$HOME/.config/waggledance/wd.env" > ~/.config/waggledance/wd.service.env
```

**Check:**

```sh
rg -c '^(WD_TELEGRAM_TOKEN|WD_OWNER_CHAT_ID)=.+' ~/.config/waggledance/wd.env
stat -c '%a' ~/.config/waggledance/wd.env
cat ~/.config/waggledance/wd.service.env
```

The count is `2`, the mode is `600`, and the last file shows only the one path. wd keeps its state in `~/.waggledance/wd/` by default; leave `WD_HOME` unset unless you have a reason, and if you set it, set it in the daemon's environment too.

The board needs no key in this file: the token stays in `~/.config/work-gogl-be/agents/wd.token`, and wd reads it from there. Add `TASKBOARD_URL=<board address>` to the file only when the board is not at `http://127.0.0.1:8790`. `TASKBOARD_AGENT=wd` is already in `wd.service` as an `Environment=` line, so there is nothing to set for it. It belongs in the unit because the unit's environment is what wd's process sees, while wd parses this file only for the keys it knows.

## 6b. Log wd in to ChatGPT, once

wd bills `gpt-6.1-sol` to your ChatGPT subscription. Sign in with wd's own login, in a terminal, not through the unit:

```sh
WD_HOME=~/.waggledance/wd wd login
```

If `wd` is not on your `PATH`, run `node --experimental-strip-types --no-warnings "$WD_REPO/integrations/wd/src/cli.ts" login` instead, with the same `WD_HOME` as the unit (leave it out of both when the unit leaves it unset). It prints a sign-in URL or a device code; follow it in a browser, then paste back what it asks for. It prints no token. This is a separate login from pi and Codex CLI. **Never copy their `auth.json` into wd's home**: the ChatGPT refresh token rotates, so a refresh by one tool invalidates the other's copy and both stop working.

```sh
stat -c '%a' ~/.waggledance/wd/auth.json
```

**Check:** the login ends with `{"status":"ok","provider":"openai-codex"}` and the mode is `600`. wd refreshes the credential by itself from then on; log in again only if the journal shows `wd: no credential for openai-codex: run wd login` or a model refusal that names the login.

## 7. Install and start the unit, then read its journal

```sh
install -D -m 644 "$WD_REPO/integrations/wd/wd.service" ~/.config/systemd/user/wd.service
systemctl --user daemon-reload
systemctl --user show wd.service -p WorkingDirectory -p EnvironmentFiles -p Environment
systemctl --user enable --now wd.service
systemctl --user is-active wd.service
journalctl --user -u wd.service -n 30 --no-pager
loginctl show-user "$USER" -p Linger
ls ~/.waggledance/wd
journalctl --user -u wd.service --no-pager | rg 'board is not configured'; echo "exit $?"
```

**Check:** `WorkingDirectory` is `$WD_REPO/integrations/wd`, `EnvironmentFiles` names `~/.config/waggledance/wd.service.env` and `Environment` shows `TASKBOARD_AGENT=wd` (if your checkout is not `$HOME/waggledance`, edit the installed unit, run `daemon-reload` and `show` again before you go on); `is-active` prints `active`; the journal shows `wd started` and no `telegram poll error`, `wd: missing required key <NAME>` or `wd: no credential for openai-codex: run wd login` line; `Linger=yes` (otherwise `loginctl enable-linger "$USER"`, or wd stops when you log out); `ls` shows `pi.sqlite`, `spool.db` and `wd.lock`; the last command prints nothing and `exit 1`, so the journal has no `board is not configured`.

wd does not touch the board at start: it reads the token only when a board tool runs or when it posts a late board chat answer, and a new spool holds no late answer, so that last line cannot fail yet. Only a late answer writes a board error to the journal, as `late board answer failed: row <key>: <error>`; a board tool's error goes into wd's reply. The real proof of the board path is live check 5 in step 10.

If the journal says Telegram reports a conflict (typically `Conflict: terminated by other getUpdates request`), something else still polls the wd bot: go back to step 4. If the unit fails to exec `node`, the unit's `PATH` lacks it: put the absolute path from `command -v node` in place of `/usr/bin/env node` in the installed unit. A missing key or a missing login makes wd exit 2 naming it; fix it (the file, or `wd login`) and the unit retries every 5 seconds.

## 8. Point the daemon's wake at wd

Edit the daemon config:

```sh
waggledance config edit
```

In `[openclaw]`, set `cli` to the line this prints, and leave `agent_id` and `telegram_to` as they are (the wake and the heartbeat stay off while `agent_id` is empty):

```sh
printf 'cli = "node --experimental-strip-types --no-warnings %s/integrations/wd/src/cli.ts"\n' "$WD_REPO"
```

Run the exact command the daemon will run, with a frame that has no tag. It never opens the spool:

```sh
node --experimental-strip-types --no-warnings "$WD_REPO/integrations/wd/src/cli.ts" agent --agent wd --message 'cutover probe' --json; echo "exit $?"
```

**Check:** it prints `{"status":"error",...}` naming the missing `[waggledance#<corr> #<seq>]` tag and `exit 1`. That proves the command and its Node work.

Restart the daemon and check it:

```sh
waggledance restart
waggledance status
waggledance doctor
rg -n '^\s*(cli|agent_id)\s*=' ~/.waggledance/config.toml
```

**Check:** `restart` prints `Started daemon (pid <n>).`; `status` shows `running: pid <n>` with the same pid; `doctor` shows `[✓]` on its `daemon` line, and on its `service` line when the daemon runs as a systemd unit (run it without `--fix`; its other lines are not part of this cutover); the config shows `cli` pointing at `cli.ts` and `agent_id` still set.

Then check what the gap cost and that waiting reports reached wd:

```sh
sqlite3 -readonly ~/.waggledance/registry.db "SELECT seq, corr, kind, attempts, dead_at FROM inbox WHERE recipient = 'wd' AND dead_at IS NOT NULL ORDER BY dead_at DESC LIMIT 5"
sqlite3 -readonly ~/.waggledance/wd/spool.db "SELECT key, source, deliver, status FROM spool ORDER BY seq DESC LIMIT 5"
```

**Check:** no row has a `dead_at` later than the moment you started step 4. A dead row is not revived: read that report with `waggledance runs show <run id>` and tell the new wd yourself. Waiting reports show up as spool rows with source `wake` and end `done`.

## 9. Flip the agent-works switch

Flip it exactly as the agent-works leader's hand-back says. This runbook changes nothing in agent-works.

**Check:** make one board update in agent-works, then run:

```sh
sqlite3 -readonly ~/.waggledance/wd/spool.db "SELECT key, source, deliver, status FROM spool WHERE source IN ('main', 'board') ORDER BY seq DESC LIMIT 5"
```

A new row with source `board` or `main` appears, `deliver` is `0` unless that caller passed `--deliver`, and `status` reaches `done`.

Then move OpenClaw's `wd.acw-key` out of the agents folder. The new wd does not use it. The move keeps it in the backup folder from step 3, and `wd.token` stays where it is:

```sh
install -d -m 700 ~/.waggledance/backups
mv -n ~/.config/work-gogl-be/agents/wd.acw-key ~/.waggledance/backups/wd.acw-key.pre-wd-cutover
test ! -e ~/.config/work-gogl-be/agents/wd.acw-key && test -f ~/.waggledance/backups/wd.acw-key.pre-wd-cutover && echo moved
test -s ~/.config/work-gogl-be/agents/wd.token && echo token-present
```

**Check:** `moved` and `token-present` both print. Never `cat` either file. If `moved` does not print, find where the key is before you go on, and do not touch `wd.token`: when `mv` says `cannot stat`, the key was not in that folder; when `mv` says nothing, a backup of that name already exists and the key is still in the agents folder.

## 10. Live checks

Run all five; each is a real round trip.

1. **Reply on the model.** Message the wd bot in Vietnamese, for example `Chào wd, bạn nhận được tin này chứ?`. **Check:** a Vietnamese reply arrives within a minute, and this prints nothing and exits 1:

   ```sh
   journalctl --user -u wd.service --since '-10 min' --no-pager | rg 'run failed|submit error|run wait error'
   ```

   The model is `hive/deepseek-ai/DeepSeek-V4.1-Flash-1017` unless `WD_MODEL` is set in the env file; with `openai-codex/...` it runs on your ChatGPT subscription instead. A model access refusal shows in the journal as `run failed:` and no reply comes. Fixing it means your subscription must cover `gpt-6.1-sol`; changing the model is your call, because D13 locks the default model. wd also sends one Telegram line naming the cause, and `wd status` prints the open outage, so run it first to see why wd is quiet.

2. **Hand-off and result.** Ask wd, in Vietnamese, to hand a small read-only task to a leader, for example `Giao cho project <project id> đọc README rồi báo lại một câu` (`waggledance projects` lists the ids). **Check:** `waggledance runs --project <project id> --limit 3` shows one new run for it, and when the leader finishes, the result reaches Telegram as Done, Proof, Left, Where.

3. **Restart mid-run.** Send another small hand-off. As soon as the typing indicator shows, run:

   ```sh
   systemctl --user restart wd.service
   ```

   **Check:** after it settles, `waggledance runs --project <project id> --limit 5` shows one run for that task, not two; Telegram shows each message once; the journal has no `possible duplicate:` line (one means a message part may have repeated in the crash window the plan accepts); and this shows that update's row once, `done`, attempt `1`:

   ```sh
   sqlite3 -readonly ~/.waggledance/wd/spool.db "SELECT key, status, attempt FROM spool WHERE key LIKE 'tg-%' ORDER BY seq DESC LIMIT 3"
   ```

4. **A board update stays out of the chat.** Hand wd a board row by hand:

   ```sh
   echo "Bảng việc thử: không có việc nào cần xử lý." | node --experimental-strip-types --no-warnings "$WD_REPO/integrations/wd/src/cli.ts" submit --key cutover-board-1 --source board --wait
   sqlite3 -readonly ~/.waggledance/wd/spool.db "SELECT key, source, deliver, status FROM spool WHERE key = 'cutover-board-1'"
   ```

   **Check:** the row shows `deliver` `0` and `done`, and no message arrives in the wd chat. A real board update from agent-works (step 9) or from the daemon's heartbeat shows the same: a silent spool row, nothing on Telegram.

5. **A board tool answers.** Message the wd bot in Vietnamese and ask it to look itself up on the board, for example `Bảng việc: bạn đang đăng nhập bảng bằng tên nào?`. wd runs its `board_me` tool, which calls `GET /api/v1/me` with the token. **Check:** the reply names wd's board member. wd's board tools write nothing to the journal, so the reply is the only evidence. A reply that says `board is not configured` means wd found no token: check `test -s ~/.config/work-gogl-be/agents/wd.token`, and `TASKBOARD_TOKEN_FILE` if you set it. A reply that quotes `401:` or `403:` means the board refused the token: take that to the agent-works leader.

## 11. What failure means

- **No fallback (D11).** If wd fails, wd is down until you fix it. Do not put wd back on OpenClaw and do not run `waggledance setup openclaw --remove`. main and every other OpenClaw agent keep running.
- **The daemon.** Each wake runs `wd agent` once per inbox row. If it exits non-zero, the daemon waits 30 seconds and tries again; after 5 failed tries it dead-letters the row, logs one warning with its seq, and does not revive it. A failed model run fails at once, so a broken key or model dead-letters rows in a few minutes. While the unit is down, `wd agent` waits up to 840 seconds per try before it exits non-zero.
- **The spool.** A row `wd agent` or `wd submit` already put in `spool.db` stays there. It runs when wd comes back, even if the daemon dead-lettered its inbox row meanwhile. Telegram keeps updates for a bot that is not polling, for up to 24 hours, and the new wd reads them when it starts.
- **The board.** If the board is down or refuses wd's token, wd stays up and answers on Telegram; only its board tools fail. Once the board or the token is fixed, wd needs no restart, because it reads the token file on every call.
- **Where to look.** `wd status` first: the process, the model, the open outage and its expected end, the logins' expiry, spool rows by status and the newest failures; it changes no wd data, though SQLite may create `spool.db-shm` and `spool.db-wal` when wd is stopped. Then `journalctl --user -u wd.service -n 100 --no-pager` for wd, `waggledance status` for the daemon, and the two `sqlite3 -readonly` queries from step 8 for dead inbox rows and spool rows. After a fix, `systemctl --user restart wd.service`.

## Not part of this cutover

These are agent-works follow-ups. They are not waggledance steps, and nothing above waits for them. Hand them to the agent-works leader.

- Its instructions check, `check.mjs`, still expects `workspace-wd`, a folder the new wd does not have.
- Its `5 phút` wording and its chat timeout wording were written for the OpenClaw wd and need a look against the new one.

wd's usage rows on the Usage page are not carried yet. It is a backlog item (PBI p-d7a48d94) and not part of this cutover.

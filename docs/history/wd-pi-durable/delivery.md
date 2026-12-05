# Delivery: wd on Pi Durable

Feature `wd-pi-durable`, branch `wt/wd-pi-durable`. Plan: `plan.md`; locked decisions: `CONTEXT.md` (D1-D13). Knowledge: `docs/knowledge/patterns/wd-pi-durable-runtime.md` (new) and `docs/knowledge/patterns/wd-direct-leader.md` (now says wd runs on Pi Durable).

## What shipped

wd is a long-running TypeScript agent in `integrations/wd` on Pi Durable 1.8.0 and `gpt-6-astra`. The owner chats with it on the existing wd Telegram bot. Every outside caller reaches it through a host spool; the daemon's wake reaches it through `wd agent`. The Rust daemon is unchanged. No code in this feature touches the Pi store from a second process.

### Slice 1 - the process, its tools, their tests

| Cell | What | Commits |
|---|---|---|
| wdp-1 | Pi Durable harness, spool, outbox, Telegram in and out; possible-duplicate log, bounded WAL-open retry, pi-schema 1.8.0 pin | `20b74dc`, `535e74e` |
| wdp-2 | Restart, spool and send guarantees as tests; fresh-spool two-process open race (red 8/15 "database is locked" before the retry, green 15/15 after) | `5f27788`, `1b59260` |
| wdp-3 | The eight waggledance tools (`projects`, `state`, `runs`, `handoff`, `reply`, `redo`, `accept`, `permit`) | `a7280bc` |
| wdp-4 | Five tool tests against the real `waggledance` binary in a scratch HOME, each red against a stub first | `7704cea` |

### Slice 2 - the wake

| Cell | What | Commits |
|---|---|---|
| wdp-5 | `wd agent` (answers the daemon's wake, acks only after the run ends) and `wd submit` (main and board rows); negative `--reply-to` accepted | `ba3b351`, `9e4c27f` |
| wdp-6 | Wake path proven against a scratch-HOME daemon; the `-100777` group chat id case restored (red on `e6397bf` with parseArgs "ambiguous", green after) | `e6397bf`, `c7b7c17` |

### Slice 3 - the runbook

| Cell | What | Commits |
|---|---|---|
| wdp-7 | `integrations/wd/CUTOVER.md`, an 11-step checklist, linked from the README | `83c4b37` |
| wdp-8 | Every command, path, key and flag checked against the code; three factual errors fixed | `1094506` |

### Slice 4 - board duties

| Cell | What | Commits |
|---|---|---|
| wdp-9 | Board HTTP client, board tools, board rules in the prompt; a token read from its file joins the logger's redaction list | `b6a5bd1`, `bd8a63d` |
| wdp-10 | 13 board tests against a fake board, each mutation-checked | `ba95f93` |
| wdp-11 | A board chat answer that outlives its waiter is posted once to the board | `c798617` |
| wdp-12 | Late-answer tests against a held wd daemon and a fake board | `7df2cc9` |
| wdp-13 | Board steps in CUTOVER.md, board settings in the README, `TASKBOARD_AGENT=wd` in `wd.service` | `e74458a` |
| wdp-14 | Board steps checked against the code; two wrong facts fixed | `6d19058` |

## Proofs

- Cell-reported: `npm --prefix integrations/wd test` was 50/50 after wdp-2 and 88 after wdp-9, with the cells after them adding board, late-answer and wake tests. The cell reports are the source of those counts; this consolidation cell ran none of the wd tests.
- Live against the real binaries in a scratch HOME: the tool tests (wdp-4) and the wake test (wdp-6) run the real `waggledance` daemon and CLI; wdp-12 runs a held wd daemon.
- Each fix named above has its red result recorded in the cell that made it (the open race, the negative `--reply-to`).
- Not proven: any run against the owner's real bot, real OpenAI key or real board. D10 rules out a side-by-side period, so the first live run is the cutover itself.

## Accepted duplicate-send window

Telegram has no idempotent send. The outbox records a part after Telegram's ok, so a crash between the two can repeat one message part after restart. wd logs it as a possible duplicate. The plan narrowed this window and did not close it, and the owner accepted it at the gate. Nothing else can duplicate: a retried spool insert is a no-op, a retried submit returns the first submission, and a `handoff` rerun leaves one run.

Two smaller accepted guesses, both in the runtime pattern: a 6-hex `handoff` corr can collide across two calls in one project, and nothing stops the model from calling `reply` again after an interrupted result.

## What is left for the owner

1. Walk `integrations/wd/CUTOVER.md` from step 1 to step 11. Nothing in this feature performed the cutover. It is a direct cutover with no OpenClaw fallback (D10, D11), so step 3 (back up the OpenClaw configuration) comes before step 4 (stop OpenClaw's wd).
2. Do not run `setup openclaw --remove`: it also strips the `bee-*` skills main uses. The runbook carries a bold warning.
3. Put wd's env file outside the repo and supply the bot token, owner chat id and `OPENAI_API_KEY` yourself. No agent read or holds them (D12).
4. Confirm your OpenAI key can use `gpt-6-astra`. The catalog lists it; the first live run shows it, and the model id is a config value.
5. Hand the agent-works follow-ups to its leader (runbook, "Not part of this cutover"): its `check.mjs` still expects `workspace-wd`, and its `5 phút` and chat-timeout wording were written for the OpenClaw wd.
6. wdp-15, the parity test that fails when the runbook drifts from the code (`integrations/wd/test/docs.test.ts`), was admitted into the plan and is not part of this delivery. Until it lands, only the hand checks of wdp-8 and wdp-14 keep the runbook true.

## Backlog it spun off

- `p-d7a48d94`: wd's usage rows for the agent-works Usage page. The daemon serves no such route today, so the new wd does not feed that page.
- `p-7515f0a2`: daemon restart gaps. Reviving dead-lettered inbox rows is in the same out-of-scope bucket.

## Deviations worth knowing

- wdp-3 extended the runtime pattern rather than adding a concept of its own.
- wdp-4 changed the `package.json` test glob to `test/**/*.test.ts`, because the verify command ran nothing under `test/tools`.
- wdp-9 added `hide()` to the logger, because a file token is only known once the client reads it.
- wdp-11 abandons a row with one conditional insert into `meta` rather than new spool columns, because `CREATE TABLE IF NOT EXISTS` does not migrate an existing `spool.db`.
- wdp-13 put `TASKBOARD_AGENT` in `wd.service`, because `config.ts` does not export env-file keys to the process.

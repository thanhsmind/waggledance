# Delivery: wd outage notice and status

Feature `wd-outage-status`, branch `wt/wd-outage-status`. Plan: `plan.md`; locked decisions: `CONTEXT.md` (D1-D4). Knowledge: `docs/knowledge/patterns/wd-pi-durable-runtime.md` (extended, no new concept).

## What shipped

When wd's model cannot answer, wd tells the owner once on Telegram, in plain Vietnamese, naming the cause and when it expects to answer again, and says when it is back. Through a usage limit with a known reset time it holds its spool rows and resumes by itself. A new read-only `wd status` shows why wd is quiet. The default model is `openai-codex/gpt-6.1-sol` and the prompt names only tools wd has. The Rust daemon is unchanged.

| Cell | What | Decisions | Commit |
|---|---|---|---|
| wos-1 | Outage classifier, one owner line per outage kept as one `meta` record, back line, usage-limit hold; `wd agent` acks a held row once it is in the spool | D1, D2 | `9f8c540` |
| wos-2 | Classifier, notice-across-restarts, back-line and hold tests under `integrations/wd/test/outage/` | D1, D2 | `a17fa0e` |
| wos-3 | `wd status`, default model, prompt cleanup, README and CUTOVER | D3, D4 | `aa77b5c` |
| wos-5 | Knowledge consolidation and this record | | this commit |

## Proofs

- Fresh in this cell: `npm --prefix integrations/wd test` ran 124 tests, 124 pass, 0 fail.
- Cell-reported: wos-2 recorded the same 124/124 after the outage tests landed. The tests run on a fake Telegram server and a faux model.
- Not proven: any run against the owner's real bot, a real ChatGPT usage limit, or a real provider outage. The cause and the resume time come from matching pi-ai 1.8.0's message wording, because pi-durable hands the provider text over as a plain string; the tests feed that wording, not a live 429.

## What the owner checks live

1. Restart the wd unit on this build, then run `wd status`. It should show the lock held, model `openai-codex/gpt-6.1-sol`, no outage, each login with its expiry, and spool rows by status. No secret value should appear.
2. Wait for or provoke a real model failure and confirm one Telegram line arrives with the cause, then no second line, then one back line after the first success.
3. On a real usage limit, confirm the leader reports stay in the spool as pending and run at the resume time, and do not dead-letter in the daemon.
4. If the line shows a cause of "other" for a real failure, the provider wording changed; the classifier in `integrations/wd/src/outage.ts` needs that text.

## Accepted guesses

- A usage limit whose message carries no reset time keeps the fail path, with the owner line still sent.
- Cause and resume time hold only while pi-ai 1.8.0 keeps its wording.
- A read-only `wd status` can create the `-shm` and `-wal` side files of `spool.db` when they are absent; the database file stays unchanged.

## Deviations worth knowing

- wos-2 committed the first run's untracked tests unchanged after checking them against the action.
- wos-3 touched the `agent.ts` dispatch line, the `board.test.ts` needle list, two fixtures' model id and narrowed `readOutage`'s parameter type, because the new default and the CLI dispatch forced them.
- The stale `gpt-6-astra` default line in the runtime pattern was corrected here.

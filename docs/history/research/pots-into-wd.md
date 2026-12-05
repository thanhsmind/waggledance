# Research: what wd should take from Pots (pi-durable-bot)

## Bottom line

Settled. Take patterns, not code: Pots is Effect-based and about 3x wd's size, so whole-code reuse fits poorly; small pure files (routines.ts, outage.ts) can be copied under MIT with the licence header kept. Five candidates fit an orchestrator: outage and usage-limit handling, wd-side timers, a `wd status` command, Telegram inline buttons for permit/accept/redo, and a small expiring memory file. The multi-channel gateway, judge, helpers, computer use and self-editing persona do not fit wd's job or its locked decisions (D5, D1, D12).

Source: github.com/Crokily/pi-durable-bot at cc2ed45 (MIT), read only from a scratch clone. Gathered 2026-12-05 by a read-only worker (job-1796487316490-800776-1); the owner picks which candidates become features.

Next step: bee-shaping for the candidates the owner picks.

Read: Pots docs how-it-works, channels, models, memory, schedule, status, when-the-model-cannot-answer, pages, computer, helpers; Pots src anchors (outbox.ts, availability.ts, outage.ts, log.ts, telegram/index.ts, secret-page.ts, routines.ts, definition.ts, LICENSE). Not read in full: README.md, docs/development.md, docs/for-agents.md, most of src/cli and src/agent. wd: README, CONTEXT.md, pattern doc, src/app.ts, harness.ts, prompt.ts, telegram.ts, tools/index.ts, a grep of src and CUTOVER. Labels: L = Local (wd repo), U = Upstream (Pots), I = Inference.

Scale: Pots is a multi-channel gateway with a bot folder and children; the files I sized total about 8.7k lines (U). wd is about 2.5k lines with a single-owner Telegram chat and a spool (L). Pots appears Effect-based (I, from `Effect.gen` in outbox.ts:88), so code reuse is poor; patterns port well.

| # | Pots capability | Where in Pots | wd today | Fits wd? | Cost / how | Risk | Decision |
|---|---|---|---|---|---|---|---|
| 1 | Channel adapters + channel/place/thread/message/person model | channels.md; src/core/channel.ts:12-51 | partial: one Telegram text path, owner chat only (L telegram.ts:13-24) | no: D5 Telegram only, one owner | L; build nothing now | Large surface, Effect-coupled (I) | D5 |
| 2 | Telegram depth: inline buttons, callbacks, edits, reactions, 24h backfill | telegram/index.ts:107 UPDATES, :213 callback_query | partial: `allowed_updates:["message"]` only (L telegram.ts:85); offset stored after spool insert (L app.ts:267-269) | maybe: buttons for permit/accept | S-M, adapt pattern: callback_query + answerCallbackQuery, click becomes a spool row | Double tap; idempotent answer needed | D5 |
| 3 | Subscription login + model list | models.md; cli/login.ts | has: own `auth.json`, `wd login`, refresh under lock (L README Run it, auth.ts) | yes, already covered | none | none | 58376c1f |
| 4 | Model fallback / retry on provider error | availability.ts:16-27 (gaps 2s..5min, 24h give-up, 3 costly tries) | missing: `afterFailedRun:"continue"` only (L harness.ts:32); refusal logs `run failed:` and no reply (L CUTOVER.md:258) | yes: an always-on bot goes silent on a 429 | M, adapt pattern (not code); no second provider | pi-durable 1.8.0 behavior on 429 unverified (I) | 4862dab6 |
| 5 | Usage-limit handling "when the model cannot answer" | when-the-model-cannot-answer.md; core/outage.ts:7-51; availability.ts:86-92 | missing: owner sees nothing (L app.ts:206-209 logs only) | yes: owner needs "stuck until HH:MM" | M, adapt pattern: classify error, one Telegram line per outage, pause drain to Retry-After, resume on login change | Never post raw error text (U doc: can leak config) | 4862dab6 |
| 6 | Self-scheduled reminders / routines / timed wakes | schedule.md; gateway/routines.ts:142 nextAfter, :110 routineProblem; timers.ts | partial: board `create` has a self-reminder (L tools/board.ts:189); `cron` origin exists (L tools/index.ts:8); no wd-side timer | yes: chase a stale handoff | M, build on spool: timers table inserting spool rows (key = id + due); copy duration/cron parsing from routines.ts (MIT) | Missed times: Pots skips them (U), wd must choose | D1 |
| 7 | Long-term memory (md files, index, tidy, expiry) | memory.md; bot/memory.ts, agent/memory.ts (738 lines) | missing, on purpose at start (L CONTEXT.md D8, CUTOVER.md:41) | maybe: D8 bars carry-over, not a new memory | M, adapt pattern: one memory file + `remember` tool + expiry; skip tidy and extraction | Injection from board/leader text into memory (I) | D8 |
| 8 | Judge / wakeFrom / when-to-act, group chats | how-it-works.md; core/judge.ts; gateway/log.ts:234 | n/a: other chats dropped (L telegram.ts:15) | no: owner-only check already equals wakeFrom | none | Judge costs a model call per message | D5 |
| 9 | Burst grouping + steering a running agent | how-it-works.md (3s/20s group) | missing: each update is its own row/submission (L app.ts:228) | maybe | S-M, adapt: debounce same-chat rows in poll loop; steering needs pi-durable support (unverified) | Delays replies | D5 |
| 10 | Send idempotency per channel | gateway/outbox.ts:88-124 (sendId bound to first call, findSent recovery); channels.md says Telegram can send twice after a crash | partial: outbox by submission id + part index, window accepted (L README Behavior, pattern doc) | already equal on Telegram: Pots gets no extra Telegram guarantee (U) | none | none | none |
| 11 | Pages / links for human steps, buttons, forms | pages.md; pages/server.ts (545), store.ts | missing; board chat/comment carry decisions (L prompt.ts:26) | maybe, later | L: HTTP server + tunnel; defer | Public URL exposure | D12 |
| 12 | Secret entry by one-time link | pages.md; pages/secret-page.ts:56-75 | missing; secrets only from `WD_ENV_FILE` outside repo (L README Run it) | maybe: rotate tokens without a shell | M, adapt pattern only: one-time token, expiry, write env file mode 600 | Needs public page (row 11); highest-risk feature | D12 |
| 13 | Secret masking in tool output | computer.md "Known secrets are masked"; core/secrets.ts:11 | partial: log redaction incl. token hide at call time (L pattern doc; board.ts onToken); tool output to the model not masked (I) | yes | S, adapt: mask known values in `shown()` (L tools/index.ts:31) | Short values break text; Pots skips under 8 chars (U) | D12 |
| 14 | Multi-bot on one machine | how-it-works.md; bot/definition.ts:86,130 | has single: `WD_HOME` + `wd.lock` (L lock.ts, README) | no | none | none | none |
| 15 | Self-editing bot definition (AGENTS.md, responsibilities, notes, bot.json) | how-it-works.md file table; definition.ts:229 | missing: prompt is code (L prompt.ts:1) | no: board contract lives in prompt.ts (L pattern doc) | none | Prompt drift breaks contract | D9 |
| 16 | Status / health (`pots status`, trace) | status.md; cli/control.ts; cli/trace.ts; gateway/telemetry.ts | partial: journal + sqlite3 queries + `waggledance doctor` (L CUTOVER.md:209-232) | yes: no fallback exists (D11) | S-M, build `wd status` reading spool.db only: last rows, dead outbox, auth expiry, model-wait | Must not open pi.sqlite (L README) | D11 |
| 17 | Children / `task` tool | helpers.md; agent/children.ts (934) | missing; leaders are wd's helpers (L prompt.ts:1) | no: duplicates dispatch | none | Context bloat | D1 |
| 18 | Computer use, screen, Windows unlock | computer.md; agent/screen.ts, windows/lock.ts | missing | no | none | Desktop control, PIN storage | D12 |
| 19 | bash/read/write, codemode, MCP | computer.md; agent/codemode.ts, mcp.ts | partial: 8 waggledance tools + board tools only (L tools/index.ts:57-122) | no: keeps blast radius small | none | Shell on always-on bot | D1 |
| 20 | Prompt-cache warming | how-it-works.md; agent/warming.ts | missing | maybe: wd wakes are minutes apart; unclear on subscription route (I) | S: check pi `cacheWarming` first | Spends tokens | 4862dab6 |

## Top 5 for wd

1. Outage and usage-limit handling (rows 4-5): on a subscription a limit silences wd; one honest line and a pause to the reset time beats any feature.
2. wd-side timers (row 6): chase a handoff no leader answered; a spool-row insert fits the design.
3. `wd status` (row 16): with no fallback (D11), the owner needs one command for model wait, dead outbox rows and auth.
4. Inline buttons for permit/accept/redo (row 2): one tap answers a permission request.
5. Small expiring memory file (row 7): project aliases and owner rules; D8 only bars OpenClaw carry-over.

## Do NOT take

- Multi-channel gateway, judge, group wakeFrom, WhatsApp/WeChat/Teams/Feishu adapters: D5, one owner.
- Children and `task`: leaders already are the helpers.
- bash/screen/codemode, Windows unlock: more risk, no orchestrator need.
- Self-editing persona: the agent-works contract lives in `prompt.ts`.
- Public pages, tunnel and secret links until a real need: adds a public endpoint next to D12 token rules.
- Whole-codebase reuse: Effect-based and 3x bigger; copy small pure files (routines.ts, outage.ts) under MIT with the licence header kept.

## Flags

- Model name: brief says `openai-codex/gpt-6.1-sol`; wd code and docs say `openai-codex/gpt-6-astra` (L config.ts:24, README Run it, CUTOVER.md:127,258, CONTEXT.md D13). They disagree; owner to confirm.
- Pots default model is `openai/gpt-6.2-sol` (U definition.ts:82).
- wd prompt names `ask_user_question` and `show_adaptive_ui` (L prompt.ts:26) but wd registers no such tool (L tools/index.ts:57-122). Inference: stale, harmless.
- Not verified: pi-durable 1.8.0 handling of a 429 under `afterFailedRun:"continue"`; read spec before row 4.
- The read-only guard blocked some shell commands (command substitution, sed, cut, find), so Pots src/cli, src/agent/* and README.md were only sampled.

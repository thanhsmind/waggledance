---
artifact_contract: bee-plan/v2
mode: high-risk
---

# Plan: wd on Pi Durable

## Summary

wd becomes a long-running TypeScript agent in this repo, built on Pi Durable and GPT-6 Astra. The owner chats with it through the existing wd Telegram bot, and it hands work to project leaders through waggledance as today. The daemon's existing wake setting is pointed at the new wd, so the daemon's code does not change. A wake still counts as done only once wd has finished the turn, and a restart never hands a task out twice, never drops a leader's report, and never sends a board update to the owner's chat. main and the agent-works board are pointed at the new wd. OpenClaw keeps running main and everything else.

Mode: `high-risk` — 3 risk flags: external-systems (OpenAI, Telegram), public-contracts (the wake command line wd must answer), multi-domain (TypeScript agent, Rust daemon, agent-works). An external provider is a hard-gate flag.
Why this is the least workflow that protects the work: a direct cutover with no fallback (D10, D11) means every restart and duplicate guarantee has to be proven before the switch, not after.

Playbook: `.claude/skills/bee-planning/playbooks/feature/multi-phase-plan.md` ("plan this program, multi-phase plan").

## Requirements (from CONTEXT.md)

- D1: wd runs on Pi Durable. The daemon keeps dedupe, delivery, retries, heartbeat and the permission watcher in Rust, with no Pi Durable inside it.
- D2: Every wd duty moves, not only the hand-off role.
- D3: The wd that moves is the agent-works one. agent-works facts and changes go through its leader.
- D4: The code lives in this repo.
- D5: Telegram is the only user channel.
- D6: wd has its own Telegram chat with the owner.
- D7: main and the agent-works board reach the new wd; the agent-works side goes to its leader.
- D8: No memory or chat history is carried over.
- D9: Written from scratch; nothing ported from OpenClaw.
- D10: Direct cutover, no side-by-side period.
- D11: Only wd leaves OpenClaw. OpenClaw stays for main and the rest; no OpenClaw fallback for wd.
- D12: The existing wd bot is reused. No agent reads its token; the running wd loads it from a location the owner points it to.
- D13: The model is `gpt-6-astra` through the OpenAI API.

## Load-bearing claims

Labels are `read` (file opened at that line) or `ran` (command executed, output held). Evidence is a verbatim substring of the anchored line or output.

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | Pi Durable 1.8.0 is published and needs Node 22.19 or newer | ran | `npm view @earendil-works/pi-durable version engines` | `engines = { node: '>=22.19.0' }` |
| 2 | The host's Node meets that floor | ran | `node --version` | `v26.14.0` |
| 3 | pi-ai 1.8.0 ships `gpt-6-astra` on the OpenAI Responses API | ran | `python3 -c '…openai.json…'` over the unpacked `@earendil-works/pi-ai@1.8.0` tarball | `openai-responses chat:gpt-6-astra gpt-6-astra 272000` |
| 4 | A retried submit with the same `requestId` does not submit twice | ran | `rg -n 'returns the existing submission' README.md` in the unpacked `@earendil-works/pi-durable@1.8.0` tarball | `A retried submission with the same `requestId` returns the existing submission instead of submitting twice:` |
| 5 | A tool interrupted by a crash reruns only when declared replay-safe | ran | `rg -n 'reruns on reopen' README.md` in the unpacked `@earendil-works/pi-durable@1.8.0` tarball | `If the process dies mid-call, the tool reruns on reopen only when it is declared `replay: "safe"`` |
| 6 | Only one process may write a Pi Durable storage | ran | `rg -n 'One process writes a storage' README.md` in the unpacked `@earendil-works/pi-durable@1.8.0` tarball | `One process writes a storage at a time; there is no cross-process locking.` |
| 7 | The wake builds an OpenClaw-shaped argv in code | read | `crates/waggledance/src/wake.rs:141` | `pub fn report_argv(` |
| 8 | The wake acks a row only when the command's JSON says `status` ok | read | `crates/waggledance/src/wake.rs:210` | `if status != "ok" {` |
| 9 | Heartbeat and the permission watcher run only while the wake is enabled | read | `crates/waggledance/src/main.rs:255` | `.filter(\|e\| wake::enabled(e) && paseo::paseo_available(&e.config.paseo)),` |
| 10 | A dispatch with `WAGGLEDANCE_CALLER=wd` is recorded as caller `openclaw:wd` | read | `crates/waggledance/src/mcp.rs:1515` | `.or_else(\|\| (waggledance.as_deref() == Some("wd")).then(\|\| paseo::WD_CALLER.to_string()))` |
| 11 | That caller literal is a constant every wd path keys on | read | `crates/waggledance/src/paseo.rs:16` | `pub const WD_CALLER: &str = "openclaw:wd";` |
| 12 | A repeated hand-off with the same request id creates no second run | read | `crates/waggledance-core/src/repository.rs:183` | `ON CONFLICT(project_id,request_id) WHERE request_id IS NOT NULL DO NOTHING` |
| 13 | Today's wd tools reach the daemon by spawning `waggledance mcp` with `WAGGLEDANCE_CALLER=wd` | read | `integrations/openclaw/waggledance-orchestrator/bin/wd-bridge.py:53` | `WD_ENV = {"WAGGLEDANCE_CALLER": "wd"}` |
| 14 | The wake runs whatever command `[openclaw] cli` names, split on whitespace | read | `crates/waggledance/src/wake.rs:122` | `let words: Vec<String> = cfg.cli.split_whitespace().map(str::to_string).collect();` |
| 15 | The wake gives each turn up to 900 seconds | read | `crates/waggledance/src/wake.rs:22` | `const TURN_TIMEOUT: Duration = Duration::from_secs(900);` |
| 16 | An inbox seq can be reused after the newest rows are deleted, so seq alone is not a safe key | read | `crates/waggledance-core/src/repository.rs:1568` | `seq INTEGER PRIMARY KEY,` |
| 17 | Two processes inserting the same keys into one SQLite file through `node:sqlite` keep exactly one row per key, without lock errors | ran | `bash .bee/tmp/spoolprobe/run.sh` (2 processes × 2000 keys, WAL, `INSERT OR IGNORE`) | `rows 2000` |

## Discovery

- Read `docs/knowledge/patterns/wd-direct-leader.md` (the whole wd path), `docs/knowledge/patterns/origin-reply-routes.md` (the only generic command seam), and a coupling map of every OpenClaw literal in the daemon (gather report, 2026-12-05). The OpenClaw wake has about 15 tests in `wake.rs`, 2 in `main.rs`, 2 in `config.rs` and 7 setup tests in `setup.rs`; this plan changes none of them.
- Pi Durable: README and package unpacked under `.bee/tmp/npmcheck/`. No MCP client and no chat-bot example ship with it, so wd builds its own tools and its own Telegram loop. Outbound sends are not exactly-once in Pi Durable; the host has to dedupe them.
- agent-works inventory (run-9285d1437e1f3660): main and the board reach wd through the OpenClaw hook on `127.0.0.1:18789` or the AICoworker agent API on `:23338`. The routine runner and the Usage page also read OpenClaw state.
- `gpt-6.2-astra` also ships in pi-ai 1.8.0 at a lower list price (8 / 40 per million). D13 stands; the model id is a config value the owner can change later.
- The plan-step hat wave ran all five seats; facts-gaps spawned only on its third try and read the first draft, so its findings were checked against this one. Its synthesis is `docs/history/wd-pi-durable/reports/hat-wave.md`.

## Approach

**Recommended path.** Slice 1 builds the new wd as a standalone process: durable harness, Telegram in and out, a host spool every outside caller writes into, and all eight waggledance tools (D1, D2, D4, D5, D6, D8, D9, D12, D13). Slice 2 adds `wd agent`, which answers the daemon's existing wake command line through the spool, so `[openclaw] cli` can point at it with no daemon code change (D1, D2). Slice 3 reroutes main and the board through the agent-works leader (D3, D7), retires the OpenClaw wd setup, and cuts over (D10, D11).

- **One writer.** One systemd user unit runs wd and is the only process that opens the Pi Durable store in `~/.waggledance/wd/` (claim 6). Pi Durable and pi-ai are pinned to exactly 1.8.0 (claim 1). Secrets (bot token, owner chat id, `OPENAI_API_KEY`) come from an env file whose path the owner sets, outside the repo; no agent reads it (D12).
- **Spool.** Every outside caller (the wake, main, the board) inserts one row into a host SQLite spool, `~/.waggledance/wd/spool.db`, with `INSERT OR IGNORE` on a unique key (claim 17). The spool is not the Pi store. The unit drains it and calls `submit` with `requestId = <key>#<attempt>` (claim 4). A caller can insert while the unit is down; the row waits and runs when the unit comes back, so nothing is lost.
- **Keys.** Telegram: `tg-<update_id>`, offset advanced only after the submit commits. Wake: `inbox-<seq>-<first 12 hex of sha256(frame)>`, because a seq can be reused (claim 16); the seq and corr are parsed only from the first `[waggledance#<corr> #<seq>]` tag of the frame, and a frame with no such tag exits non-zero without touching the spool. main and board: a key the caller supplies.
- **Ack keeps today's meaning.** `wd agent` inserts the row, then waits for that row's run to end, up to 840 seconds (under the daemon's 900, claim 15). A finished run prints `{"status":"ok"}` (claim 8); a failed run or a timeout exits non-zero, so the daemon retries and dead-letters exactly as today. A retry after a failure resets the row and submits `#<attempt+1>`.
- **Delivery.** Each spool row stores whether its answer goes to the owner. Owner Telegram messages and wake rows carrying `--deliver --channel telegram` send; every other row (board, cron, session, silent) sends nothing to Telegram.
- **Outbound.** The unit sends a finished answer as plain text, split at 4,096 characters, with a typing indicator while a run is going. It records each send in a host outbox keyed by submission and part. A send fails five times, then is marked dead and logged. A crash between Telegram's ok and the outbox write can send one part twice; that window is accepted (Open Questions).
- **Conversations and cost.** Owner chat and Telegram-delivered reports share the owner conversation. Silent rows (board, progress without delivery) go to a separate ops conversation. Both set compaction explicitly (`reserveTokens`, `keepRecentTokens`, `backgroundTokens`) and record per-run usage (D13 rationale).
- **Tools.** `projects`, `state`, `runs`, `handoff`, `reply`, `redo`, `accept`, `permit`. Each spawns `waggledance mcp` with `WAGGLEDANCE_CALLER=wd` and `WAGGLEDANCE_ORIGIN`, as `wd-bridge.py` does (claim 13). `handoff` derives its corr from the tool call id in today's `t-<6 hex>` shape (a corr with `:` would skip the hand-off origin logic, `mcp.rs:1524`) and is replay-safe, because the daemon dedupes on request id (claim 12). `reply`, `redo` and `permit` are not replay-safe; `permit` always carries its `req_id`.
- **Voice.** wd writes to the owner in Vietnamese and reports a leader result as Done, Proof, Left, Where.
- The caller literal `openclaw:wd` and the `[openclaw]` section name stay as they are (claims 10, 11). The heartbeat keeps running because `agent_id` stays set (claim 9).

**Rejected alternatives.**
- Embed Pi Durable in the Rust daemon: TypeScript only, single writer, buys nothing the daemon lacks (D1).
- `wd agent` submits straight into the Pi store: a second writer on a single-writer store (claim 6); every hat seat flagged it.
- A local socket or HTTP endpoint into the unit: fails while the unit is down, so the daemon dead-letters reports after about 2.5 minutes; the spool keeps them.
- Ack on submit instead of turn end: a failed model run would silently lose the report, against CONTEXT's "never lose a request waiting on a leader".
- A new `[wd] wake_command` seam in Rust: `[openclaw] cli` already redirects the wake to any command (claim 14); a new seam would rewrite about 15 wake tests for no new behavior.
- Reuse the reply-route seam for the wake: its exit-only ack and its refusal of wd callers (`mcp.rs:1357-1362`) don't fit, and it carries no instruction.
- A separate slice for the follow-up tools: they share the `handoff` wrapper and do not depend on `wd agent`, so they land in slice 1.

## Role assignments

```json
{
  "schema_version": "1.0",
  "runtime": "claude",
  "roster_sha256": "d4e696dbde7989d6388dacce3fd7057cb3a6935b46024b79698596a46f6f41d3",
  "stages": [
    {"stage": "implementation", "classification": "required", "role": "code", "reason": "TypeScript wd"},
    {"stage": "testing", "classification": "required", "role": "test", "reason": "every code cell has a separate tester"},
    {"stage": "consolidation", "classification": "required", "role": "writer", "reason": "final knowledge and delivery cell"},
    {"stage": "docs", "classification": "conditional", "role": "docs", "condition": "a runbook or README cell", "reason": "cutover runbook"},
    {"stage": "read-only-gather", "classification": "conditional", "role": "read", "condition": "a multi-file hunt", "reason": "coupling maps"},
    {"stage": "fact-extraction", "classification": "conditional", "role": "extraction", "condition": "a narrow lookup", "reason": "single facts"},
    {"stage": "review", "classification": "conditional", "role": "review", "condition": "the owner asks for review", "reason": "review is user-invoked"},
    {"stage": "plan-check", "classification": "required", "role": "plan", "reason": "plan drafting"},
    {"stage": "advisor", "classification": "required", "role": "advisor", "reason": "high-risk gate consult"},
    {"stage": "hat-facts-gaps", "classification": "required", "role": "hat-facts-gaps", "reason": "hat wave"},
    {"stage": "hat-risks", "classification": "required", "role": "hat-risks", "reason": "hat wave"},
    {"stage": "hat-alternatives", "classification": "required", "role": "hat-alternatives", "reason": "hat wave"},
    {"stage": "hat-user-impact", "classification": "required", "role": "hat-user-impact", "reason": "hat wave"},
    {"stage": "hat-value", "classification": "required", "role": "hat-value", "reason": "hat wave"},
    {"stage": "design", "classification": "not-applicable", "role": "design", "reason": "no rendered UI"},
    {"stage": "deployment", "classification": "not-applicable", "role": "deploy", "reason": "no release in this feature"},
    {"stage": "generation", "classification": "not-applicable", "role": "generation", "reason": "covered by code and docs"},
    {"stage": "supervisor", "classification": "not-applicable", "role": "supervisor", "reason": "no unattended loop"},
    {"stage": "lane-1", "classification": "not-applicable", "role": "lane-1", "reason": "no blind design lanes"},
    {"stage": "lane-2", "classification": "not-applicable", "role": "lane-2", "reason": "no blind design lanes"},
    {"stage": "lane-3", "classification": "not-applicable", "role": "lane-3", "reason": "no blind design lanes"}
  ]
}
```

## Risk map

| Component | Risk | Reason | Lands in | Proof needed |
|---|---|---|---|---|
| Store writer | HIGH | the one fact: only the unit opens the Pi store; every other caller writes the spool (claims 6, 17) | wdp-1 | `bash .bee/tmp/spoolprobe/run.sh` → `rows 2000`; wdp-2 asserts no code path outside the unit opens the store |
| Inbound replay after restart | HIGH | the one fact: a second submit with the same `requestId` returns the first (claim 4) | wdp-1 | kill between submit and offset write, restart, one submission |
| Wake key reuse | HIGH | the one fact: the key carries a frame hash, so a reused seq with a new frame is a new key (claim 16) | slice 2 | same seq, two frames, two runs |
| Lost report on a failed run | HIGH | the one fact: `wd agent` prints ok only after the run ends ok (claim 8) | slice 2 | a failing model run exits non-zero and the daemon retries |
| Board spam | MEDIUM | the one fact: only rows stored with delivery on reach Telegram | wdp-1 | a silent row sends nothing |
| Hand-off replay | HIGH | the one fact: the daemon refuses a second run for the same request id (claim 12) | wdp-3 | rerun `handoff` with the same tool call id, one run row |
| Outbound duplicate send | MEDIUM | the one fact: the outbox write follows Telegram's ok in the same step; the residual window is one part | wdp-1 | kill after a send, restart, count sends against the outbox |
| Model cost | MEDIUM | the one fact: silent rows run in a separate ops conversation with explicit compaction | wdp-1 | a scripted board run records its input tokens |
| Cutover without fallback | HIGH | see Open Questions; the owner backs up the OpenClaw config before removing wd | slice 3 | runbook walked live |
| Pi Durable API churn | MEDIUM | the one fact: versions are pinned exactly to 1.8.0 (claim 1) | wdp-1 | lockfile pins |

Waves: slice 1 runs first; it is the base everything else talks to. Inside it, wdp-1 lands before wdp-3 because the tools register into wdp-1's harness. Slices 2 and 3 run in order, because the reroute in slice 3 needs the `wd submit` and `wd agent` entries slice 2 adds. Slice 4 runs last.

## Shape

Epic map. Outcome: the owner talks to wd on Telegram, wd hands work to leaders and reports back, and no restart duplicates, drops or misroutes anything.

| Epic | Capability/Risk Area | Why It Exists | Slices | Proof Needed |
|---|---|---|---|---|
| E1 wd process | durable agent, spool, Telegram in and out, eight waggledance tools | D1, D2, D4, D5, D6, D8, D9, D12, D13 | 1 | chat answers; hand-off creates one run; kill and restart replays nothing |
| E2 Wake | `wd agent` answers the daemon's wake command line through the spool | D1, D2 | 2 | a scratch-HOME daemon wakes wd and acks after the run; heartbeat still runs |
| E3 Reroute and cutover | main and the board reach the new wd; the OpenClaw wd setup retires | D3, D7, D10, D11 | 3 | agent-works leader result; cutover runbook walked live |
| E4 Consolidation | knowledge and delivery | — | 4 | `bee knowledge check` |

Slice queue: 1 → 2 → 3 → 4.

- Slice 2: `wd agent` and `wd submit` (spool insert, wait for the run, status ok or non-zero); board, permission and report handling in wd's instructions; a scratch-HOME daemon proof that a wake acks only after the run.
- Slice 3: a dispatch to the agent-works leader to repoint the dispatcher, board chat, board wakes and the `check-series-inventory` routine at `wd submit` (D2); retire `setup openclaw` for wd; a cutover runbook the owner walks (back up the OpenClaw config, list open tasks for the owner, stop OpenClaw's wd, clear any webhook on the bot, move the token into wd's env file, set `[openclaw] cli` to `wd`, start the unit); a live restart proof.
- Slice 4: consolidation.

Current slice to prepare: slice 2 (slice 1 capped).

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| wdp-1 | Build the Pi Durable wd with its spool and Telegram chat | `integrations/wd/package.json` (new), `integrations/wd/package-lock.json` (new), `integrations/wd/tsconfig.json` (new), `integrations/wd/src/` (new: harness, spool, telegram, outbox, config), `integrations/wd/wd.service` (new), `integrations/wd/README.md` (new) | — | on fakes or a throwaway bot (the real wd bot stays with OpenClaw until cutover), a message from the owner's chat gets a Vietnamese reply from GPT-6 Astra; a silent spool row sends nothing | `npm --prefix integrations/wd test` green, plus one scripted run against a fake Telegram API |
| wdp-2 | Test wd's restart, spool and send guarantees | `integrations/wd/test/` (new) | wdp-1 | a kill between submit and offset write, a kill after a send, and two processes writing the same spool key each leave one submission, one send and one row | `npm --prefix integrations/wd test` green, new cases red first against a stub |
| wdp-3 | Give wd its eight waggledance tools | `integrations/wd/src/tools/` (new), `integrations/wd/src/harness.ts` | wdp-1 | "hand X to project Y" queues one leader run with caller `openclaw:wd` and origin `telegram`; reply, redo, accept and permit reach `waggledance_task` | `npm --prefix integrations/wd test` green, plus one scratch-HOME `waggledance` run |
| wdp-4 | Test the tools' replay and error behavior | `integrations/wd/test/tools/` (new) | wdp-3 | a rerun `handoff` leaves one run; a crash in the middle of `reply` leaves one leader run, not two; a `permit` without `req_id` is refused; a hand-off to an unknown project reaches the owner as a plain error | `npm --prefix integrations/wd test` green |

Slice 1 (wdp-1..wdp-4) is capped; its packets live in the persisted cells. Cell packets for the current slice, slice 2:

```json
[
  {
    "id": "wdp-5",
    "feature": "wd-pi-durable",
    "title": "Answer the daemon's wake with wd agent and take main and board work with wd submit",
    "lane": "high-risk",
    "role": "code",
    "status": "open",
    "deps": [],
    "decisions": ["D1", "D2", "D7"],
    "files": [
      "integrations/wd/src/cli.ts",
      "integrations/wd/src/agent.ts",
      "integrations/wd/src/prompt.ts",
      "integrations/wd/src/spool.ts",
      "integrations/wd/package.json",
      "integrations/wd/README.md",
      "docs/knowledge/patterns/wd-pi-durable-runtime.md"
    ],
    "read_first": [
      "docs/history/wd-pi-durable/plan.md",
      "docs/knowledge/patterns/wd-pi-durable-runtime.md",
      "docs/knowledge/patterns/wd-direct-leader.md",
      "crates/waggledance/src/wake.rs",
      "integrations/wd/src/spool.ts",
      "integrations/wd/src/app.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Add a CLI entry integrations/wd/src/cli.ts with two verbs. (1) `wd agent` accepts exactly the argv the daemon's wake builds (crates/waggledance/src/wake.rs report_argv): `agent --agent <id> --message <frame> [--deliver --channel telegram] --json [--reply-to <to>]`. It parses seq and corr only from the first `[waggledance#<corr> #<seq>]` tag of the frame; a frame without that tag exits non-zero with a JSON error and never opens the spool. It inserts one spool row with key `inbox-<seq>-<first 12 hex of sha256(frame)>`, source wake, deliver on only when `--deliver --channel telegram` is present, conversation owner when deliver is on and ops otherwise. If that key already exists as failed, it resets the row to pending with attempt + 1. It then waits for that row's run to end, up to WD_AGENT_WAIT_SECS (default 840): done prints `{\"status\":\"ok\"}` on stdout and exits 0; failed or timeout prints a JSON error and exits non-zero, so the daemon retries and dead-letters as today. It never opens the Pi store. (2) `wd submit --key <key> --source <main|board> [--deliver] [--wait]` with the text on stdin inserts one spool row (unique key, conversation ops unless --deliver) and prints `{\"status\":\"queued\"}`; with --wait it waits like `wd agent` and prints the result text. Extend the system prompt in src/prompt.ts so wd handles waggledance frames by kind (result, question, progress, error, permission, closed, board): reports to the owner only for deliver rows, answers permission requests only through the permit tool with the req_id the frame names, and treats board rows as silent bookkeeping. Add `\"bin\": {\"wd\": \"src/cli.ts\"}` to package.json, document in README how to set `[openclaw] cli = \"node <abs path>/integrations/wd/src/cli.ts\"` with `agent_id` kept set, and extend docs/knowledge/patterns/wd-pi-durable-runtime.md with the wake and submit contract. No code comments; no Rust change.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "The daemon wakes wd and main and the board hand it work only through processes other than the wd unit, and the Pi store allows one writer (plan claims 6, 8, 14, 16).",
      "out_of_scope": ["any Rust change", "agent-works changes (slice 3)", "cutover"],
      "truths": [
        "wd agent prints status ok only after the row's run ends done",
        "a failed run or a timeout makes wd agent exit non-zero",
        "a frame without a waggledance tag exits non-zero without touching the spool",
        "the same seq with a different frame is a different spool key",
        "wd agent and wd submit never open the Pi store"
      ],
      "artifacts": [{"path": "integrations/wd/src/cli.ts", "substantive": "wd agent and wd submit verbs"}],
      "key_links": ["[openclaw] cli points the daemon's wake at src/cli.ts", "spool rows are the only bridge into the wd unit"],
      "prohibitions": ["No code comments", "No Rust change", "No change to the wake argv shape"],
      "open_choices": ["Module split between cli.ts and agent.ts"]
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": true}
  },
  {
    "id": "wdp-6",
    "feature": "wd-pi-durable",
    "title": "Prove the wake path end to end against a scratch-HOME daemon",
    "lane": "high-risk",
    "role": "test",
    "status": "open",
    "deps": ["wdp-5"],
    "decisions": ["D1", "D2"],
    "files": ["integrations/wd/test/agent/"],
    "read_first": [
      "docs/history/wd-pi-durable/plan.md",
      "integrations/wd/src/cli.ts",
      "integrations/wd/test/support.ts",
      "integrations/wd/test/tools/scratch.ts",
      "docs/knowledge/patterns/wd-direct-leader.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Judge wdp-5's coverage, then add node --test cases under integrations/wd/test/agent, each seen red against a stub first: argv parsing of the exact wake shape with and without --deliver and --reply-to; seq and corr taken from the first tag even when the body contains `#123`; a tagless frame exits non-zero and leaves the spool untouched; the same seq with two different frames gives two rows; a failed run makes wd agent exit non-zero, and the daemon-style retry with the same frame runs attempt 2 and prints status ok; a wait timeout exits non-zero and the row still runs once the unit starts; a silent (no --deliver) row sends nothing to Telegram while a deliver row does; wd submit queues and --wait returns the result. Then a live case: start the real `waggledance serve` in a scratch HOME (reuse test/tools/scratch.ts) with `[openclaw] agent_id = \"wd\"` and `cli` pointing at src/cli.ts, run wd with the faux model, put one row in the wd inbox (for example a wd hand-off plus `waggledance mail send --to wd`), and assert the daemon acks that inbox row only after wd's run ends. Never touch the owner's real HOME.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "The wake is the contract the daemon depends on; with no fallback at cutover it must be proven against the real daemon.",
      "out_of_scope": ["src changes"],
      "truths": [
        "every listed case passes and was seen red first",
        "the live case shows the real daemon acking an inbox row only after wd's run ends"
      ],
      "artifacts": [{"path": "integrations/wd/test/agent/", "substantive": "wake and submit tests including the scratch-HOME daemon case"}],
      "key_links": ["the live case runs the real waggledance binary"],
      "prohibitions": ["No code comments", "Never touch the owner's real HOME or registry"],
      "open_choices": []
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": false}
  }
]
```

## Test matrix

High-risk: the 12 dimensions, applied where they bite. Each row: Pass when …

| # | Dimension | Probe | Pass when |
|---|---|---|---|
| 1 | User types | a message from a chat id other than the owner's | it is ignored and nothing is submitted |
| 2 | Input extremes | a 4,000-character inbound message; an empty or sticker-only update; a 10,000-character answer | the long inbound is submitted whole; the empty one is skipped and its offset advances; the long answer arrives as 3 plain-text parts |
| 3 | Timing | two updates in one poll batch | two submissions in update order, the second queued as a follow-up |
| 4 | Scale | 50 queued updates after downtime | 50 submissions, none duplicated, offset ends at the last id + 1 |
| 5 | State transitions | kill after submit, before the offset write; restart | one submission for that update id |
| 6 | Environment | missing env file or missing `OPENAI_API_KEY` | wd exits non-zero naming the missing key, never its value |
| 7 | Error cascades | a Telegram send fails five times; the model run fails | the send is marked dead and logged; the failed run is visible as failed to the spool row's caller |
| 8 | Authorization | env file path inside the repo | refused; secrets never live under the repo |
| 9 | Data integrity | two processes insert the same spool key; kill after a Telegram send, before the outbox write | one spool row; at most one part sent twice, logged as a possible duplicate |
| 10 | Integration | `handoff` rerun after a crash with the same tool call id | `waggledance runs` shows one run for that request id |
| 11 | Compliance | logs and errors | no token, chat id or API key appears in any log line |
| 12 | Business logic | a silent row; a hand-off to an unregistered project; a scripted board run | the silent row sends nothing; the hand-off error reaches the owner as a plain reply and no run is queued; the board run records its input tokens |

## Open Questions

- CONTEXT asks that no notification is ever sent twice. Telegram has no idempotent send, so a crash in the gap between Telegram's ok and the outbox write can repeat one message part. The plan narrows that window and does not close it; the owner accepts or rejects that at the gate.
- Telegram allows one long-poll consumer per bot, so the new wd cannot poll the wd bot while OpenClaw still does. Before cutover wd is proven only on fakes or a throwaway bot (D10 rules out both on one bot). The slice-3 runbook stops OpenClaw's wd before starting the new one.
- Whether the owner's OpenAI key has access to `gpt-6-astra`: the catalog lists it (claim 3); the first live run in wdp-1 shows it, and a refusal there stops the slice.
- The README says a non-replay-safe tool returns `interrupted` after a crash; the spec summary was read as saying it reruns. wdp-4's crash-in-`reply` case decides it against the real library before slice 2.
- The Usage page in agent-works reads OpenClaw session files; whether wd's usage rows move to a Pi Durable source is for the agent-works leader to answer in slice 3.

## Out of scope

- Lark, Web and CLI chat channels (D5).
- Renaming the stored caller `openclaw:wd` and the `[openclaw]` config section.
- Moving main or any other OpenClaw agent (D11).
- The daemon restart gaps in PBI `p-7515f0a2`, and reviving dead-lettered inbox rows.

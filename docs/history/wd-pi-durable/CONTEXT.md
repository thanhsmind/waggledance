# wd on Pi Durable — Context

**Feature slug:** wd-pi-durable
**Date:** 2026-12-05
**Shaping session:** complete
**Scope:** Deep
**Domain types:** RUN | CALL

## Feature Boundary

wd, the orchestrator agent that hands work to project leaders through waggledance, is rebuilt from scratch in this repo on the Pi Durable runtime (`@earendil-works/pi-durable`) with its own Telegram chat, replaces the OpenClaw wd in one direct cutover, and ends there: main and every other OpenClaw agent stay on OpenClaw, the Rust daemon stays the deterministic core, and project leaders are unchanged.

## Locked Decisions

| ID | Decision | Rationale (only if it changes implementation) |
|----|----------|-----------------------------------------------|
| D1 | wd's runtime moves from OpenClaw to Pi Durable. The Rust waggledance daemon keeps dispatch dedupe, delivery, retries, heartbeat and the permission watcher as code; no Pi Durable inside the daemon. (decision 90edb37f) | Pi Durable is a TypeScript in-process library with single-writer storage; the daemon has no LLM loop and already persists in SQLite |
| D2 | Every duty wd has moves to the Pi Durable wd, not only the waggledance hand-off role. (decision de5b704b) | — |
| D3 | The wd that moves is the one the agent-works project runs. Facts about agent-works come from its leader through waggledance, never from this repo's sessions reading that project. (decision 23f7d04e) | — |
| D4 | The Pi Durable wd's code lives in the waggledance repo. (decision 99a16934) | — |
| D5 | Telegram is the only user channel at launch; Lark, Web and CLI chat are out of this release. (decision c65917aa) | — |
| D6 | The Pi Durable wd has its own Telegram chat with the owner. (decision c3bddd89) | — |
| D7 | main and the agent-works board stop reaching wd through OpenClaw's hook and the AICoworker agent API and reach the Pi Durable wd instead; the agent-works side of that change goes to the agent-works leader through waggledance. (decision c3bddd89) | — |
| D8 | The Pi Durable wd starts with no memory and no chat history from OpenClaw. (decision 0469fa5b) | — |
| D9 | wd is written from scratch: aicwgw is not registered and wd's OpenClaw persona, model, cron, skills and Telegram wiring are neither inventoried nor ported. (decision e8762a67) | — |
| D10 | Cutover is a direct switch with no side-by-side period. (decision 36449742) | — |
| D11 | Only wd leaves OpenClaw: OpenClaw stays installed for main, the routine runner, openclaw-connect and every other agent; at cutover wd is removed from OpenClaw and keeps no OpenClaw fallback. If the Pi Durable wd fails, wd is down until fixed. (decision e1d2c5b1, superseding 637f6a9b) | — |
| D12 | wd's Telegram chat reuses the existing wd bot that OpenClaw runs today. Its token and chat ids come from the OpenClaw wd configuration; no agent reads or prints that secret, and the running wd loads it at start from a location the owner points it to. (decision 00078245) | The secret-file guard forbids agents reading the token |
| D13 | wd runs OpenAI GPT-6 Astra (`gpt-6-astra`) through the OpenAI API. (decision 1583d21e) | Listed at about $10 / $50 per million input / output tokens; an always-on agent makes compaction and turn size a cost concern |

## Terms

| Term | Meaning in this feature |
|------|-------------------------|
| wd | The orchestrator agent that takes work from the owner, main and the board and hands it to a project's leader through waggledance |
| main | The OpenClaw chief-of-staff agent; stays on OpenClaw and hands bug, script, code and routine work to wd |
| the daemon | `waggledance serve`, the Rust supervisor; no LLM loop |
| cutover | The single moment the OpenClaw wd is removed and the Pi Durable wd takes its place |

## Read set

<!-- bee:no-read-set: knowledge pack is in holdout for this feature (knowledge_holdout_percent); rows below come from the shaping scout -->

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-direct-leader.md | pattern | The whole wd path today: hand-off, inbox, wake through `openclaw agent`, ack rule, heartbeat, permission watcher, follow-up actions |
| docs/knowledge/areas/supervisor-daemon.md | unverified | Daemon boundary (no socket, eight MCP tools), intake and upkeep dedupe, the existing pi extension |
| docs/knowledge/patterns/origin-reply-routes.md | pattern | The non-wd reply path a new runtime could use instead of the wd inbox |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/wake.rs` | Wakes wd with one `openclaw agent` turn per inbox row; Telegram delivery flags |
| `crates/waggledance-core/src/config.rs` | `[openclaw]` config: `agent_id`, `telegram_to`, `heartbeat_secs` |
| `crates/waggledance/src/mcp.rs` | `WAGGLEDANCE_CALLER=wd` and `WAGGLEDANCE_ORIGIN` reads, `waggledance_task` actions |
| `crates/waggledance/src/paseo.rs` | `WD_LABEL`, `WD_CALLER` (`openclaw:wd`), `wd_task` prefix |
| `crates/waggledance/src/heartbeat.rs` | Nudge, progress, board and permission messages to wd |
| `crates/waggledance/src/mail.rs` | Leader mail into the wd inbox |
| `integrations/openclaw/waggledance-orchestrator/` | wd's current skill and `wd-bridge.py` |
| `integrations/pi/` | Existing pi extension that runs `waggledance mcp` |

## Specific Ideas And References

- The owner's architecture sketch: Waggledance = Pi Durable runtime + multi-channel gateway + global knowledge + multi-project orchestration, with routing, permissions, scheduling, retry and dedupe kept in code.
- Restart must never re-dispatch a handed-off task, never send a notification twice, never lose a request waiting on a leader.

## Existing Code Context

### Reusable Assets

- `integrations/pi/index.ts` — pi extension that already speaks to `waggledance mcp` over stdio.
- The `inbox`, `tasks` and `permission_requests` tables — durable state wd consumes today.

### Integration Points

- `wake.rs` — the only place the daemon invokes OpenClaw for wd.
- agent-works `integrations/openclaw/dispatcher/dispatch.mjs`, `acw.mjs`, `server/chat.mjs` — how main and the board reach wd today (agent-works inventory, run-9285d1437e1f3660).

## Canonical References

- https://raw.githubusercontent.com/earendil-works/pi/main/packages/durable/README.md — Pi Durable API, storage, recovery semantics (experimental)
- https://raw.githubusercontent.com/earendil-works/pi/main/packages/durable/docs/spec.md — Pi Durable spec
- agent-works `docs/history/wd-pi-durable-inventory/report.md` — inventory of wd's duties in agent-works (uncommitted in that repo)

## Outstanding Questions

### Resolve Before Planning

- None.

### Deferred To Planning (trigger [[trigger:the-wd-pi-durable-plan-answered-every-de__90edb37f]]; all answered in plan.md)

- [ ] How the daemon wakes the Pi Durable wd in place of `openclaw agent` (signal into a running process, inbox polling by wd, or a reply route) while keeping the ack-on-success rule.
- [ ] Pi Durable tool recovery: README says a non-replay-safe tool returns `interrupted`, the spec summary says it reruns; read spec §7.3 before relying on either.
- [ ] Whether Pi's OpenAI provider supports `gpt-6-astra` on the Responses API, and whether the owner's API key has access to it.
- [ ] Single-writer storage: how the wd process is supervised (systemd unit) so one process owns the store.
- [ ] Which wd duties from the agent-works inventory need a Pi Durable equivalent (board wakes, board chat, `check-series-inventory` routine, Usage page rows).

## Deferred Ideas (trigger [[trigger:the-owner-asks-for-wd-on-lark-or-the-web__c65917aa]]; daemon gaps in PBI p-7515f0a2)

- Lark and Web channels — out of the first release (D5).
- Daemon durability gaps found while scouting: notify sends before marking delivered (`notify/mod.rs:198-207`), `recover` re-queues a working non-Paseo run (`delivery.rs:520-522`), retry backoff lives only in memory — separate daemon work.
- `mail send` refuses a non-wd caller's run id as corr — backlog finding filed 2026-12-05.

## Handoff Note

CONTEXT.md is the source of truth. Decision IDs are stable. Planning reads locked decisions, the read set, code context, canonical references, and the open planning questions above.

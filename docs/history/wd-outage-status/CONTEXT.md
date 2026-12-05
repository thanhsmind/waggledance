# wd outage notice and status — Context

**Feature slug:** wd-outage-status
**Date:** 2026-12-05
**Shaping session:** complete
**Scope:** Standard
**Domain types:** RUN | SEE

## Feature Boundary

The Pi Durable wd (`integrations/wd`) tells the owner on Telegram when its model cannot answer and when it expects to answer again, holds its work through a usage-limit wait instead of failing it, and gains a read-only `wd status` command; its default model and prompt are corrected. It ends there: no new channel, no timers, no memory, no buttons, and no daemon change. The owner picked these from the Pots research (`docs/history/research/pots-into-wd.md`, items 1 and 3).

## Locked Decisions

| ID | Decision | Store id |
|----|----------|----------|
| D1 | When a run fails because the model cannot answer (usage limit, refused model, expired or missing login, provider down), wd sends the owner one plain Vietnamese Telegram line per outage naming the cause and, when known, the time it expects to answer again; never the raw provider error text, and no second line until that outage ends. | a6cbad3d |
| D2 | During a usage-limit outage with a known reset time, wd holds its spool rows instead of failing them and resumes by itself at the reset time; other model failures keep today's fail-and-retry path. | f3fd1e5b |
| D3 | `wd status` is read-only and prints, with no secret value: whether the wd process holds its lock, the model in use, the current outage and its expected end, each stored login with its expiry, spool rows by source and status with the newest failures, and outbox parts that died. | 6a68b9cd |
| D4 | wd's default model becomes `openai-codex/gpt-6.1-sol`, and wd's prompt names only tools wd really has. | 628443e2 |

## Terms

- **Outage:** the span from the first run that fails because the model cannot answer to the first run that succeeds again.
- **Cause:** one of usage limit, refused model, login missing or expired, provider down or unreachable.

## Read set

<!-- bee:no-read-set: rows come from the Pots research and the wd-pi-durable feature this builds on -->

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-pi-durable-runtime.md | pattern | wd's spool, drain, outbox, wake ack rule and auth store |
| docs/history/research/pots-into-wd.md | research | Pots' outage and status patterns and their anchors |

### Code

| Path | Why |
|------|-----|
| integrations/wd/src/app.ts | drain loop and the `run failed:` path |
| integrations/wd/src/harness.ts | `afterFailedRun: "continue"` and submission settlement |
| integrations/wd/src/spool.ts | row states and meta table |
| integrations/wd/src/agent.ts | CLI verbs (`agent`, `submit`, `login`) |
| integrations/wd/src/auth.ts | stored logins and expiry |
| integrations/wd/src/config.ts | default model |
| integrations/wd/src/prompt.ts | tool names in the prompt |

## Outstanding Questions

### Resolve Before Planning

- None.

### Open For Planning

- How pi-durable 1.8.0 reports a provider 429 and its reset time to wd (error kind and fields on the settled submission), so the cause and the resume time come from typed fields rather than raw text.
- A held wake row keeps `wd agent` waiting up to its 840 s limit, and each timeout costs one of the daemon's five attempts; planning states what a long usage-limit wait costs in dead-lettered reports.

## Handoff Note

CONTEXT.md is the source of truth. Decision IDs are stable.

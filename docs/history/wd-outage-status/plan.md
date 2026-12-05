---
artifact_contract: bee-plan/v2
mode: standard
---

# Plan: wd outage notice and status

## Summary

wd learns to say on Telegram, once per outage, that its model cannot answer and when it expects to answer again; through a ChatGPT usage limit it holds its work and resumes by itself instead of failing leader reports into dead letters. A read-only `wd status` shows why wd is quiet. The default model moves to `openai-codex/gpt-6.1-sol` and the prompt stops naming tools wd does not have. Two code cells, each with its own tester, and a consolidation cell.

Playbook: `.claude/skills/bee-planning/playbooks/feature/multi-phase-plan.md` ("plan this program, multi-phase plan").

## Requirements (from CONTEXT.md)

- D1 one plain owner line per outage with cause and resume time, never raw error text (a6cbad3d).
- D2 hold spool rows through a usage limit with a known reset, resume by itself; other failures unchanged (f3fd1e5b).
- D3 read-only `wd status` with no secret value (6a68b9cd).
- D4 default model `openai-codex/gpt-6.1-sol`; prompt names only real tools (628443e2).

## Load-bearing claims

Labels are `read` (file opened at that line) or `ran` (command executed, output held). Evidence is a verbatim substring of the anchored line or output.

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | pi-ai's Codex provider turns a usage-limit error into a message with the reset in minutes | ran | `rg -n 'Try again in' integrations/wd/node_modules/@earendil-works/pi-ai/dist/api/openai-codex-responses.js` | `Try` |
| 2 | The Codex provider recognizes usage_limit_reached, usage_not_included and rate_limit_exceeded | ran | `rg -n 'usage_limit_reached' integrations/wd/node_modules/@earendil-works/pi-ai/dist/api/openai-codex-responses.js` | `usage_limit_reached` |
| 3 | wd continues after a failed run instead of keeping inputs queued | read | `integrations/wd/src/harness.ts:32` | `afterFailedRun: "continue",` |
| 4 | Today a failed run only writes a log line | read | `integrations/wd/src/app.ts:208` | `log(`run failed: row ${row.key} reason ${settled.reason}`);` |
| 5 | wd agent waits up to 840 seconds for a run | read | `integrations/wd/src/agent.ts:23` | `const DEFAULT_WAIT_SECS = 840;` |
| 6 | The daemon gives each wake turn 900 seconds | read | `crates/waggledance/src/wake.rs:22` | `const TURN_TIMEOUT: Duration = Duration::from_secs(900);` |
| 7 | The daemon dead-letters a wd inbox row after a fixed number of attempts | read | `crates/waggledance/src/wake.rs:319` | `wake gave up on wd inbox` |
| 8 | The default model is still gpt-6-astra | read | `integrations/wd/src/config.ts:24` | `export const DEFAULT_MODEL = "openai-codex/gpt-6-astra";` |
| 9 | The prompt names a tool wd does not register | read | `integrations/wd/src/prompt.ts:26` | `Never use ask_user_question` |

## Discovery

- Pots research: `docs/history/research/pots-into-wd.md` rows 4, 5 and 16.
- Live cutover evidence (2026-12-05): refused models logged `run failed ... reason model_error` and three leader reports dead-lettered while the owner saw nothing.

## Approach

**Recommended path.** wos-1 adds a pure cause classifier, keeps outage state in the spool's meta table, queues the owner line through the existing outbox (so restarts do not resend), and holds rows on a usage limit. During a hold `wd agent` acks a row once it is durably in the spool: the hold guarantees the row runs at resume time, so the daemon spends no wake attempts (claims 5-7). wos-3 adds `wd status` as a separate read-only module, sets the default model and cleans the prompt; it depends on wos-1 because it reports the outage state wos-1 stores.

SMALLER PATH check: one cell for all four decisions would mix a behavior change with a read-only command and the docs; two code cells with separate testers is the smallest shape that keeps each proof narrow. PASS.

**Alternatives considered.**
- Ack every wake at once and drop the wait-for-the-run rule: loses the failed-run retry the wake contract relies on.
- Retry with a second provider: no second provider is configured, and D2 asks to wait, not switch.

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
    {"stage": "docs", "classification": "not-applicable", "role": "docs", "reason": "README and runbook edits ride with wos-3"},
    {"stage": "read-only-gather", "classification": "conditional", "role": "read", "condition": "a multi-file hunt", "reason": "coupling maps"},
    {"stage": "fact-extraction", "classification": "conditional", "role": "extraction", "condition": "a narrow lookup", "reason": "single facts"},
    {"stage": "review", "classification": "conditional", "role": "review", "condition": "the owner asks for review", "reason": "review is user-invoked"},
    {"stage": "plan-check", "classification": "required", "role": "plan", "reason": "plan drafting"},
    {"stage": "advisor", "classification": "not-applicable", "role": "advisor", "reason": "standard lane"},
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

| Risk | Level | Mitigation | Slice | Proof |
|---|---|---|---|---|
| Wrong classification sends a misleading line | MEDIUM | unknown text is `other`; tests use the real texts | 1 | classifier cases |
| A held row never resumes | HIGH | injected clock test; resume on the first drain past resume_at | 1 | hold test |
| Acking during a hold loses a report on a crash | MEDIUM | ack only after the spool row is committed | 1 | agent hold test |
| status leaks a secret | HIGH | reads metadata only; tests seed synthetic secrets and grep output | 1 | status tests |

## Shape

One slice: wos-1, wos-2, wos-3, wos-5, wos-4.

## Cells — current slice (preview)

| id | title | deps | you see | proof |
|---|---|---|---|---|
| wos-1 | Outage notice and usage-limit hold | — | one Telegram line when the model cannot answer, one when it is back; rows wait through a usage limit | npm test |
| wos-2 | Tests for wos-1 | wos-1 | — | npm test |
| wos-3 | wd status, default model, prompt | wos-1 | `wd status` shows why wd is quiet | npm test |
| wos-5 | Consolidation | wos-1..3 | — | knowledge check |
| wos-4 | Tests for wos-3 and the delivery record | wos-3, wos-5 | — | npm test |

Cell packets for the current slice:

```json
[
  {
    "id": "wos-1",
    "feature": "wd-outage-status",
    "title": "Tell the owner when wd's model cannot answer and hold work through a usage limit",
    "lane": "standard",
    "role": "code",
    "status": "open",
    "deps": [],
    "decisions": ["D1", "D2", "a6cbad3d", "f3fd1e5b"],
    "files": ["integrations/wd/src/outage.ts", "integrations/wd/src/app.ts", "integrations/wd/src/spool.ts", "integrations/wd/src/agent.ts"],
    "read_first": [
      "docs/history/wd-outage-status/CONTEXT.md",
      "docs/history/wd-outage-status/plan.md",
      "docs/history/research/pots-into-wd.md",
      "docs/knowledge/patterns/wd-pi-durable-runtime.md",
      "integrations/wd/src/app.ts",
      "integrations/wd/src/spool.ts",
      "integrations/wd/src/agent.ts",
      "integrations/wd/src/harness.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "(a) src/outage.ts: a pure classifier from a failed run's reason and detail text to a cause (usage_limit, refused_model, login, provider_down, other) and, for usage_limit, a resume time: pi-ai's Codex provider writes `You have hit your ChatGPT usage limit (<plan>). Try again in ~<N> min.` (or the provider's own message), and a refused model reads `The '<model>' model is not supported`; login covers missing or expired credentials and 401; provider_down covers network failures and 5xx. Unknown text is `other`, never guessed. (b) Outage state lives in the spool's meta table: cause, started_at, resume_at (or none), notified flag. (c) app.ts: on a run that fails with reason model_error or no_model, classify; when no outage is open, open one and queue one owner Telegram line through the existing outbox (keyed so a restart does not resend), plain Vietnamese, naming the cause and the resume time in the owner's local time when known, never the raw detail; while the outage stays open, send nothing more. The first run that succeeds closes the outage and queues one short line saying wd is back. (d) Hold (D2): when the cause is usage_limit with a resume time, the failed row goes back to pending instead of failed, the drain loop starts no run until resume_at, and then resumes by itself; rows that arrive during the hold are inserted and wait. Every other cause keeps today's fail path. (e) agent.ts runAgent and runSubmit: while a usage-limit hold is open, a newly inserted or already queued row answers right away: `wd agent` prints status ok once the row is durably in the spool (the hold guarantees it runs at resume time, so the daemon spends no wake attempts), and `wd submit --wait` exits non-zero with a message naming the resume time. Rows outside a hold keep today's wait-for-the-run rule. No code comments.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "On the ChatGPT subscription a usage limit or a refused model silences wd while leader reports dead-letter (cutover 2026-12-05: three dead rows, owner saw nothing).",
      "out_of_scope": ["a second model or provider fallback", "timers", "Telegram buttons", "daemon changes"],
      "truths": [
        "one outage sends exactly one owner line, and one back-online line when it ends, across restarts",
        "no raw provider error text reaches Telegram",
        "a usage-limit hold keeps rows pending and resumes by itself at the resume time",
        "during a hold wd agent acks a durably queued row so the daemon spends no wake attempts",
        "other model failures keep the existing fail-and-retry path"
      ],
      "artifacts": [
        {"path": "integrations/wd/src/outage.ts", "substantive": "cause classifier and resume time"},
        {"path": "integrations/wd/src/app.ts", "substantive": "outage notice and hold in the drain loop"}
      ],
      "key_links": ["app.ts queues the notice through the existing outbox", "agent.ts reads the hold from the spool meta"],
      "prohibitions": ["No raw provider error text to the owner", "No code comments", "Never log a credential"],
      "open_choices": ["meta key names", "the exact Vietnamese wording"]
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": true}
  },
  {
    "id": "wos-2",
    "feature": "wd-outage-status",
    "title": "Test wd's outage notice and usage-limit hold",
    "lane": "standard",
    "role": "test",
    "status": "open",
    "deps": ["wos-1"],
    "decisions": ["D1", "D2", "a6cbad3d", "f3fd1e5b"],
    "files": ["integrations/wd/test/outage/"],
    "read_first": ["integrations/wd/src/outage.ts", "integrations/wd/src/app.ts", "integrations/wd/src/agent.ts", "integrations/wd/test/support.ts", "integrations/wd/test/app.test.ts"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Add tests under integrations/wd/test/outage/ with the faux model and fake Telegram: the classifier maps the real texts (`You have hit your ChatGPT usage limit (plus plan). Try again in ~42 min.`, `Codex error: The 'gpt-6-astra' model is not supported when using Codex with a ChatGPT account.`, a 401, a network error) to the right cause and resume time, and unknown text to other; three failing runs in one outage send one owner line and no raw text; a restart mid-outage sends nothing more; the first good run sends one back-online line; a usage-limit failure leaves the row pending, starts no run before resume_at and runs it after (with an injected clock); a row arriving mid-hold waits; `wd agent` during a hold prints status ok without waiting and `wd submit --wait` exits non-zero naming the time; a refused-model failure still fails the row as before. Cite existing coverage before adding a case.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "A missed or repeated outage line, or a lost held row, is what the owner sees.",
      "out_of_scope": ["the real provider"],
      "truths": ["one line per outage across restarts", "held rows run once after resume"],
      "artifacts": [{"path": "integrations/wd/test/outage/", "substantive": "outage and hold tests"}],
      "key_links": [],
      "prohibitions": ["Never call a real model or Telegram", "Never read real credential files"],
      "open_choices": []
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": false}
  },
  {
    "id": "wos-3",
    "feature": "wd-outage-status",
    "title": "Add wd status, set the default model and clean the prompt",
    "lane": "standard",
    "role": "code",
    "status": "open",
    "deps": ["wos-1"],
    "decisions": ["D3", "D4", "6a68b9cd", "628443e2"],
    "files": ["integrations/wd/src/status.ts", "integrations/wd/src/cli.ts", "integrations/wd/src/config.ts", "integrations/wd/src/prompt.ts", "integrations/wd/test/config.test.ts", "integrations/wd/test/docs.test.ts", "integrations/wd/README.md", "integrations/wd/CUTOVER.md"],
    "read_first": [
      "docs/history/wd-outage-status/CONTEXT.md",
      "integrations/wd/src/agent.ts",
      "integrations/wd/src/cli.ts",
      "integrations/wd/src/spool.ts",
      "integrations/wd/src/auth.ts",
      "integrations/wd/src/lock.ts",
      "integrations/wd/src/config.ts",
      "integrations/wd/src/prompt.ts",
      "integrations/wd/src/outage.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "(a) src/status.ts and a `status` verb reachable as `wd status` (wire it through cli.ts; agent.ts belongs to wos-1, so add the verb without editing agent.ts if the CLI dispatch allows, else note the one-line touch as a deviation): read-only, opens spool.db read-only and never pi.sqlite, needs only WD_HOME. It prints: whether the lock holder pid is alive; the model in use (WD_MODEL from the environment or the env file when readable, else the default); the open outage with cause and resume time, or none; each stored login's provider and expiry from auth.json metadata, never a token; spool rows counted by source and status, plus the newest five failed rows with key and reason; outbox parts marked dead. Plain text by default, `--json` for machines. (b) config.ts DEFAULT_MODEL becomes `openai-codex/gpt-6.1-sol` (D4); update config.test.ts for it. (c) prompt.ts: drop the names ask_user_question and show_adaptive_ui; say instead that nobody watches the screen on a board run and a question goes through board_comment plus board_chat. (d) README.md and CUTOVER.md: name `wd status`, the new default model, and the outage line; keep docs.test.ts green, adjusting only what these changes force. No code comments.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "With no fallback (D11) the owner needs one command to see why wd is quiet; the default model must be one the subscription accepts.",
      "out_of_scope": ["changing wd's behavior", "the daemon's status"],
      "truths": [
        "wd status prints no token, key or chat id",
        "wd status never opens pi.sqlite and never writes",
        "the default model is openai-codex/gpt-6.1-sol",
        "the prompt names only tools wd registers"
      ],
      "artifacts": [{"path": "integrations/wd/src/status.ts", "substantive": "read-only status report"}],
      "key_links": ["cli.ts dispatches the status verb"],
      "prohibitions": ["No secret values in output or docs", "No code comments"],
      "open_choices": ["output layout"]
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": true}
  },
  {
    "id": "wos-5",
    "feature": "wd-outage-status",
    "title": "Consolidate wd-outage-status knowledge and write the delivery record",
    "lane": "standard",
    "role": "writer",
    "status": "open",
    "deps": ["wos-1", "wos-2", "wos-3"],
    "decisions": ["D1", "D3"],
    "files": ["docs/knowledge/", "docs/history/wd-outage-status/delivery.md"],
    "read_first": ["docs/history/wd-outage-status/CONTEXT.md", "docs/history/wd-outage-status/plan.md", "docs/knowledge/patterns/wd-pi-durable-runtime.md"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Run `.bee/bin/bee knowledge consolidate --feature wd-outage-status`, extend docs/knowledge/patterns/wd-pi-durable-runtime.md with the outage, hold and status facts instead of adding a near-duplicate, and write docs/history/wd-outage-status/delivery.md: what shipped with commits, the proofs, and what the owner checks live.",
    "verify": ".bee/bin/bee knowledge check",
    "must_haves": {
      "why": "Every code-touching standard feature closes with consolidated knowledge and a delivery record.",
      "out_of_scope": ["code changes"],
      "truths": ["knowledge check passes"],
      "artifacts": [{"path": "docs/history/wd-outage-status/delivery.md", "substantive": "delivery record"}],
      "key_links": [],
      "prohibitions": ["No secret values"],
      "open_choices": []
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": false}
  },
  {
    "id": "wos-4",
    "feature": "wd-outage-status",
    "title": "Test wd status, the default model and the delivery record",
    "lane": "standard",
    "role": "test",
    "status": "open",
    "deps": ["wos-3", "wos-5"],
    "decisions": ["D3", "D4", "6a68b9cd", "628443e2"],
    "files": ["integrations/wd/test/status/"],
    "read_first": ["integrations/wd/src/status.ts", "integrations/wd/src/cli.ts", "integrations/wd/src/config.ts", "integrations/wd/src/prompt.ts", "integrations/wd/test/support.ts", "docs/history/wd-outage-status/delivery.md"],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Add tests under integrations/wd/test/status/ with a scratch WD_HOME holding a seeded spool.db, a synthetic auth.json and a lock file: `wd status` and `wd status --json` report the lock holder alive or dead, the model, an open outage with its resume time and none when closed, each login's provider and expiry, row counts by source and status, the newest failed rows and dead outbox parts; output holds no synthetic token, key or chat id; the command leaves spool.db, auth.json and pi.sqlite byte-identical and never creates pi.sqlite; it works with no env file. Also assert the default model is openai-codex/gpt-6.1-sol, the prompt names no tool wd does not register (compare against the registered tool names), and docs/history/wd-outage-status/delivery.md exists and names `wd status`. Cite existing coverage before adding a case.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "A status command that leaks or writes is worse than none.",
      "out_of_scope": ["the live wd home"],
      "truths": ["status output holds no secret", "status changes no file"],
      "artifacts": [{"path": "integrations/wd/test/status/", "substantive": "status tests"}],
      "key_links": [],
      "prohibitions": ["Never read the real ~/.waggledance/wd"],
      "open_choices": []
    },
    "trace": {"worker": null, "outcome": null, "files_changed": [], "deviations": [], "friction": null, "capped_at": null, "behavior_change": false}
  }
]
```

## Test matrix

| # | Probe | Pass when |
|---|---|---|
| 1 | three failing runs in one outage | one owner line, no raw text |
| 2 | restart mid-outage | no second line |
| 3 | usage limit with reset | row pending, runs after reset |
| 4 | refused model | row fails as before, one line |
| 5 | wd status on a seeded home | no secret printed, no file changed |

## Open Questions

- Whether a usage-limit error's own message (when the provider sends one) carries the reset time; when it does not, the hold has no resume time and the row fails as before, with the owner line still sent.

## Out of scope

- Timers, memory, Telegram buttons, other channels, a second model provider, daemon changes.

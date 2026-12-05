---
artifact_contract: bee-plan/v2
mode: standard
---

# Plan: wd schedule — wakes, routines and the look

## Summary

wd can be woken at a time: a one-shot wake or a repeating routine (every a duration, or a cron expression in the host's time zone). wd sets them itself through new tools, and the owner or other agents set them with `wd wake` and `wd routine`. A default `look` routine has wd check on the team's open work five times a day and speak only when the owner is needed. Entries live in `spool.db`, fire as ordinary spool rows exactly once per due time, and survive restarts. Two code cells, each with its own tester, and a consolidation cell.

Mode: `standard` — 2 risk flags: data model (new tables in spool.db), public contracts (new CLI verbs and model tools).
Why this is the least workflow that protects the work: the store and its exactly-once firing are the expensive part to change later, so they land and get tested before the surfaces that write to them.

Playbook: `.claude/skills/bee-planning/playbooks/feature/feature.md` ("build this feature, add a feature").

## Requirements (from CONTEXT.md)

- D1 wake (once, absolute or duration) and named routine (every duration or five-field cron in host local time); a taken name overwrites (873af0e9).
- D2 tables in spool.db; a due entry inserts one spool row keyed `wake-<id>` or `routine-<name>-<due ms>` (8900fb99).
- D3 a past wake fires once at start; a routine time more than a minute past is skipped, next time from now (614095c2).
- D4 entry names its conversation; wd-set wakes default to the calling conversation; a scheduled owner answer that is empty or `[im lặng]` is done and not sent (8eb85840).
- D5 `look` routine seeded once, cron `0 8-20/3 * * *`, owner conversation; never re-added (1a27e5a3).
- D6 tools `wake_set`, `wake_list`, `wake_cancel`, `routine_set`, `routine_list`, `routine_remove`; CLI `wd wake`, `wd routine add|list|remove`; `wd status` shows count and next due (ff0ff435).
- D7 note entries only; no shell or child routines (0de59d74).
- D8 hat-wave refinements: origin by conversation, lateness skip while running, busy skip, no typing, owner-set wakes always said with due time, grid reading, trimmed silence (c32f0432).

## Load-bearing claims

Labels are `read` (file opened at that line) or `ran` (command executed, output held). Evidence is a verbatim substring of the anchored line or output.

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | A spool insert with a taken key is a no-op, so firing a due entry twice queues one row | ran | `git show f65803a:integrations/wd/src/spool.ts \| sed -n 115p` | `"INSERT OR IGNORE INTO spool (key, source, text, deliver, conversation, created_at) VALUES (?, ?, ?, ?, ?, ?)",` |
| 2 | The drain runs on a short tick, so the due check rides on it instead of a new loop | ran | `git show f65803a:integrations/wd/src/app.ts \| sed -n 278p` | `const drain = async () => {` |
| 3 | Delivery reads row.deliver and the result before sending, so the silence mark is honored there | ran | `git show f65803a:integrations/wd/src/app.ts \| sed -n 148p` | `if (!row.deliver \|\| submissionId === null \|\| row.result === null) return;` |
| 4 | A tool sees its call id and conversation id, enough for an idempotent wake_set and a default conversation | ran | `git show f65803a:integrations/wd/src/tools/index.ts \| sed -n 83p` | `const corr = corrFor(api.callId);` |
| 5 | The harness maps conversation ids to owner and ops, the default conversation source for wake_set | ran | `git show f65803a:integrations/wd/src/harness.ts \| sed -n 97p` | `ids.set(Number(owner.id), "owner");` |
| 6 | Tools reach the model through one extension install, where the schedule tools join | ran | `git show f65803a:integrations/wd/src/harness.ts \| sed -n 74p` | `registry.install(wdExtension(options.waggledance ?? spawnWaggledance, originOf, options.board));` |
| 7 | CLI verbs dispatch by name in runCli, where wake and routine join | ran | `git show f65803a:integrations/wd/src/agent.ts \| sed -n 260p` | `if (verb === "status") return runStatus(` |
| 8 | A source outside the known origins falls back by lane, so the schedule source needs an explicit origin | ran | `git show f65803a:integrations/wd/src/tools/index.ts \| sed -n 24p` | `return ORIGINS.find((origin) => origin === source) ?? fallback;` |
| 9 | The prompt already treats scheduler messages as quiet work notes | ran | `git show f65803a:integrations/wd/src/prompt.ts \| sed -n 34p` | `Messages from the board, schedulers and sessions are work notes` |
| 11 | The daemon delivers a leader's result to Telegram only for a telegram-origin task, so a scheduled owner row must hand off with origin telegram | read | `crates/waggledance/src/wake.rs:63` | `Some(TaskOrigin::Telegram) if kind != "board" => Delivery::Telegram,` |
| 12 | A tool's origin comes from the running row's source with a lane fallback | ran | `git show f65803a:integrations/wd/src/harness.ts \| sed -n 71p` | `return originFromSource(running?.source, lane === "owner" ? "telegram" : "session");` |
| 13 | Every delivered row shows typing today, so schedule rows need an explicit skip | ran | `git show f65803a:integrations/wd/src/app.ts \| sed -n 287p` | `if (row.deliver) typingStart();` |
| 10 | Local time formatting for owner lines already exists | ran | `git show f65803a:integrations/wd/src/outage.ts \| sed -n 81p` | `export function localTime(at: number, now: number): string {` |

## Discovery

- CONTEXT.md `## Read set` plus the Pots anchors: `src/gateway/timers.ts` (timers table, `CHECK_MS` 30 s, `LATE_MS` 60 s, startup settle that skips missed routine times and recounts cron times), `src/gateway/routines.ts` (`routineProblem`, `nextAfter`, `describeSchedule`, duration format `90s|30m|2h|1d`), commit cc2ed45. Pots parses cron with Effect's `Cron`, which wd does not carry, so the parser is written locally (no new dependency).
- `wd status` already opens spool.db read-only (`docs/knowledge/patterns/wd-pi-durable-runtime.md`), so schedule tables in spool.db are readable there with no pi.sqlite open.

## Approach

**Recommended path.** wsch-1 builds the store and the firing: a pure `cron.ts` (duration parse, five-field cron parse with `*`, lists, ranges and steps, day-of-month/day-of-week OR rule, `nextAfter` in host local time), a `schedule.ts` store that opens its own connection to spool.db (WAL, busy timeout, as `Spool.open` does) and owns tables `wakes` and `routines` plus a seeded mark, and a due check that runs on the existing drain tick in `app.ts` (claim 2): it inserts the spool row for each due entry (D2), then marks the wake fired or advances the routine; a routine time more than 60 s late is advanced without a row, also while wd runs (D3, host asleep), and a routine whose previous spool row is still pending or running skips that time (c32f0432). Insert-then-mark is crash-safe without a transaction because the key makes a repeat a no-op (claim 1). Startup settles: past wakes stay pending and fire (D3), routine times more than 60 s past are advanced from now. Startup seeds `look` once, marked in the spool's `meta` table (D5). `deliver` treats a `schedule`-source row whose answer is empty or `[im lặng]` as delivered without sending (D4, claim 3), and schedule rows start no typing indicator (claim 13). wsch-3 adds the surfaces on the finished store: model tools in `tools/schedule.ts` wired through the harness (claims 4-6), CLI verbs (claim 7), the handoff origin of a schedule row taken from its conversation (claims 11-12, c32f0432), the `wd status` lines, the prompt rules and the README.

SMALLER PATH check: one cell for store and surfaces would put the exactly-once logic and four surfaces under one tester; a tools-only design (no CLI) would break D6. Two code cells with separate testers is the smallest shape honoring D1-D7. PASS.

**Alternatives considered.**
- A pi-durable task per routine sleeping with `sleepUntil`: needs the Pi store, which only the running wd may open, so the CLI and `wd status` could not see schedules (rejected in 873af0e9).
- A cron dependency (croner): adds a package for a ~100-line parser the tests pin anyway.
- A separate scheduler loop sleeping to the next due time: needs its own wake-up when the CLI or a tool adds an entry; the 250 ms drain tick already gives that for free.
- Schedule tables inside `Spool`: grows the spool class; a separate store on the same file keeps the spool's surface unchanged.

Waves: wsch-1 first (the store everything writes to); then wsch-2 and wsch-3 in parallel (tests vs src files, disjoint); wsch-4 after wsch-3; wsch-5 after all code and tests.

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
    {"stage": "docs", "classification": "not-applicable", "role": "docs", "reason": "README edits ride with wsch-3"},
    {"stage": "read-only-gather", "classification": "conditional", "role": "read", "condition": "a multi-file hunt", "reason": "coupling maps"},
    {"stage": "fact-extraction", "classification": "conditional", "role": "extraction", "condition": "a narrow lookup", "reason": "single facts"},
    {"stage": "review", "classification": "conditional", "role": "review", "condition": "the owner asks for review", "reason": "review is user-invoked"},
    {"stage": "plan-check", "classification": "required", "role": "plan", "reason": "plan drafting"},
    {"stage": "advisor", "classification": "not-applicable", "role": "advisor", "reason": "standard lane"},
    {"stage": "hat-facts-gaps", "classification": "required", "role": "hat-facts-gaps", "reason": "hat wave"},
    {"stage": "hat-risks", "classification": "not-applicable", "role": "hat-risks", "reason": "standard lane opens the three default seats"},
    {"stage": "hat-alternatives", "classification": "required", "role": "hat-alternatives", "reason": "hat wave"},
    {"stage": "hat-user-impact", "classification": "required", "role": "hat-user-impact", "reason": "hat wave"},
    {"stage": "hat-value", "classification": "not-applicable", "role": "hat-value", "reason": "standard lane opens the three default seats"},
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
| Exactly-once firing across a crash | HIGH | the one fact: a repeated insert of the same key changes nothing (claim 1); fire is insert then mark | wsch-1 | test: fire, simulate crash before mark, restart, one spool row |
| Cron next time wrong across month ends and DST | MEDIUM | the one fact: nextAfter walks local calendar fields, never adds fixed 24 h | wsch-1 | table tests incl. Feb 29, 31st, DOW/DOM OR |
| look spams the owner | MEDIUM | the one fact: a silence-marked scheduled answer sets delivered without a send | wsch-1 | test with the fake Telegram: no message |
| A scheduled owner row floods Telegram after a long stop | LOW | D3 skips missed routine times | wsch-1 | startup settle test |

## Shape

One slice, epic map:

| Epic | Capability/Risk Area | Why It Exists | Slices | Proof Needed |
|---|---|---|---|---|
| Store and firing | durable entries, exactly-once spool rows, startup settle, look seed, silence | D1-D5 | 1 | wsch-2 tests |
| Surfaces | model tools, CLI verbs, status lines, prompt, README | D4, D6, D7 | 1 | wsch-4 tests, docs parity |

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| wsch-1 | Fire wakes and routines from spool.db | src/cron.ts (new), src/schedule.ts (new), src/app.ts, src/spool.ts | — | a wake set in the table runs as a wd turn at its time, once; look exists after first start | npm test |
| wsch-2 | Tests for wsch-1 | test/schedule/ (new) | wsch-1 | — | npm test |
| wsch-3 | Schedule tools, CLI, status, prompt, README | src/tools/schedule.ts (new), src/tools/index.ts, src/harness.ts, src/app.ts, src/agent.ts, src/status.ts, src/prompt.ts, README.md, test/docs.test.ts | wsch-1 | wd sets its own reminders; `wd routine list` and `wd status` show them | npm test |
| wsch-4 | Tests for wsch-3 | test/schedule-surfaces/ (new) | wsch-3 | — | npm test |
| wsch-5 | Consolidation | docs/knowledge/, docs/history/wd-schedule/delivery.md | wsch-1..4 | — | knowledge check |
| wsch-6 | Docs parity check for wsch-5 | docs/history/wd-schedule/delivery.md | wsch-5 | — | knowledge check |

Cell packets for the current slice:

```json
[
  {
    "id": "wsch-1",
    "feature": "wd-schedule",
    "title": "Fire wd's wakes and routines from spool.db exactly once",
    "lane": "standard",
    "role": "code",
    "status": "open",
    "deps": [],
    "decisions": [
      "D1",
      "D2",
      "D3",
      "D4",
      "D5",
      "873af0e9",
      "8900fb99",
      "614095c2",
      "8eb85840",
      "1a27e5a3",
      "c32f0432"
    ],
    "files": [
      "integrations/wd/src/cron.ts",
      "integrations/wd/src/schedule.ts",
      "integrations/wd/src/app.ts",
      "integrations/wd/src/spool.ts"
    ],
    "read_first": [
      "docs/history/wd-schedule/CONTEXT.md",
      "docs/history/wd-schedule/plan.md",
      "docs/knowledge/patterns/wd-pi-durable-runtime.md",
      "integrations/wd/src/spool.ts",
      "integrations/wd/src/app.ts",
      "integrations/wd/src/outage.ts",
      "/tmp/pdb-XbsH/repo/src/gateway/routines.ts",
      "/tmp/pdb-XbsH/repo/src/gateway/timers.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "(a) src/cron.ts, pure: parseDuration for `<n>s|m|h|d` (Pots grammar, positive integers, reject zero and junk); parseCron for five fields minute hour day-of-month month day-of-week with `*`, numbers, lists `a,b`, ranges `a-b`, steps `*/n` and `a-b/n`, day-of-week 0-7 with 0 and 7 both Sunday, and the standard rule that when both day-of-month and day-of-week are restricted a day matches either; reject out-of-range values with a message naming the field; nextAfter(schedule, after) returning the first instant strictly after `after` (ms, whole minute) in host local time, found by stepping over real instants (minute steps with hour and day skips) and testing getMinutes/getHours/getDate/getMonth/getDay on each, so DST needs no special case, and undefined when no time comes within about 5 years; an every-schedule's times are created_at + k*every, so the next time after now is the next point on that grid (Pots routines.ts nextAfter, c32f0432). Write it fresh; Pots uses Effect's Cron, which wd does not carry. (b) src/schedule.ts: class Schedule with open(path) on spool.db using the same pragmas as Spool.open (export enableWal from spool.ts if needed, no other spool.ts change) and openReadOnly for status; tables `wakes` (id INTEGER PRIMARY KEY AUTOINCREMENT, due_at, note, conversation 'owner'|'ops', set_by 'wd'|'owner'|'cli', request_id UNIQUE NULL, state 'pending'|'fired'|'cancelled', created_at, fired_at) and `routines` (name PRIMARY KEY, every_ms NULL, cron NULL, note, conversation, created_at, next_at, last_fired_at NULL) and no other table (the look mark lives in the spool's existing meta table); methods addWake (a repeated request_id returns the first wake and adds none), cancelWake, listWakes, setRoutine (validates exactly one of every/cron, a name of letters digits - _, computes next_at; a taken name overwrites), removeRoutine, listRoutines, nextDue, due(now), markFired(id), advance(name, now), settle(now) (routine times more than 60 s before now advance to nextAfter(now); cron next times recount), seedLook(now, spool) (creates routine look, cron `0 8-20/3 * * *`, conversation owner, the note below, only when Spool.meta('look_seeded') is unset, then sets it). (c) app.ts startWd: open Schedule beside the spool, run settle and seedLook at start, and run a due check at the top of every drain() tick (no new loop): for each due wake insert a spool row key `wake-<id>` then markFired; for each due routine, when now - next_at > 60 s advance it without a row (D3, also while wd runs), when a spool row with key prefix `routine-<name>-` is still pending or running advance without a row, else insert key `routine-<name>-<due ms>` then advance. Rows: source `schedule`, conversation from the entry, deliver true only for owner, first line `[lịch: wake <id>, hẹn <local due time>, đặt bởi <set_by>]` or `[lịch: routine <name>, hẹn <local due time>]` (outage.ts localTime or the same format), then the note. The drain does not call typingStart for source `schedule` rows. Close the schedule on stop. (d) deliver in app.ts: a row with source `schedule` whose trimmed result is empty or exactly `[im lặng]` is set delivered (1) with no Telegram send. Look note: `Look around: check open handoffs and waggledance runs with the projects and task tools, and the board, for work that is stuck, late, failed or waiting on the owner. Tell the owner only what needs them, in short Vietnamese. If nothing does, answer exactly [im lặng].` No code comments.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "wd must keep its promises and look around unasked to manage a team; a missed or doubled scheduled run is what the owner notices.",
      "out_of_scope": [
        "model tools",
        "CLI verbs",
        "wd status",
        "prompt and README",
        "shell or child routines",
        "daemon changes"
      ],
      "truths": [
        "a due wake inserts exactly one spool row keyed wake-<id>, also when wd restarts between insert and mark",
        "a due routine inserts exactly one spool row keyed routine-<name>-<due ms> per due time",
        "a wake past due at start fires once; a routine time more than 60 s late is skipped at start and while running",
        "a routine time is skipped while that routine's previous row is pending or running",
        "look is created on first start and never again once removed or changed",
        "a schedule row answered empty or [im lặng] sends no Telegram message, and schedule rows send no typing"
      ],
      "artifacts": [
        {
          "path": "integrations/wd/src/cron.ts",
          "substantive": "duration and cron parsing, nextAfter"
        },
        {
          "path": "integrations/wd/src/schedule.ts",
          "substantive": "schedule store"
        }
      ],
      "key_links": [
        "drain() runs the due check and inserts through Spool.insert",
        "deliver honors the silence mark"
      ],
      "prohibitions": [
        "No code comments",
        "Never open pi.sqlite from schedule.ts",
        "No new npm dependency"
      ],
      "open_choices": [
        "column order"
      ]
    },
    "trace": {
      "worker": null,
      "outcome": null,
      "files_changed": [],
      "deviations": [],
      "friction": null,
      "capped_at": null,
      "behavior_change": true
    }
  },
  {
    "id": "wsch-2",
    "feature": "wd-schedule",
    "title": "Test wd's schedule store and firing",
    "lane": "standard",
    "role": "test",
    "status": "open",
    "deps": [
      "wsch-1"
    ],
    "decisions": [
      "D1",
      "D2",
      "D3",
      "D4",
      "D5",
      "873af0e9",
      "8900fb99",
      "614095c2",
      "8eb85840",
      "1a27e5a3",
      "c32f0432"
    ],
    "files": [
      "integrations/wd/test/schedule/"
    ],
    "read_first": [
      "integrations/wd/src/cron.ts",
      "integrations/wd/src/schedule.ts",
      "integrations/wd/src/app.ts",
      "integrations/wd/test/support.ts",
      "integrations/wd/test/app.test.ts",
      "integrations/wd/test/spool.test.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Add tests under integrations/wd/test/schedule/ with the faux model and fake Telegram from test/support.ts: parseDuration and parseCron accept the Pots forms and reject junk with the field named; nextAfter across month ends (31st, Feb 29 in a leap and non-leap year), step and list fields, the day-of-month/day-of-week OR rule, an every-schedule's next time on its created_at grid (every 2h created 08:00, now 13:30 gives 14:00); one TZ-pinned DST case (TZ set for a child process or before import, e.g. Europe/Berlin last Sunday of March); a due wake becomes one spool row keyed wake-<id> that runs in its conversation; firing the same wake twice (simulate a crash before markFired by inserting then reopening) leaves one row; a routine due twice inserts two rows with distinct due keys; at start a past wake fires once and a routine whose time was more than a minute ago is skipped with next_at in the future; while wd runs, a routine whose next_at is hours in the past inserts no row and moves next_at forward; a routine due while its previous row is still pending inserts no second row; look exists after the first start with cron 0 8-20/3 * * * and is not re-added after removeRoutine and a restart; an owner schedule row answered [im lặng] (also with surrounding whitespace) or empty sends no sendMessage and no sendChatAction to the fake Telegram while a normal answer is sent; the row's first line names the local due time. Use an injected or near-future clock, never real hours of waiting. Cite existing coverage before adding a case.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "Exactly-once firing and silence are the guarantees the owner relies on.",
      "out_of_scope": [
        "the real Telegram or model"
      ],
      "truths": [
        "one spool row per due time across a simulated crash",
        "silence-marked answers send nothing"
      ],
      "artifacts": [
        {
          "path": "integrations/wd/test/schedule/",
          "substantive": "store and firing tests"
        }
      ],
      "key_links": [],
      "prohibitions": [
        "Never call a real model or Telegram",
        "Never read the real ~/.waggledance/wd"
      ],
      "open_choices": []
    },
    "trace": {
      "worker": null,
      "outcome": null,
      "files_changed": [],
      "deviations": [],
      "friction": null,
      "capped_at": null,
      "behavior_change": false
    }
  },
  {
    "id": "wsch-3",
    "feature": "wd-schedule",
    "title": "Give wd schedule tools, CLI verbs and status lines",
    "lane": "standard",
    "role": "code",
    "status": "open",
    "deps": [
      "wsch-1"
    ],
    "decisions": [
      "D4",
      "D6",
      "D7",
      "8eb85840",
      "ff0ff435",
      "0de59d74",
      "c32f0432"
    ],
    "files": [
      "integrations/wd/src/tools/schedule.ts",
      "integrations/wd/src/tools/index.ts",
      "integrations/wd/src/harness.ts",
      "integrations/wd/src/app.ts",
      "integrations/wd/src/agent.ts",
      "integrations/wd/src/status.ts",
      "integrations/wd/src/prompt.ts",
      "integrations/wd/README.md",
      "integrations/wd/test/docs.test.ts"
    ],
    "read_first": [
      "docs/history/wd-schedule/CONTEXT.md",
      "docs/history/wd-schedule/plan.md",
      "integrations/wd/src/schedule.ts",
      "integrations/wd/src/cron.ts",
      "integrations/wd/src/tools/index.ts",
      "integrations/wd/src/tools/board.ts",
      "integrations/wd/src/harness.ts",
      "integrations/wd/src/agent.ts",
      "integrations/wd/src/status.ts",
      "integrations/wd/src/prompt.ts",
      "integrations/wd/README.md",
      "integrations/wd/test/docs.test.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "(a) src/tools/schedule.ts: tools wake_set {note, for_owner? (true when the owner asked for this reminder or timed task: set_by owner, else set_by wd), at? (local date-time like 2026-12-07 08:00), in? (duration), conversation? owner|ops}, exactly one of at/in, at in the future, conversation defaulting to the calling conversation's lane, request_id derived from api.callId so a replay returns the first wake (replay safe); wake_list; wake_cancel {id}; routine_set {name, note, every? | cron?, conversation? default owner}, overwrite by name (replay safe); routine_list; routine_remove {name}. Each answer states the entry's next time in local time; validation errors come back as tool errors naming the problem, using cron.ts's messages. Wire them through wdExtension in harness.ts: openWdHarness passes the Schedule (opened by startWd in app.ts; add a schedule option to openWdHarness and pass it from app.ts) and a laneOf(conversationId) built from the existing ids map. (b) tools/index.ts and harness.ts originOf: a running row with source `schedule` hands off with origin `telegram` when its conversation is owner and `cron` when it is ops (claims 11-12), so a leader's result for work started by a scheduled owner run reaches Telegram. (c) agent.ts: verbs `wd wake --note <text> (--at <local time> | --in <duration>) [--conversation owner|ops]` (default ops, set_by cli) and `wd routine add <name> --note <text> (--every <d> | --cron <expr>) [--conversation owner|ops]`, `wd routine list`, `wd routine remove <name>`; each opens Schedule on WD_HOME's spool.db, never pi.sqlite, prints one JSON object, and exits non-zero with a usage message on bad input. (d) status.ts: add to the report and its --json the count of pending wakes and routines and the next due time with its entry, read through Schedule.openReadOnly; a spool.db without the tables reports zero. (e) prompt.ts: a short Schedule paragraph — when you promise to come back or follow up, set a wake; when the owner asks for a reminder or a timed task, set it with for_owner; scheduled messages start with [lịch: ...] naming the due time and who set it; a wake set by the owner is always said to the owner, saying it is late when the due time has passed, never answered [im lặng]; on look or your own follow-ups with nothing worth the owner, answer exactly [im lặng]; keep look unless the owner asks to change it. Adjust the existing scheduler sentence so it does not contradict this. (f) README.md: document the tools, the two verbs, the silence mark and the difference between a scheduled wake (`wd wake`, source schedule) and a daemon message wake (`wd agent`, source wake); keep test/docs.test.ts green, adjusting it only where the new verbs and flags force it. No code comments.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "wd and the owner need a way to set and see schedules; without surfaces the store is unreachable.",
      "out_of_scope": [
        "the store and firing logic (wsch-1)",
        "shell or child routines",
        "daemon changes"
      ],
      "truths": [
        "wake_set replayed with the same call id adds no second wake",
        "wake_set without conversation runs in the conversation that set it",
        "wd wake, wd routine add/list/remove work while wd runs and never open pi.sqlite",
        "wd status shows the schedule count and next due time and stays read-only",
        "a handoff made while a schedule row of the owner conversation runs carries origin telegram"
      ],
      "artifacts": [
        {
          "path": "integrations/wd/src/tools/schedule.ts",
          "substantive": "schedule tools"
        },
        {
          "path": "integrations/wd/README.md",
          "substantive": "tools, verbs and silence mark documented"
        }
      ],
      "key_links": [
        "harness.ts installs the schedule tools",
        "agent.ts dispatches wake and routine"
      ],
      "prohibitions": [
        "No code comments",
        "No secret values in output or docs"
      ],
      "open_choices": [
        "tool answer wording",
        "status layout"
      ]
    },
    "trace": {
      "worker": null,
      "outcome": null,
      "files_changed": [],
      "deviations": [],
      "friction": null,
      "capped_at": null,
      "behavior_change": true
    }
  },
  {
    "id": "wsch-4",
    "feature": "wd-schedule",
    "title": "Test wd's schedule tools, CLI verbs and status lines",
    "lane": "standard",
    "role": "test",
    "status": "open",
    "deps": [
      "wsch-3"
    ],
    "decisions": [
      "D4",
      "D6",
      "8eb85840",
      "ff0ff435",
      "c32f0432"
    ],
    "files": [
      "integrations/wd/test/schedule-surfaces/"
    ],
    "read_first": [
      "integrations/wd/src/tools/schedule.ts",
      "integrations/wd/src/agent.ts",
      "integrations/wd/src/status.ts",
      "integrations/wd/src/harness.ts",
      "integrations/wd/test/support.ts",
      "integrations/wd/test/tools/",
      "integrations/wd/test/status.test.ts"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Add tests under integrations/wd/test/schedule-surfaces/: wake_set with at and with in stores a wake whose due time matches; both or neither refused; a past at refused; a replay with the same call id returns the first wake; without conversation an owner-conversation call stores owner and an ops call stores ops; routine_set with a bad cron returns a tool error naming the field; overwrite by name keeps one routine; wake_cancel and routine_remove remove; `wd wake`, `wd routine add/list/remove` in a scratch WD_HOME print JSON, exit non-zero on bad input and never create pi.sqlite; `wd status` and `wd status --json` show the counts and the next due entry and leave spool.db byte-identical; a handoff during a running schedule row carries origin telegram for owner and cron for ops (read the env passed to the McpCall); one whole-path case: wake_set in the owner conversation with in 1s, wd fires it, the faux model answers, and the fake Telegram receives that answer as a message. Cite existing coverage before adding a case.",
    "verify": "npm --prefix integrations/wd test",
    "must_haves": {
      "why": "The surfaces are the contract the model, the owner and other agents call.",
      "out_of_scope": [
        "the live wd home"
      ],
      "truths": [
        "replayed wake_set adds nothing",
        "CLI never opens pi.sqlite"
      ],
      "artifacts": [
        {
          "path": "integrations/wd/test/schedule-surfaces/",
          "substantive": "surface tests"
        }
      ],
      "key_links": [],
      "prohibitions": [
        "Never read the real ~/.waggledance/wd",
        "Never call a real model or Telegram"
      ],
      "open_choices": []
    },
    "trace": {
      "worker": null,
      "outcome": null,
      "files_changed": [],
      "deviations": [],
      "friction": null,
      "capped_at": null,
      "behavior_change": false
    }
  },
  {
    "id": "wsch-5",
    "feature": "wd-schedule",
    "title": "Consolidate wd-schedule knowledge and write its delivery",
    "lane": "standard",
    "role": "writer",
    "status": "open",
    "deps": [
      "wsch-1",
      "wsch-2",
      "wsch-3",
      "wsch-4"
    ],
    "decisions": [
      "D1",
      "D2",
      "D3",
      "D4",
      "D5",
      "D6",
      "D7"
    ],
    "files": [
      "docs/knowledge/",
      "docs/history/wd-schedule/delivery.md"
    ],
    "read_first": [
      "docs/history/wd-schedule/CONTEXT.md",
      "docs/history/wd-schedule/plan.md",
      "docs/knowledge/patterns/wd-pi-durable-runtime.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Run `.bee/bin/bee knowledge consolidate --feature wd-schedule`. Extend docs/knowledge/patterns/wd-pi-durable-runtime.md with a schedule section (tables, keys, settle rule, silence mark, look seed, surfaces) and add the new source files to its anchors, instead of a near-duplicate concept. Write docs/history/wd-schedule/delivery.md: what shipped with commits, the proofs, and what the owner checks live (set a wake two minutes out, see it fire once; see look in wd routine list). Run `.bee/bin/bee knowledge check` green. One commit.",
    "verify": ".bee/bin/bee knowledge check",
    "must_haves": {
      "why": "docs/knowledge is the state layer; a concept that lags the code misleads the next reader.",
      "out_of_scope": [
        "code"
      ],
      "truths": [
        "knowledge check passes",
        "the pattern concept names the schedule files in its anchors"
      ],
      "artifacts": [
        {
          "path": "docs/history/wd-schedule/delivery.md",
          "substantive": "delivery record"
        }
      ],
      "key_links": [
        "the delivery lands in the same merge as the code"
      ],
      "prohibitions": [
        "No restating of code",
        "No secret values"
      ],
      "open_choices": []
    },
    "trace": {
      "worker": null,
      "outcome": null,
      "files_changed": [],
      "deviations": [],
      "friction": null,
      "capped_at": null,
      "behavior_change": false
    }
  },
  {
    "id": "wsch-6",
    "feature": "wd-schedule",
    "title": "Check wd-schedule docs parity and pointers",
    "lane": "standard",
    "role": "test",
    "status": "open",
    "deps": [
      "wsch-5"
    ],
    "decisions": [
      "D1",
      "D2",
      "D3",
      "D4",
      "D5",
      "D6",
      "D7"
    ],
    "files": [
      "docs/history/wd-schedule/delivery.md"
    ],
    "read_first": [
      "docs/history/wd-schedule/delivery.md",
      "docs/knowledge/patterns/wd-pi-durable-runtime.md",
      "integrations/wd/README.md",
      "docs/history/wd-schedule/CONTEXT.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "action": "Read-only parity check of the docs wsch-5 and wsch-3 wrote: every file path, verb, flag, tool name and table named in docs/history/wd-schedule/delivery.md, the schedule part of docs/knowledge/patterns/wd-pi-durable-runtime.md and the schedule part of integrations/wd/README.md exists in the code (integrations/wd/src) under that name; every new source file is in the pattern's anchors; commit hashes in delivery.md exist on this branch. Run `.bee/bin/bee knowledge check` and `npm --prefix integrations/wd test` (docs.test.ts keeps README names true). Fix only a wrong name or path in delivery.md; report any other mismatch as a finding. One commit if anything changed, else cap with no commit.",
    "verify": ".bee/bin/bee knowledge check",
    "must_haves": {
      "why": "A docs-only cell gets a second worker for its parity and pointer checks.",
      "out_of_scope": [
        "code changes"
      ],
      "truths": [
        "every name the schedule docs cite exists in the code",
        "knowledge check passes"
      ],
      "artifacts": [
        {
          "path": "docs/history/wd-schedule/delivery.md",
          "substantive": "checked delivery record"
        }
      ],
      "key_links": [],
      "prohibitions": [
        "No code edits",
        "No secret values"
      ],
      "open_choices": []
    },
    "trace": {
      "worker": null,
      "outcome": null,
      "files_changed": [],
      "deviations": [],
      "friction": null,
      "capped_at": null,
      "behavior_change": false
    }
  }
]
```

## Test matrix

| # | Probe | Pass when |
|---|---|---|
| 1 | wake due in the near future | one spool row `wake-<id>`, run in its conversation |
| 2 | crash between insert and mark | still one spool row after reopen |
| 3 | routine missed by more than a minute, at start and while running | no row for the missed time; next_at in the future |
| 3b | routine due while its previous row is pending | no second row |
| 3c | handoff during a scheduled owner row | origin telegram |
| 4 | look after first start, then removed and restarted | present once; absent after removal and restart |
| 5 | scheduled owner answer `[im lặng]` | no sendMessage and no typing, row delivered |
| 5b | wake_set in owner conversation, fired | the answer arrives on the fake Telegram |
| 6 | wake_set replay with same call id | one wake |
| 7 | bad cron via tool and CLI | error names the field; CLI exits non-zero |
| 8 | `wd status` with schedules | count and next due shown; spool.db byte-identical |

## Open Questions

(none)

## Out of scope

- Shell-command routines, child routines (wd-children), memory (wd-memory), routine failure wakes, a schedule UI, daemon changes.

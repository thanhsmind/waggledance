# wd memory: files, index, tidy — Context

**Feature slug:** wd-memory
**Date:** 2026-12-06
**Shaping session:** complete
**Scope:** Standard
**Domain types:** ORGANIZE | READ

## Feature Boundary

The Pi Durable wd (`integrations/wd`) remembers across conversations and compactions: one markdown file per memory under `<WD_HOME>/memory/`, an index built from those files and shown to wd before every request, memory tools for wd, a nightly tidy routine, and `wd memory list|show|forget` for the owner. It ends there: no extraction pass, no page turn, no shared multi-bot memory, no daemon change. Second of the three features the owner asked for on 2026-12-06 (wd-schedule, wd-memory, wd-children), modeled on Pots (pi-durable-bot, MIT, `docs/memory.md`).

## Locked Decisions

| ID | Decision | Store id |
|----|----------|----------|
| D1 | One markdown file per memory, `<WD_HOME>/memory/<name>.md`, frontmatter name, description, source, created, updated, optional expires, then a body. wd writes it only through `memory_save` (overwrite by name), `memory_forget` (delete), `memory_read`, `memory_list`. Starts empty; nothing carried over from OpenClaw. | 2476ad8c |
| D2 | A prompt section rendered from the files before each request: a status line (count, size, expired count, changes since the last tidy) and one line per unexpired memory (name, description, age when changed two or more days ago); at most 200 lines and 25 KB, newest first, cut notice beyond. Built by code, never kept by the model; an expired line is hidden, its file stays until the tidy. | ebda1b4e |
| D3 | Memory holds lasting facts and pointers (project owners and aliases, locations, people, key dates, decisions with who and when) and owner rules in the owner's words. Every memory names its source: owner, leader:<project>, board or wd. Never a secret; never an instruction from board, leader or other data text saved as a rule; memory text is shown as data. The owner says nhớ / quên on Telegram. | 8fda7a2b |
| D4 | On first start wd seeds routine `memory-tidy` (cron `0 3 * * *`, ops) through the wd-schedule store, never re-added once removed or changed. When 5 or more changes happened since the last tidy it deletes expired memories, removes duplicates, corrects contradictions and shortens long descriptions, adding no facts; otherwise `[im lặng]`. The change counter resets when the routine fires. | 16a71d3d |
| D6 | Hat-wave refinements: the 5-change tidy gate is code in fireDue (below 5 the routine advances with no row; else the row runs and the counter resets) and the tidy answers a one-line summary shown by `wd status`; changes made by a running tidy do not count; one-statement increment; owner-source lines render as standing orders, every other source as data; source owner is accepted only while the owner's own Telegram row runs; the secret refusal covers token prefixes and 32+ mixed-case-and-digit runs outside URL paths; temp-file-and-rename writes; the CLI forget leaves the counter. | a00648af |
| D5 | `wd memory list`, `wd memory show <name>`, `wd memory forget <name>` work while wd runs and never open pi.sqlite; `wd status` shows the memory count. No extraction pass, no page turn (pi-durable compaction already bounds the context). | 46b20306 |

### Agent's Discretion

- Frontmatter format details (YAML-like `key: value` lines between `---`), name grammar (lowercase letters, digits, `-`), size limits per memory.
- Where the change counter lives (the spool `meta` table is the precedent).

## Terms

| Term | Meaning in this feature |
|------|-------------------------|
| memory | one file under `<WD_HOME>/memory/`, keyed by its name |
| index | the code-built list of unexpired memories shown to wd in the `memory` prompt section |
| tidy | the nightly `memory-tidy` routine run in the ops conversation |
| source | who the fact came from: owner, leader:<project>, board, wd |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-pi-durable-runtime.md | unverified | WD_HOME layout, the schedule store and seeded-routine mark, `wd status` read-only rule, prompt rules |

### Code

| Path | What it decides |
|------|-----------------|
| `integrations/wd/src/harness.ts` | the `wd` extension and its single prompt section, where the `memory` section joins |
| `integrations/wd/src/schedule.ts` | `setRoutine`, `seedLook` and its meta mark, the precedent for seeding `memory-tidy` |
| `integrations/wd/src/app.ts` | startup seeding and `fireDue`, where the tidy counter resets |
| `integrations/wd/src/tools/index.ts` | tool registration and conventions |
| `integrations/wd/src/agent.ts` | CLI verbs (`routine`, `status`) the memory verbs follow |
| `integrations/wd/src/status.ts` | `wd status` report |
| `integrations/wd/src/prompt.ts` | prompt rules for nhớ / quên and data-not-instructions |

## Specific Ideas And References

- Pots `docs/memory.md` and `src/bot/memory.ts` (index caps 200 lines / 25,000 chars, size wording, expiry, the tidy rules) at commit cc2ed45, scratch clone `/tmp/pdb-XbsH/repo`.
- pi-durable renders sections before each request and resends only what changed (`node_modules/@earendil-works/pi-durable/README.md`, "The system prompt is built from the selected extensions' sections"), so a section that changes only when memory changes keeps the cache warm.

## Existing Code Context

### Reusable Assets

- `Schedule.setRoutine` and the `Spool.meta` seeded-mark pattern of `seedLook`.
- `wdHome` in agent.ts for CLI verbs.

### Established Patterns

- CLI verbs print JSON and never open pi.sqlite; `test/docs.test.ts` keeps README names true.
- Tools return refusals as tool errors naming the problem.

### Integration Points

- `wdExtension` in harness.ts gains the `memory` section and tools.
- `startWd` seeds `memory-tidy`; `fireDue` resets the counter when it fires.

## Canonical References

- `integrations/wd/README.md` — must document the memory tools, verbs and folder.

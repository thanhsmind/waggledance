# beehive-ops-skill — CONTEXT

Task: waggledance#t-060d45 from wd. The owner asked the waggledance leader to
write a skill that tells wd when and how to run Beehive (bee) operations across
projects: upgrade the fleet or one project, and onboard a new project. The task
writes the skill only; it runs no upgrade and no onboard.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-pi-durable-runtime.md | pattern | wd reads only its prompt and memory; memory limits and secret check |
| docs/knowledge/work/bee-bulk-upgrade/bulk-upgrade.md | active | skip order, outcomes, surfaces, timeout of the bulk upgrade |

### Code

| Path | What it decides |
|------|-----------------|
| `integrations/wd/src/tools/index.ts` | wd's tool set: no upgrade tool, no shell |
| `integrations/wd/src/memory.ts` | memory save limits (body 8192 bytes, description 200) and secret refusal |
| `crates/waggledance-core/src/bee_upgrade.rs` | skip rules including `live bee session` |
| `crates/waggledance-core/src/bee.rs` | session liveness window `SESSION_LIVE_MINUTES` |

Also read: `waggledance --help`, `waggledance bee upgrade --help`,
`waggledance register --help`, `.bee/bin/bee onboard --help`, and the fleet
v2.129.0 task briefs from wd held in this repo's local bee session records
(`.bee/sessions/`, gitignored): t-66a136, t-5b6f7a.

## Decisions

- **D1 — wd has no skill loader.** wd reads only its fixed prompt
  (`integrations/wd/src/prompt.ts`) and its memory files under
  `<WD_HOME>/memory/`; it has no file, shell or skill tool. So the skill ships
  as two artifacts with one home each: the full runbook
  `.claude/skills/beehive-ops/SKILL.md`, which the waggledance leader loads as
  a project skill, and a short wd card `.claude/skills/beehive-ops/wd-card.md`
  that wd stores as memory `beehive-ops` and reads with `memory_read`. Adding a
  skill section to `prompt.ts` was rejected for this task: it is a code change
  that every wd request pays for, and it is a follow-up the owner can ask for.
- **D2 — wd never runs an upgrade or an onboard.** wd's tools have no
  `waggledance_bee_upgrade` and no shell (`createWdTools`). wd hands fleet and
  single-project upgrades to the `waggledance` leader, and onboarding of a new
  repo to the `beehive` leader; a repo-local blocker (dirty files, doctor
  hooks, stale claims) goes to that repo's owning leader or the owner.
- **D3 — activation goes through wd's own memory tool.** The card is saved by
  wd with `memory_save` (source `wd`, or `owner` when the owner says nhớ on
  Telegram). No session writes `<WD_HOME>/memory/` by hand: the file is wd's
  store and the bee write guard refuses paths outside the worktree.
- **D4 — no version is stable forever.** The skill names v2.129.0 only as the
  fleet run its lessons came from; the target version is re-read every run
  from the bee source and the dry-run report.

## Out of scope

- Running any upgrade or onboard, registering a project, editing guards.
- A wd skill loader or prompt change (follow-up, owner's call).

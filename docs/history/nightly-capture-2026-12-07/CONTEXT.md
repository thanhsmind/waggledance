# nightly-capture-2026-12-07 — context

Nightly upkeep, key `nightly-capture:waggledance:2026-12-07`, window (2026-12-06 23:30, 2026-12-07 23:30] Asia/Ho_Chi_Minh. The only activity in the window is feature wd-hive-model (390df66, 9660b12, merge 4f73de5). Its knowledge already landed in 390df66 and matches the code. One stable fact it exposed is not yet recorded: `wd status` names the model by its own lookup, so after the default changes it does not show what an already running wd uses.

## Feature Boundary

Docs only: one sentence in `docs/knowledge/patterns/wd-pi-durable-runtime.md`. No code, no backlog, no older capture stubs, no SOUL, no restart of the live wd.

## Locked Decisions

| ID | Decision |
|---|---|
| D1 | Record that `wd status` resolves the model as `WD_MODEL` in its own environment, then `WD_MODEL` in the env file, then `DEFAULT_MODEL` from its own source, so it reports what a wd started now would use, not what a running wd started before a default change uses. |

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-pi-durable-runtime.md | pattern | holds the `wd status` read-when bullet and the wd-hive-model default |

### Code

| Path | What it decides |
|------|-----------------|
| `integrations/wd/src/status.ts` | `modelInUse` order: environment, env file, default |
| `integrations/wd/src/config.ts` | `DEFAULT_MODEL` is the hive model |

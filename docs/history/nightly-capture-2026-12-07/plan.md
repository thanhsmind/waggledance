# nightly-capture-2026-12-07 — plan

Lane docs, one slice, two cells: the writer, then an independent test-role checker that shares no context with it (rev 2: merge requires a test-role dependent).

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | `wd status` resolves the model from its own environment, then the env file, then its own default | read | integrations/wd/src/status.ts:109 | `if (env.WD_MODEL !== undefined && env.WD_MODEL !== "") return { name: env.WD_MODEL, from: "environment" };` |
| 2 | The default model is the hive model | read | integrations/wd/src/config.ts:25 | `export const DEFAULT_MODEL = "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017";` |

## Cells

- **nc-2 (test)**: an independent read-only parity check of nc-1's sentence against `integrations/wd/src/status.ts`, `integrations/wd/src/config.ts` and `integrations/wd/src/main.ts`, plus `bee knowledge check`.
- **nc-1 (docs)**: in the `wd status` read-when bullet of `docs/knowledge/patterns/wd-pi-durable-runtime.md`, add that `wd status` names the model by its own lookup and so does not show what a wd started before a default change is running (D1).

```json
[
 {"id":"nc-1","feature":"nightly-capture-2026-12-07","title":"Record that wd status names the model by its own lookup","lane":"small","role":"docs","deps":[],
  "files":["docs/knowledge/patterns/wd-pi-durable-runtime.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Add D1 of docs/history/nightly-capture-2026-12-07/CONTEXT.md to the wd status read-when bullet of the wd-pi-durable-runtime pattern.",
  "verify":".bee/bin/bee knowledge search --text \"wd status own lookup restart default\"",
  "read_first":["docs/history/nightly-capture-2026-12-07/CONTEXT.md"],
  "must_haves":{"truths":["the bullet says wd status does not show the model of a wd started before a default change"],"artifacts":[{"path":"docs/knowledge/patterns/wd-pi-durable-runtime.md","substantive":"one sentence"}],"key_links":[],"prohibitions":["No code comments"],"open_choices":[]}},
 {"id":"nc-2","feature":"nightly-capture-2026-12-07","title":"Check the wd status sentence against the code","lane":"small","role":"test","deps":["nc-1"],
  "files":["docs/knowledge/patterns/wd-pi-durable-runtime.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Read-only: check every claim of nc-1's sentence in the wd status bullet of docs/knowledge/patterns/wd-pi-durable-runtime.md against integrations/wd/src/status.ts, config.ts and main.ts, and run bee knowledge check; report PASS or FAIL with file:line per claim.",
  "verify":".bee/bin/bee knowledge check",
  "read_first":["docs/history/nightly-capture-2026-12-07/CONTEXT.md"],
  "must_haves":{"truths":["each claim of the sentence has a code anchor"],"artifacts":[],"key_links":[],"prohibitions":["No edits"],"open_choices":[]}}
]
```

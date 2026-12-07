# nightly-capture-2026-12-07 — plan

Lane docs, one slice, one cell. Throughput: one sentence in one concept; no tester, the parity check is the cell's proof.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | `wd status` resolves the model from its own environment, then the env file, then its own default | read | integrations/wd/src/status.ts:109 | `if (env.WD_MODEL !== undefined && env.WD_MODEL !== "") return { name: env.WD_MODEL, from: "environment" };` |
| 2 | The default model is the hive model | read | integrations/wd/src/config.ts:25 | `export const DEFAULT_MODEL = "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017";` |

## Cells

- **nc-1 (docs)**: in the `wd status` read-when bullet of `docs/knowledge/patterns/wd-pi-durable-runtime.md`, add that `wd status` names the model by its own lookup and so does not show what a wd started before a default change is running (D1).

```json
[
 {"id":"nc-1","feature":"nightly-capture-2026-12-07","title":"Record that wd status names the model by its own lookup","lane":"small","role":"docs","deps":[],
  "files":["docs/knowledge/patterns/wd-pi-durable-runtime.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Add D1 of docs/history/nightly-capture-2026-12-07/CONTEXT.md to the wd status read-when bullet of the wd-pi-durable-runtime pattern.",
  "verify":".bee/bin/bee knowledge search --text \"wd status own lookup restart default\"",
  "read_first":["docs/history/nightly-capture-2026-12-07/CONTEXT.md"],
  "must_haves":{"truths":["the bullet says wd status does not show the model of a wd started before a default change"],"artifacts":[{"path":"docs/knowledge/patterns/wd-pi-durable-runtime.md","substantive":"one sentence"}],"key_links":[],"prohibitions":["No code comments"],"open_choices":[]}}
]
```

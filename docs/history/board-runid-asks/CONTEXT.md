# board-runid-asks — CONTEXT

Follow-up of supervisor-board (sup-20261209-8aa6). A run that is blocked on a
permission but has no request id gives no ask on `waggledance board`. The supervisor
cannot see it or answer it.

## Locked decisions

D1. **A run id works as a corr.** `runs_for_corr(corr)` also matches the run whose
`id` is `corr`, and runs whose `request_id` starts with `<corr>:`. Those are the
reply runs that `waggledance task <run id> reply` queues. So every task verb accepts
a run id where it takes a corr: `reply`, `redo`, `accept`, `allow` and `deny`.

D2. **A blocked run with no request id shows as an ask.** The ask's `corr` is the run
id, and its `answer_with` is `waggledance task <run id> allow`. This adds no field to
the W2 JSON.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/supervisor-board.md | pattern | the ask sources and the known limit this removes |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance-core/src/repository.rs` | `runs_for_corr` |
| `crates/waggledance/src/board.rs` | `build_asks` |

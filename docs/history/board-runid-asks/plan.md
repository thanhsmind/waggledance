# board-runid-asks — plan

## Summary

Lane small, one slice and two cells. bra-1 lets a run id stand in as a corr in the
store lookup, and gives a blocked run with no request id an ask on the board. bra-2 is
an independent tester that shares no context with bra-1. Situation:
skills/bee-planning/playbooks/feature/feature.md.

architect skipped: a single SQL widening plus one filter change. statechart skipped:
there is no event-order flow.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | `runs_for_corr` matches request ids only | read | crates/waggledance-core/src/repository.rs:378 | `"WHERE request_id=?1 OR substr(request_id,1,length(?1)+1)=?1\|\|':'` |
| 2 | The board drops a blocked run that has no request id | read | crates/waggledance/src/board.rs:249 | `.filter_map(\|r\| Some((r, corr_of(r.request_id.as_deref()?)?)))` |

## Cells

```json
[
 {"id":"bra-1","feature":"board-runid-asks","title":"Let a run id stand in for a corr, so a blocked run without a request id shows as an ask","lane":"small","role":"code","deps":[],
  "files":["crates/waggledance-core/src/repository.rs","crates/waggledance/src/board.rs","docs/knowledge/patterns/supervisor-board.md","docs/waggledance-supervisor-skill-template.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Per D1, D2 of docs/history/board-runid-asks/CONTEXT.md. (1) repository.rs runs_for_corr: also match `id=?1`, keeping newest-first order; add a store test showing a run id returns that run plus a later run whose request_id is `<run id>:1`. (2) board.rs build_asks: a blocked open run with no request id (or an empty one) gives an ask with corr = run id, id `b-<run_id>`, answer_with `waggledance task <run id> allow`, summary as for the other blocked asks; the dedupe against permission rows compares that corr too; update the board unit test that asserted the skip. (3) docs: in docs/knowledge/patterns/supervisor-board.md replace the known limit about blocked runs without a request id with the new rule (a run id stands in as the corr, every task verb accepts it); in docs/waggledance-supervisor-skill-template.md remove the sentence saying such a run gives no ask (keep the advice to pass a request id). No code comments.",
  "verify":"cargo test --profile fast -p waggledance-core runs_for_corr && cargo test --profile fast -p waggledance board::",
  "decisions":[],
  "read_first":["docs/history/board-runid-asks/CONTEXT.md","docs/knowledge/patterns/supervisor-board.md"],
  "must_haves":{"truths":["a blocked run with no request id appears on the board with answer_with waggledance task <run id> allow","runs_for_corr(<run id>) returns that run"],"artifacts":[{"path":"crates/waggledance/src/board.rs","substantive":"run-id corr for blocked asks"}],"key_links":[],"prohibitions":["No code comments"],"open_choices":[],"why":"a permission wait the supervisor cannot see is a wait nobody answers","out_of_scope":["new JSON fields","heartbeat or watcher changes"]}},
 {"id":"bra-2","feature":"board-runid-asks","title":"Independently test run-id corrs on the board and the task verbs","lane":"small","role":"test","deps":["bra-1"],
  "files":["crates/waggledance/src/mcp.rs","crates/waggledance/src/board.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Read CONTEXT D1-D2 and bra-1's diff. Add tests: in mcp.rs, `allow` with a run id as corr (no request id, pane paseo:<leader>) permits that leader's pending request through the fake Paseo, and `reply` with a run id queues `<run id>:1` as a follow_up_of that run; in board.rs, a blocked run with a request id and a tracked permission row still gives one ask. Fix only tests; report a production defect instead. Report PASS/FAIL per must_have with file:line. No code comments.",
  "verify":"cargo test --profile fast -p waggledance mcp:: && cargo test --profile fast -p waggledance board::",
  "decisions":[],
  "read_first":["docs/history/board-runid-asks/CONTEXT.md","docs/history/board-runid-asks/plan.md"],
  "must_haves":{"truths":["waggledance task <run id> allow answers a blocked run that has no request id"],"artifacts":[],"key_links":[],"prohibitions":["No production code edits","No code comments"],"open_choices":[],"why":"a code cell never certifies itself","out_of_scope":["production code edits"]}}
]
```

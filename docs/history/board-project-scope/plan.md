# board-project-scope — plan

Lane: small, bugfix. One cell, done by the leader (same shape as dismiss-runid-ask:
a one-function fix in `board.rs` with a cheap local test).

- bps-1: scope `board::read` rows to the cwd project (CONTEXT D1-D3), red test first,
  then the fix, then the knowledge note. Proof: targeted `cargo test -p waggledance
  board` + clippy, `bee test` once at the end; live: `waggledance board --json --cwd
  <a non-waggledance registered root>` on the fresh fast build shows only that
  project's rows, and `--cwd` the waggledance root still shows every project.

## Cells

```json
[
 {"id":"bps-1","feature":"board-project-scope","title":"Scope board requests and asks to the cwd project","lane":"small","role":"test","status":"open","deps":[],
  "read_first":["docs/history/board-project-scope/CONTEXT.md","crates/waggledance/src/board.rs","docs/knowledge/patterns/supervisor-board.md"],
  "must_haves":{"truths":["A board read from a non-waggledance project lists only that project's requests and asks","The waggledance project's board still lists every project's rows","An unregistered cwd lists no rows"],"artifacts":[{"path":"crates/waggledance/src/board.rs","substantive":"project scope filter in read and its tests"}],"key_links":["supervisor-board.md states the scope"],"prohibitions":["No code comments","No MCP change"]},
  "files":["crates/waggledance/src/board.rs","docs/knowledge/patterns/supervisor-board.md"],
  "action":"In board::read keep every row only when the cwd project id is waggledance; otherwise keep only requests and asks whose project_id equals the cwd project; an unregistered cwd gets none. Red test first. Update docs/knowledge/patterns/supervisor-board.md.",
  "verify":"PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance board",
  "affects_skills":[],"affects_specs":["docs/knowledge/patterns/supervisor-board.md"]}
]
```

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | requests come from every open run | read | crates/waggledance/src/board.rs:111 | `requests: build_requests(&open),` |
| 2 | asks come from every question, permission and blocked run | read | crates/waggledance/src/board.rs:91 | `let questions = engine.unanswered_questions()?;` |
| 3 | the MCP server has no board tool | read | crates/waggledance/src/mcp.rs:176 | tool names: projects, bee_upgrade, upkeep_sweep, bee_config, ask_state, dispatch, await, runs, task |
| 4 | the waggledance project id is `waggledance` | ran | `waggledance projects --full` | `"id":"waggledance","name":"waggledance"` |

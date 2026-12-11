# mcp-output-budget — plan

Lane: small. Decisions: `CONTEXT.md` D1-D4.

architect skipped: four independent caps on existing payloads, each a field
added beside the rows it caps; no new type crosses a boundary.
tutorial skipped: no new API, only optional arguments on existing tools.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | The run list fetches up to 100 runs per project and caps nothing overall | read | crates/waggledance/src/mcp.rs:2480 | `match engine.list_runs(pid, RUNS_LIST_LIMIT) {` |
| 2 | The one-project ask_state answer carries every session | read | crates/waggledance/src/mcp.rs:729 | `"structuredContent": { "project": digest }` |
| 3 | The rollup already drops sessions, so attention is what stays heavy | read | crates/waggledance/src/mcp.rs:752 | `map.remove("sessions");` |
| 4 | await returns the whole delta to MCP callers | read | crates/waggledance/src/mcp.rs:2409 | `"delta": outcome.delta,` |
| 5 | Payload sizes today: runs 405,830, state waggledance 200,889, rollup 40,613 bytes | ran | waggledance runs/state --full \| wc -c | `runs full=405830` |

## Throughput checkpoint

- Blocking first steps: n/a — gate auto-approved under full bypass.
- Independent workstreams: one file pair (`mcp.rs`, `agent_cli.rs`); the
  four caps share handlers and tests, so one implementer.
- Shared mutable state: n/a — read-only payload shaping.
- Smallest safe decomposition: mob-1 implementer, mob-2 independent tester.

## Cells

- mob-1 (code): D1-D4 in `mcp.rs` and `agent_cli.rs`, schemas and tool
  descriptions updated, existing tests kept green.
- mob-2 (test): independent tests for D1-D4.

## Proof

- Cell: `cargo test -p waggledance` filtered to the touched tests, clippy.
- Feature: `bee test` in the worktree; live: rebuilt binary `runs --full`,
  `state waggledance --full`, `state --full` byte counts beside the table
  in CONTEXT.md.

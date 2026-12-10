# dismiss-runid-ask — plan

Lane: small, bugfix. One cell, done by the leader.

- dra-1: add `RunStatus::Dismissed`, the `dismiss` task action (CLI + MCP enum),
  the board hint split, tests (red first on the board hint and dismiss), and the
  knowledge note. Proof: targeted `cargo test -p waggledance` + clippy, then
  `bee test` once at the end; live: dismiss run-c83ac015a8d7966c on the real daemon.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | The b- ask always hints allow | read | crates/waggledance/src/board.rs:270 | `answer_with: format!("waggledance task {corr} allow"),` |
| 2 | allow/deny on a run family needs a Paseo leader | read | crates/waggledance/src/mcp.rs:2124 | `return tool_error(id, &format!("corr {corr} has no leader yet"));` |
| 3 | accept on a run family closes nothing | read | crates/waggledance/src/mcp.rs:2071 | `"corr {corr} has no wd task, so nothing was closed; the idle sweep archives its leader"` |
| 4 | Unknown stored statuses read as open | read | crates/waggledance/src/orchestrate.rs:650 | `pub fn terminal_from_stored(status: &str) -> Option<RunStatus> {` |
| 5 | Open runs are queued, working or blocked | read | crates/waggledance-core/src/repository.rs:371 | `"WHERE status IN ('queued','working','blocked') ORDER BY created_at DESC, rowid DESC",` |

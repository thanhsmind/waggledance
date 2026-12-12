# open-ask-holds-leader — plan

Lane: small, bugfix. Two cells.

- oah-1 (code): add the open-question source to `paseo::held_work` (D1, D2) and
  widen `dismiss` to close open questions (D3), tests red first. Proof: targeted
  `cargo test -p waggledance -p waggledance-core` + clippy.
- oah-2 (docs): sync `supervisor-board.md` and `wd-direct-leader.md` with D1-D3.

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| oah-1 | Hold a leader while its corr has an open question; dismiss closes open questions | crates/waggledance/src/{paseo,delivery,heartbeat,mcp,main}.rs, crates/waggledance-core/src/{repository,engine}.rs | — | a leader that asked you stays open until you answer; `dismiss` clears a stale question | cargo test + clippy |
| oah-2 | Document the question hold and the widened dismiss | docs/knowledge/patterns/supervisor-board.md, docs/knowledge/patterns/wd-direct-leader.md | oah-1 | — | knowledge check |
| oah-3 | Independently test oah-1 | crates/waggledance/src/{delivery,mcp,heartbeat,paseo}.rs | oah-1, oah-2 | — | cargo test + clippy |

## Verify

Then `bee test` once, and a live proof with `verify-app` in a disposable HOME:
`dismiss` on a corr with an open question closes it, the question leaves the
board, and no run is started.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | A completed turn ends done when no held work | read | crates/waggledance/src/delivery.rs:813 | `Ok(TurnEnd::Completed) => match self.wait_out_hold(run, agent).await {` |
| 2 | held_work knows hold and children only | read | crates/waggledance/src/paseo.rs:330 | `pub async fn held_work(paseo: &dyn Paseo, engine: &Engine, leader: &str) -> Option<Held> {` |
| 3 | The idle sweep skips held leaders | read | crates/waggledance/src/delivery.rs:271 | `if paseo::held_work(self.paseo.as_ref(), &self.engine, &id)` |
| 4 | dismiss refuses without a blocked run | read | crates/waggledance/src/mcp.rs:2140 | `return tool_error(id, &format!("corr {corr} has no blocked run to dismiss"));` |
| 5 | Live run done with question open | ran | sqlite3 -readonly ~/.waggledance/registry.db (inbox seq 457, run run-8fe0a4e3f4284339) | `457 question 2026-12-09T13:33:37Z answered_at null` vs `run-8fe0 done 2026-12-09T14:50:31Z` |

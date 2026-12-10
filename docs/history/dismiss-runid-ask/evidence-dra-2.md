# dra-2 — dismiss and the board hint, proven against the built binary

No files changed and nothing committed: this is a test-only cell with no declared files.

## Binary
- `cargo build --profile fast -p waggledance --message-format=json` reported the executable at
  `/mnt/data/Projects/goglbe/waggledance--wt--dismiss-runid-ask/target/fast/waggledance` (CARGO_TARGET_DIR unset).
- Checked by content: `strings <bin> | rg` found both `has no blocked run to dismiss` and
  `; nothing was allowed, denied or started`. These strings exist only in 4054aed.

## Live CLI run in a disposable HOME (mktemp -d /tmp/dra2-home.XXXX, deleted afterwards)
1. `HOME=$TH waggledance register $TH/proj` printed: Registered 'proj'. `waggledance status` printed: running: no. No daemon was started.
2. Seeded two rows into `$TH/.waggledance/registry.db` with sqlite3, both with no request_id:
   - `run-c83ac015a8d7966c`, pane `wA:p3` (herdr), status blocked
   - `run-paseoleader01`, pane `paseo:ag-123` (Paseo leader), status blocked. This one is the control.
3. `waggledance board --cwd $TH/proj --json` asks:
   - `b-run-paseoleader01` -> `waggledance task run-paseoleader01 allow`
   - `b-run-c83ac015a8d7966c` -> `waggledance task run-c83ac015a8d7966c dismiss`
4. `waggledance task run-c83ac015a8d7966c dismiss --full` printed
   `{"corr":"run-c83ac015a8d7966c","dismissed":["run-c83ac015a8d7966c"]}` and exited 0.
5. DB rows: run-c83ac015a8d7966c is `dismissed`. run-paseoleader01 is still `blocked`.
6. The board afterwards lists only the asks `['b-run-paseoleader01 -> ... allow']` and only the request `run-paseoleader01`. The herdr ask is gone.
7. A second dismiss printed `error: corr run-c83ac015a8d7966c has no blocked run to dismiss` and exited 1.
8. `waggledance runs --project proj` shows run-c83ac015a8d7966c with status dismissed.

## Tests
- Cell verify `cargo test -p waggledance --no-fail-fast dismiss`: 2 passed, 0 failed
  (board::tests::a_blocked_run_without_a_paseo_leader_hints_dismiss, mcp::tests::dismiss_on_a_run_id_closes_its_blocked_run_and_touches_no_leader).
- `cargo test -p waggledance --no-fail-fast board`: 20 passed, 0 failed.
- Brief proof command (`cargo clippy --workspace --all-targets -D warnings` then `cargo test --workspace --no-fail-fast`): clippy finished clean. Test results: 703 passed (3 ignored), 554, 12, 7 and 0 passed. 0 failed in every binary.

## Notes
- The board's top-level `run_id` (run-334450237d53c49c) came from my session environment (role detection). It does not affect the asks.
- I did not dismiss the real run-c83ac015a8d7966c on the live daemon. That belongs to dra-1's plan, not this cell.

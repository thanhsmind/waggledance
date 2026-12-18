# wg-24t — independent test of wg-24 (reply process tree, doctor CRLF)

Tested commit: dcc4944 (wg-24). I read only the diff, not the implementer's report.

## Tests added

- `crates/waggledance/src/reply.rs` `reply::tests::timeout_kills_the_command_and_its_grandchild_but_not_an_unrelated_process`
  - The test starts its own unrelated `sh` with `std::process::Command`, outside the route command. It touches `unrelated-late` at 2 s, then sleeps 30 s.
  - It calls `CommandRunner.run` with a 1000 ms timeout. The route command touches `cmd-started`, sleeps 0.3 s, then starts a backgrounded subshell (the grandchild). The grandchild touches `grand-started`, sleeps 1.5 s and touches `grand-late`. The command itself sleeps 1.5 s and touches `cmd-late`.
  - It checks that the error is a timeout and that both `*-started` markers exist, so the test is not vacuous. The unrelated process must still be running at the timeout. After 2 s more, `cmd-late` and `grand-late` must be absent and `unrelated-late` must be present. The test kills the unrelated process before the final assertions so it cannot leak.
  - It runs on Linux and Windows: the argv comes from the existing `test_sh()` (Git `sh.exe` on Windows). The test adds no `cfg` and no `#[ignore]`.
- `crates/waggledance/src/doctor.rs` `doctor::agent_instruction_tests::crlf_and_mixed_endings_of_the_real_template_give_the_lf_snippet`
  - It uses the real `AGENT_TEMPLATE`. The LF snippet starts with `## Waggledance (supervisor)` and contains no `\r`.
  - It converts the whole template to CRLF and checks that the snippet equals the LF snippet.
  - It builds a mixed-ending version where odd lines end CRLF and even lines end LF. The test asserts the separator appears as `\n---\r\n` and that bare LFs remain. The snippet must equal the LF snippet.

No existing assertion was changed or removed.

## Red check (scratch edits, each restored with `cp` from a saved copy; final `git diff --stat` shows only the two added tests)

| Scratch revert | Command | Result |
|---|---|---|
| R1: delete `tree.kill();` in the timeout arm | `cargo test -p waggledance --bin waggledance -- reply::tests::timeout` | 2 failed: new test at reply.rs:863 "timed-out command's grandchild kept running"; wg-24's own test at :813 |
| R2: `cmd.process_group(0)` → `let _ = cmd;` | same | 2 failed, same two assertions |
| D1: `template.replace("\r\n", "\n")` → `template.to_owned()` | `cargo test -p waggledance --bin waggledance -- doctor::agent_instruction_tests` | 2 failed: new test at doctor.rs:1258 (CRLF assert_eq), wg-24's test at :1246 |
| D1 + CRLF assertion neutralised | `... -- doctor::agent_instruction_tests::crlf_and_mixed` | 1 failed at doctor.rs:1271, the mixed-ending assert_eq, so the mixed case is red by itself |

In R1 and R2 the direct child still dies through `kill_on_drop`, so the "command gone" assertion holds even without the fix. The grandchild assertion is the one that catches the regression. The red check was run on Linux only. The Windows Job Object path was not run here.

Not proven red: the "unrelated process survives" assertion. It guards against an over-broad kill, but simulating one, for example by killing the test's own process group, would kill the test harness. That assertion is proven green only.

## Verify

`cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && cargo test -p waggledance reply:: && cargo test -p waggledance doctor::` exited 0. `reply::`: 12 passed. `doctor::`: 53 passed. 0 failed.

Workspace proof: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --no-fail-fast` exited 0. 15 suites, 1752 passed, 0 failed, 6 ignored. The 6 ignored tests existed before this cell; it added none.

Verdict: CONFIRMED. On Linux, wg-24 kills the route command and its grandchild on timeout and leaves an unrelated process alive. CRLF and mixed-ending templates give the LF snippet. Each new test goes red when its fix is reverted.

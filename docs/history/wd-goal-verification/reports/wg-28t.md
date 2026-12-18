# wg-28t — independent check of wg-28 (Windows daemon handle inheritance, bounded e2e helper)

Checked commit 0147dd33c5a1941b2086973413c72bf4d044ad74 (wg-28) against its parent 5905a22. I did not read the implementer's report. HEAD at check time was 0147dd3, and `git log --oneline 0147dd3..HEAD | wc -l` is 0.

## Diff scope

| Command | Result |
|---------|--------|
| `git show --stat 0147dd3` | 2 files: `crates/waggledance/src/runtime.rs` +24, `crates/waggledance/tests/e2e_daemon.rs` +22/-10 |
| `git diff 0147dd3^ 0147dd3 --stat -- crates/waggledance/src/runtime.rs` | 24 insertions, 0 deletions |
| `git show 0147dd3 \| rg -n '^\+.*(//\|/\*)'` | 1 line: the `// SAFETY:` line above the `unsafe` block |

### runtime.rs is Windows-only and limited to the daemon spawn

- The call `stop_inheriting_stdio()` in `spawn_daemon_detached` has `#[cfg(windows)]` on it. It runs after `apply_detach(&mut cmd)` and right before `cmd.spawn()`.
- The new fn `stop_inheriting_stdio` also has `#[cfg(windows)]`. It takes the raw handles of the process's own `stdin`, `stdout` and `stderr`, skips any that are null or `INVALID_HANDLE_VALUE`, and calls `SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0)` on the rest.
- The function has one caller: `crates/waggledance/src/cli.rs:1182` calls `runtime::spawn_daemon_detached()`. Nothing else in the crate calls `stop_inheriting_stdio`.
- `windows-sys` is listed under `[target.'cfg(windows)'.dependencies]` in `crates/waggledance/Cargo.toml` with `Win32_Foundation`. No Cargo.toml change was needed, and none was made.
- On Linux nothing changes: the compiled code is the same as the parent's.

### The e2e helper drains on threads and returns by its deadline

- `run_with_timeout_env` now gives `child.stdout` and `child.stderr` to `drain`, which spawns a thread that runs `read_to_end` and sends the buffer on an `mpsc` channel.
- When the child exits, `collect` calls `recv_timeout` with the time left before the shared deadline. It falls back to an empty `Vec` on timeout, so the helper can never block past the deadline.
- If the child is still running at the deadline, the helper kills it and returns `None`, as before.

### No assertion was removed or weakened

| Command | Result |
|---------|--------|
| `git show 0147dd3^:crates/waggledance/tests/e2e_daemon.rs \| rg -c assert` | 37 |
| `git show 0147dd3:crates/waggledance/tests/e2e_daemon.rs \| rg -c assert` | 37 |
| `diff <(parent \| rg assert) <(commit \| rg assert)` | no output (identical) |

## Proof that the helper is bounded on Linux (throwaway harness, not committed)

I built a standalone crate in `/tmp/wg28t-*`. It holds `run_with_timeout_env`, `drain` and `collect` copied word for word from `git show 0147dd3:...e2e_daemon.rs` (module `new`), and the parent's `run_with_timeout_env` copied from `git show 0147dd3^:...` (module `old`). Both run `sh -c 'sleep 30 & echo hi'` with a 3 s timeout. The backgrounded `sleep` keeps the inherited stdout pipe open after `sh` exits.

| Run | Command | Result |
|-----|---------|--------|
| new, grandchild holds the pipe | `sh -c 'sleep 30 & echo hi'` | `new: returned Some after 3.00s status=exit status: 0 stdout=""` |
| old, grandchild holds the pipe | `sh -c 'sleep 30 & echo hi'` | `old: returned Some after 30.00s status=exit status: 0 stdout="hi\n"` |
| new, control | `sh -c 'echo hi'` | `newctl: returned Some after 0.02s status=exit status: 0 stdout="hi\n"` |
| old, control | `sh -c 'echo hi'` | `oldctl: returned Some after 0.02s status=exit status: 0 stdout="hi\n"` |

The new helper returns at its 3 s deadline. The pre-wg-28 helper blocks for 30 s, 27 s past the deadline, until the grandchild closes the pipe. In the normal case both helpers return the same output.

## Windows cross-compile check

`rustup target list --installed` lists `x86_64-pc-windows-gnu` and `x86_64-unknown-linux-gnu`.

`cargo check -p waggledance --target x86_64-pc-windows-gnu --all-targets` exits 101. It fails before reaching waggledance, in the build scripts of `libsqlite3-sys v0.30.1` and `ring v0.17.14`, with `failed to find tool "x86_64-w64-mingw32-gcc"`. A retry with `CC=clang --target=x86_64-w64-mingw32` fails on the same two crates with `'stdio.h' file not found` and `'assert.h' file not found`, because the host has no mingw sysroot. Installing one would mean installing a package, which is out of scope. So the Windows compile was **skipped: the C toolchain for the target is missing**.

As a static substitute, I checked the signatures in `windows-sys-0.61.2/src/Windows/Win32/Foundation/mod.rs`:

- `SetHandleInformation(hobject: HANDLE, dwmask: u32, dwflags: HANDLE_FLAGS) -> BOOL`
- `HANDLE_FLAG_INHERIT: HANDLE_FLAGS = 1u32`
- `INVALID_HANDLE_VALUE: HANDLE = -1i32 as _`
- `HANDLE = *mut c_void`

The call `SetHandleInformation(handle as _, HANDLE_FLAG_INHERIT, 0)` and the comparison `handle == INVALID_HANDLE_VALUE as _` against a `RawHandle` (`*mut c_void`) match these types. This is a reading of the source, not a compiler result.

## Gates (Linux)

| Command | Result |
|---------|--------|
| `cargo fmt --all --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test -p waggledance --test e2e_daemon` | 7 passed, 0 failed |
| `cargo test -p waggledance runtime::` | 3 passed, 0 failed (952 filtered out in the lib, 0 matches in the other binaries) |
| `cargo test --workspace --no-fail-fast` | exit 0; 1764 passed, 0 failed, 6 ignored across 16 test binaries |

## Notes (not blocking)

- When a grandchild holds the pipe, the new helper bounds the wait but returns empty `stdout`/`stderr`, because the reader thread never reaches EOF. A test that asserts on output in that case fails instead of hanging. That is what the helper is meant to do.
- `collect` only gets the time left before the deadline. A child that exits just before the deadline may return an empty buffer before the reader thread has sent it. No test is near its timeout today (e2e_daemon finished in 0.29 s), so this is a possible source of flakiness, not an observed one.
- `SetHandleInformation` changes the caller's own standard handles for the rest of the process's life. The only caller is the `restart`/auto-spawn path in `cli.rs`, which spawns nothing afterwards that needs those handles to be inheritable. Unverified assumption: Rust's `Stdio::inherit` on Windows duplicates the handle as inheritable, so later inherited spawns would still work. I did not test this on Windows.

Verdict: CONFIRM. The runtime.rs change is Windows-only and limited to the daemon spawn. The e2e helper returns by its deadline when a grandchild holds the pipe (3.00 s against 30.00 s before the fix). No assertion was removed or weakened. The Windows compile was skipped because the target's C toolchain is missing.

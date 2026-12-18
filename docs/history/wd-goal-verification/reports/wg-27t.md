# wg-27t — independent check of wg-27 (format fix and data_dir_choice comment drop)

Checked commit e3c43b58e0ffbdb5cfca20eadfaa882fd4d92dad (wg-27) against its parent 4acd2f2. The implementer's report was not read. HEAD at check time was e3c43b5. `git log e3c43b5..HEAD` is empty and `git diff --name-only e3c43b5 HEAD` lists 0 files.

## Diff scope

| Command | Result |
|---------|--------|
| `git diff --name-only e3c43b5^ e3c43b5 \| wc -l` | 3: `crates/waggledance-core/src/config.rs`, `crates/waggledance/src/reply.rs`, `crates/waggledance/tests/waggledance_home.rs` |
| `git show --stat e3c43b5` | config.rs 3 deletions, reply.rs +5/-2, waggledance_home.rs +5/-1 |
| `git diff -w --ignore-blank-lines e3c43b5^ e3c43b5` | config.rs: only the three `///` lines above `fn data_dir_choice` removed. reply.rs: one `))` became `));`, and one `.args([...])` call was wrapped onto several lines. waggledance_home.rs: one `assert_eq!` was wrapped onto several lines. `-w` does not hide line breaks, so the wrapped lines still show up in this diff. The next two checks show they are rustfmt output. |

## The two formatted files are exactly rustfmt output

For each file, the parent version was run through `rustfmt --edition 2021` (workspace edition 2021) in a temp dir and compared byte for byte with the committed version:

- `crates/waggledance/src/reply.rs`: `rustfmt(parent) == commit`, `cmp` clean.
- `crates/waggledance/tests/waggledance_home.rs`: `rustfmt(parent) == commit`, `cmp` clean. The temp dir had an empty `src/paseo.rs` so that the file's `#[path = "../src/paseo.rs"] mod paseo;` could resolve.

Token check: after deleting all spaces, tabs and newlines, waggledance_home.rs is identical in both versions. For reply.rs, the only remaining differences are the added `;` and one trailing `,`. Both come from rustfmt.

## The comment lines are gone

| Command | Count |
|---------|-------|
| `git show e3c43b5^:crates/waggledance-core/src/config.rs \| rg -n '^\s*///' \| wc -l` | 256 |
| `rg -n '^\s*///' crates/waggledance-core/src/config.rs \| wc -l` | 253 |
| `rg -n 'The data directory for an env value\|D2 \`~/.mdview\` migration applies' crates/waggledance-core/src/config.rs \| wc -l` | 0 |

## Gates

| Command | Output |
|---------|--------|
| `cargo fmt --all --check` | exit 0, no output |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0, no warnings |
| `cargo test -p waggledance reply::` | 12 passed; 0 failed |
| `cargo test -p waggledance --test waggledance_home` | 61 passed; 0 failed; 2 ignored |
| `cargo test --workspace --no-fail-fast` | exit 0. 16 test result lines, all ok: 1764 passed, 0 failed, 6 ignored |

All commands ran with `PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"`.

Verdict: PASS. wg-27 changes three files. Two of them change only by rustfmt output. The third, config.rs, only loses the three `///` lines above `fn data_dir_choice`. fmt, clippy, reply:: and waggledance_home are all green.

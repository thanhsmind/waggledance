# Delivery: wd memory — files, index, tidy

Feature `wd-memory`, branch `wt/wd-memory`. Plan: `plan.md`; locked decisions: `CONTEXT.md` (D1-D6). Knowledge: `docs/knowledge/patterns/wd-pi-durable-runtime.md` (extended with a memory section, no new concept).

## What shipped

wd keeps lasting facts across conversations and compactions as one markdown file per memory under `<WD_HOME>/memory/`. A `memory` prompt section is built from the files before each request: a status line and one line per unexpired memory, capped and newest first. wd reads and writes memories through four tools; every memory names its source, and source `owner` is accepted only while the owner's own Telegram row runs. A save that looks like a secret is refused. A `memory-tidy` routine is seeded once (03:00, ops); the 5-change gate is code in the due check, so a quiet night costs no run. The owner reaches the folder with `wd memory list|show|forget`, and `wd status` shows the memory lines. The Rust daemon is unchanged.

| Cell | What | Decisions | Commit |
|---|---|---|---|
| wmem-1 | File store, index section, memory tools, prompt rules | D1-D3, D6 | `c6790bf` |
| wmem-2 | Edge tests and the end-to-end harness test (owner-source gate, counter, restart) | D1-D3, D6 | `9909ffd` |
| wmem-3 | Seeded tidy routine and gate, `wd memory` verbs, status lines, README | D4-D6 | `1d8e1a0` (knowledge `35a2f4c`) |
| wmem-4 | Tidy request and read-only status surface tests | D4-D6 | `736fb79` |
| wmem-5 | Knowledge consolidation and this record | | this commit |

## Proofs

- Cell-reported: wmem-2 and wmem-4 added tests under `integrations/wd/test/memory/` and `integrations/wd/test/memory-surfaces/` on a fake Telegram server and a faux model; wmem-4 shows `spool.db` byte-identical under `wd status` and `wd memory list` run through the binary.
- Fresh in this cell: `.bee/bin/bee knowledge check` (output in the result file).
- Not proven: any run against the owner's real bot or a real model deciding what to save; a real nightly tidy on the owner's host.

## What the owner checks live

1. Tell wd on Telegram to remember something (nhớ ...), then run `wd memory list`: the file should be there with source owner.
2. Restart the wd unit, then ask wd about it in a new message: it should answer from memory.
3. Run `wd status`: the memory count and changes since the last tidy show.
4. Run `wd routine list`: `memory-tidy` is there; remove it, restart wd, and confirm it does not come back.
5. Say quên about the fact, or run `wd memory forget <name>`, and confirm it is gone from `wd memory list`.

## Accepted guesses

- The secret check is a heuristic: it catches token prefixes and long mixed runs outside URL paths, not every secret.
- The tidy gate counts saves and forgets by wd; changes made by a running tidy and by the CLI `forget` do not raise the counter.

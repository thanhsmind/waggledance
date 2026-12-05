# daily-upkeep — CONTEXT

Owner request (wd task t-ad6e96, 2026-12-06): every day at 01:00
Asia/Ho_Chi_Minh, scan every registered project, pick the ones with a source
change in the previous 24 hours (commits and uncommitted changes), re-run the
knowledge and verify upkeep each project already has, skip unchanged projects,
never run twice, and report results and errors.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/areas/supervisor-daemon.md | unverified | § Upkeep tick holds the hourly pass this feature extends |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/upkeep.rs` | probe, opt-out, dispatch dedupe, tick records |
| `crates/waggledance-core/src/config.rs` | `[upkeep]` config shape |
| `crates/waggledance/src/main.rs` | background slots and notifier wiring |

## Survey

- The existing upkeep tick (`crates/waggledance/src/upkeep.rs`, concept
  `docs/knowledge/areas/supervisor-daemon.md` § Upkeep tick) already owns:
  the per-project opt-out, the `bee upkeep due --json` probe, the leader
  dispatch through `intake::Dispatcher`, the `request_id` dedupe, the
  still-running guard, and the `upkeep_ticks` / `upkeep_dispatches` records.
- `bee upkeep due --json` reports two kinds, `knowledge` and `verify`, each with
  `present` (the project has a knowledge bundle / a verify-app skill) and
  `invoke` (`/bee-knowledge-upkeep`, `/bee-verify-upkeep`). Its `due` only fires
  on never-run or a release tag, so it never sees a day of ordinary commits.
- No other scheduler, cron or verify runner exists in waggledance.

## Decisions

- D1 Reuse, not a parallel system. The daily run is a second pass inside
  `upkeep.rs` that reuses the opt-out, the probe, `dispatch_kind`, the dedupe
  and the tick records. The hourly tick stays as it is.
- D2 Config lives in `[upkeep]` of `~/.waggledance/config.toml`:
  `daily_at = "HH:MM"` and `daily_utc_offset = "+HH:MM"`. Absent `daily_at`
  means the daily pass is off. The daily pass runs whether or not
  `interval_minutes` is set. Asia/Ho_Chi_Minh is a fixed UTC+07:00 zone with no
  daylight saving, so a fixed offset states it exactly without a tz-database
  dependency; the owner's zone is written as `daily_utc_offset = "+07:00"`.
- D3 Which kinds run: every kind `bee upkeep due --json` reports `present`
  with a non-empty `invoke`, regardless of `due`. A kind not present is
  reported `skipped` with bee's reason, never invented. A project without
  `.bee/bin/bee` reports `no-bee`. A bee error reports `skipped` with its text.
- D4 Change evidence is git only, never `last_seen` or any waggledance record.
  Committed: `git log --no-merges --since=<now-24h> --name-only`. Uncommitted:
  `git status --porcelain -z --untracked-files=normal`, a path counting only
  when its mtime (the parent directory's for a deleted path) is inside the
  window, so a stale uncommitted edit does not re-trigger every night. A
  project that is not a git work tree reports `skipped: not a git repository`.
- D5 Upkeep output never counts as a source change, which breaks the
  self-trigger loop: paths under `.bee/`, `docs/knowledge/`, `.claude/skills/`,
  `.agents/skills/`, `.opencode/skills/` are ignored. These are exactly what
  the two upkeep skills write (their edit scopes plus `bee onboard` render
  output and the audit row). Merge commits are ignored by `--no-merges`.
- D6 Dedupe: `request_id` = `upkeep-<project>-<kind>-daily-<YYYYMMDD in the
  configured offset>`; a kind whose previous dispatch (hourly or daily) is still
  open is not dispatched. A daemon restart the same day re-dispatches nothing.
- D7 The dispatched task is the skill's `invoke` plus one paragraph saying it
  is the daily run, how many source paths changed since when (up to five
  named), and that the full pass runs even when `bee upkeep due` says nothing
  is due.
- D8 No catch-up: a 01:00 missed because the daemon was down is not run late;
  the next run is the next 01:00. `waggledance upkeep daily` runs one pass by
  hand, and `--dry-run` reports the changed projects and kinds without
  dispatching.
- D9 Reporting: each project's daily outcome lands in `upkeep_ticks` (detail
  prefixed `daily:`), the pass logs one summary line, and the daemon sends one
  notifier message (kind `upkeep`) naming dispatched, failed, skipped and
  no-bee projects with their reasons; unchanged projects are only counted.
  With no notifier credentials the null notifier only logs.
- D10 `waggledance status` and its JSON show the daily schedule and the next
  run time in UTC and in the configured offset.
- D11 (refines D3, after the real-fleet dry run) The daily pass dispatches
  only the `knowledge` and `verify` kinds the owner asked for. Any other kind
  bee reports present (the dry run found `fix-at`, a shell instruction, in
  three projects) is named in that project's report detail as not run by the
  daily pass and is never dispatched. Decision e722df4c.

# worktree-sweep — plan

## Summary

Lane: standard. One slice, decisions in `CONTEXT.md` (D1-D8). Situation: skills/bee-planning/playbooks/feature/feature.md. architect skipped: the data shape reuses upkeep's Report and dispatch row; only the Activity enum is new. statechart skipped: idempotency reuses `dispatch_kind`, already tested. tutorial skipped: the caller is Dot through one CLI/MCP call, documented in the knowledge concept at capture.

Throughput checkpoint:
- Blocking first steps: the skill file (wts-1) exists before the binary embeds it (wts-2).
- Independent workstreams: n/a — wts-2 is one coupled change around upkeep and the retired timer.
- Shared mutable state: `upkeep_dispatches` row per (project, kind=worktree-sweep); one writer per call, deduped by request id and the runs unique index.
- Smallest safe decomposition: docs cell, one implementer cell, one independent tester cell.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | The daemon runs bee prune for real by default | read | crates/waggledance-core/src/config.rs:109 | `enabled: true,` |
| 2 | dispatch_kind builds the request id from kind and window | read | crates/waggledance/src/upkeep.rs:268 | `let request_id = format!("upkeep-{project}-{}-{window}", item.kind);` |
| 3 | The live config has no worktree_sweep table | ran | `rg worktree_sweep ~/.waggledance/config.toml` | (no match) |
| 4 | Daily probe sees only the current branch | read | crates/waggledance/src/upkeep.rs:658 | `&["log", "--no-merges", &since_arg, "--format=", "--name-only"],` |

## Cells
- wts-1 (docs): the dry-run skill.
- wts-2 (code): retire the timer, `upkeep sweep` CLI and MCP, selection, report.
- wts-3 (test): independent tester.

```json
[
  {
    "id": "wts-1",
    "feature": "worktree-sweep",
    "title": "Write the dry-run worktree-sweep skill a project leader runs in its own repo",
    "lane": "standard",
    "role": "docs",
    "deps": [],
    "files": [
      "docs/worktree-sweep-skill.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "read_first": [
      "docs/history/worktree-sweep/CONTEXT.md",
      "docs/waggledance-supervisor-skill-template.md"
    ],
    "action": "Create docs/worktree-sweep-skill.md, a skill file with YAML frontmatter (name: worktree-sweep; description: one sentence saying a project leader runs it in its own main checkout to LIST worktree cleanup candidates, dry run only, never removing anything). It is sent verbatim inside a dispatched task after a header that gives: project id, day, since (RFC3339), request id, older_than_days. Plain English, imperative, no code comments in shell blocks. Sections, in order:\n1. Scope: run in this repo's main checkout only (`git rev-parse --git-dir` equals `git rev-parse --git-common-dir`, otherwise stop and report blocker not-main-checkout). Read-only. One report at the end.\n2. Forbidden, listed explicitly: `bee worktree prune` without `--dry-run`; `git worktree remove|prune|move|lock|unlock|repair`; `git branch -d|-D|-m`; `git push`, `git fetch --prune`, `git reset`, `git checkout`, `git switch`, `git stash`, `git clean`, `git gc`; `rm`, `mv`, any write or `touch` inside the repo or any worktree; teardown scripts, hooks, companion stop commands; installing a schedule or cron; dispatching other agents; killing or messaging any process or session. `git fetch` is also not run: evidence uses the refs already present.\n3. Default branch: `git symbolic-ref --quiet --short refs/remotes/origin/HEAD` (strip `origin/`); else the first of `main`, `master` that exists as a local branch; else report blocker default-branch-unknown and mark every worktree keep.\n4. Enumerate every worktree with `git worktree list --porcelain`, registered with bee or not; skip the main checkout. When `.bee/bin/bee` is executable, also run `.bee/bin/bee worktree prune --dry-run --older-than-days <older_than_days> --json` and attach each verdict as evidence `bee_prune`; a bee `dead` verdict is never enough on its own.\n5. Evidence per worktree, each with the exact command: locked (porcelain `locked` line); prunable; branch or detached; tracked changes `git -C <wt> status --porcelain --untracked-files=no`; untracked `git -C <wt> ls-files --others --exclude-standard`; ignored `git -C <wt> ls-files --others --ignored --exclude-standard --directory`, split into regenerable (only these top-level names: target/, node_modules/, .venv/, venv/, dist/, build/, __pycache__/, .pytest_cache/, .next/, .turbo/, .cache/, .claude/skills/, .agents/skills/, .opencode/skills/) and protected (everything else, including .env*, any database, data or upload dir); bee store signals `.bee/HANDOFF.json` present, `.bee/capture-queue.jsonl` non-empty, and `.bee/bin/bee status --json` run inside the worktree showing a gate approved but uat or review not approved, or open cells; in-progress operation (`rebase-merge`, `rebase-apply`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `BISECT_LOG` in `git -C <wt> rev-parse --git-dir`); ahead and behind `git rev-list --left-right --count <default>...<branch>`; merged `git merge-base --is-ancestor <branch> <default>`; squash proof `git merge-tree --write-tree <default> <branch>` whose first line equals `git rev-parse <default>^{tree}`; upstream `git rev-parse --abbrev-ref <branch>@{upstream}` and unpushed count `git rev-list --count @{upstream}..<branch>`; base pushed: `git rev-list --count origin/<default>..<default>` is 0 (no origin ref means unknown); last commit age `git log -1 --format=%ct <branch>`; newest file mtime in the worktree excluding `.git`; live process: any `/proc/<pid>/cwd` resolving inside the worktree path; live agent or pane: `waggledance state <project>` naming the worktree path or its branch.\n6. Verdict. `propose` only when every one holds: not the main checkout; not the default branch and not a branch named main, master, develop, release/*; not locked; named branch (not detached); zero tracked changes; zero untracked; zero protected ignored entries; no bee store signal; no in-progress operation; no live process and no live agent or pane; no commit and no file change since `since`; and either merged into the default branch or squash proof true; and base pushed is 0 (when unknown: keep). Otherwise `keep`. Any command that fails or returns nothing parseable means keep with reason evidence-missing:<what>. `idle_days >= older_than_days` is reported as a signal only and never turns keep into propose. Fixed reason codes: main-checkout, default-branch, protected-branch, locked, detached, dirty, untracked, protected-ignored, bee-handoff, bee-capture-queue, bee-open-work, in-progress-op, live-process, live-agent, recent-activity, unmerged, squash-unproven, base-unpushed, branch-unpushed, evidence-missing:<what>, default-branch-unknown; propose reasons: merged, squash-merged, no-own-commits, idle.\n7. Report: end the run with exactly one fenced json block, nothing after it, shape: {\"skill\":\"worktree-sweep\",\"version\":1,\"mode\":\"dry-run\",\"project\":\"<id>\",\"day\":\"<day>\",\"request_id\":\"<id>\",\"default_branch\":\"<name or null>\",\"bee_prune\":\"ran|absent|failed\",\"worktrees\":[{\"path\":\"...\",\"branch\":\"... or null\",\"verdict\":\"keep|propose\",\"reasons\":[\"...\"],\"idle_days\":0,\"evidence\":{\"ahead\":0,\"behind\":0,\"merged\":true,\"squash_proof\":false,\"upstream\":null,\"unpushed\":null,\"dirty\":0,\"untracked\":0,\"protected_ignored\":[],\"regenerable_ignored\":[],\"locked\":false,\"bee_prune\":\"dead|kept|null\"}}],\"counts\":{\"total\":0,\"keep\":0,\"propose\":0},\"blockers\":[]}. A project with no linked worktree reports an empty list. Do not mail anything; the run's final message is the record.\n8. A short closing rule: a later apply mode needs owner approval and is not part of this skill.\nKeep it under 220 lines. Commit with the cell trailer.",
    "verify": "test -s docs/worktree-sweep-skill.md && rg -q '^name: worktree-sweep' docs/worktree-sweep-skill.md && rg -q 'merge-tree --write-tree' docs/worktree-sweep-skill.md && rg -q '\"mode\":\"dry-run\"' docs/worktree-sweep-skill.md",
    "must_haves": {
      "truths": [
        "every forbidden command from the action is listed",
        "propose requires every guard; idle is signal only",
        "fail-closed: missing evidence keeps"
      ],
      "artifacts": [
        {
          "path": "docs/worktree-sweep-skill.md",
          "substantive": "the dry-run skill with fixed report JSON"
        }
      ],
      "key_links": [],
      "prohibitions": [
        "no code comments",
        "no mutating command presented as allowed"
      ],
      "open_choices": [],
      "why": "the safety rules travel to every leader as one fixed text",
      "out_of_scope": [
        "apply mode",
        "installing the skill in any repo"
      ]
    }
  },
  {
    "id": "wts-2",
    "feature": "worktree-sweep",
    "title": "Replace the daemon prune timer with waggledance upkeep sweep and its MCP tool",
    "lane": "standard",
    "role": "code",
    "deps": [
      "wts-1"
    ],
    "files": [
      "crates/waggledance-core/src/worktree_sweep.rs",
      "crates/waggledance-core/src/config.rs",
      "crates/waggledance/src/worktree_sweep.rs",
      "crates/waggledance/src/upkeep.rs",
      "crates/waggledance/src/cli.rs",
      "crates/waggledance/src/agent_cli.rs",
      "crates/waggledance/src/mcp.rs",
      "crates/waggledance/src/main.rs"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "read_first": [
      "docs/history/worktree-sweep/CONTEXT.md",
      "docs/worktree-sweep-skill.md",
      "crates/waggledance/src/upkeep.rs",
      "crates/waggledance/src/intake.rs",
      "crates/waggledance/src/agent_cli.rs"
    ],
    "action": "Implement CONTEXT D1-D8. (a) Retire the daemon timer: delete the timer loop in crates/waggledance/src/worktree_sweep.rs, remove reconcile_sweep and its task slot in crates/waggledance/src/main.rs and its tests (the_worktree_sweep_runs_by_default_and_its_switch_stops_it and the interval test around main.rs:1561), and delete the prune-apply code in crates/waggledance-core/src/worktree_sweep.rs (sweep, sweep_project, parse and their tests). Nothing in the binary may invoke `bee worktree prune` any more. (b) Config: WorktreeSweepConfig becomes { since_hours: u64 = 48, older_than_days: u64 = 30 } with #[serde(default)]; a config holding the old enabled/interval_hours keys must still load (no deny_unknown_fields); update the config.rs test. (c) Selection in crates/waggledance-core/src/worktree_sweep.rs as a typed enum Activity { Selected { linked_worktrees: usize, paths: Vec<String> }, Inactive, NoWorktrees, NotGit, Error(String) } from fn activity(root, since: OffsetDateTime) using git with a 30 s timeout: main checkout check, `git worktree list --porcelain` (linked count, zero -> NoWorktrees), `git log --all --no-merges --since=@<ts> --format= --name-only` with upkeep-only paths excluded (reuse upkeep::is_upkeep_path logic by moving it to core or duplicating its predicate in core and calling it from upkeep), and `git status --porcelain -z --untracked-files=normal` in the main checkout and every linked worktree with the touched-since mtime rule upkeep.rs already uses. (d) The pass in crates/waggledance/src/worktree_sweep.rs: pub fn sweep_pass(engine, changes: &dyn SweepProber, dispatcher: &dyn Dispatcher, now, day: &str, since_hours, only: &[String], dry_run) -> Result<upkeep::Report>, reusing upkeep::{Report, ProjectReport, KindReport, KindOutcome} and upkeep's dispatch_kind (make what is needed pub(crate)) with kind `worktree-sweep` and window = day, so request_id is upkeep-<project>-worktree-sweep-<day>. Project outcomes: selected (with kinds), inactive, no-worktrees, not-git, opted-out (reuse upkeep opt_out), skipped (git error), unknown-project (for an --project id not registered). The task text = a header (Project, Day, Since, Request id, Older than days, Mode: dry-run list only, and the line `End with the single json block the skill defines.`) followed by include_str!(\"../../../docs/worktree-sweep-skill.md\"). Dry run writes nothing (no upkeep tick, no dispatch row). Day defaults to today in [upkeep] daily_utc_offset via upkeep::configured_offset (UTC when unset); --day must parse as YYYY-MM-DD. (e) Report mode: pub fn sweep_report(engine, day, only) -> per project row {project, request_id, run_id, status, updated_at, result: Option<serde_json::Value>, note} for upkeep_dispatches rows of kind worktree-sweep whose request_id ends with -<day>; result is the last ```json fenced block of the run's final transcript parsed as JSON when it has \"skill\":\"worktree-sweep\", else null with note no-report-yet or unparsable-report. (f) CLI: UpkeepAction::Sweep { --dry-run, --since-hours <u64>, --project <id> (repeatable), --day <YYYY-MM-DD>, --report } in cli.rs; wire in agent_cli.rs printing JSON like daily. --report conflicts with --dry-run and --since-hours. (g) MCP: tool waggledance_upkeep_sweep in mcp.rs tool_schemas with properties dry_run bool, since_hours integer, projects array of string, day string, report bool; same JSON as structuredContent; update the test that pins the tool list. Write focused unit tests for activity selection (temp git repos: active via commit on a non-current branch, inactive, no-worktrees, upkeep-only change ignored), same-window and running idempotency, dry-run writes nothing, report parsing. No code comments. Commit with the cell trailer.",
    "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast sweep && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core config && ! rg -n '\"prune\"' crates/waggledance/src crates/waggledance-core/src",
    "must_haves": {
      "truths": [
        "no code path runs bee worktree prune",
        "request id upkeep-<project>-worktree-sweep-<day>",
        "dry run writes no row",
        "second call same day is same-window"
      ],
      "artifacts": [
        {
          "path": "crates/waggledance/src/worktree_sweep.rs",
          "substantive": "sweep_pass and sweep_report"
        }
      ],
      "key_links": [
        {
          "from": "crates/waggledance/src/worktree_sweep.rs",
          "to": "docs/worktree-sweep-skill.md",
          "via": "include_str!"
        }
      ],
      "prohibitions": [
        "no code comments",
        "no apply mode",
        "no new migration",
        "no new top-level verb"
      ],
      "open_choices": [],
      "why": "the daemon must stop deleting worktrees and Dot needs one idempotent call",
      "out_of_scope": [
        "apply mode",
        "scheduling",
        "deploy",
        "bee prune changes"
      ]
    }
  },
  {
    "id": "wts-3",
    "feature": "worktree-sweep",
    "title": "Independently test upkeep sweep selection, idempotency, report and the retired timer",
    "lane": "standard",
    "role": "test",
    "deps": [
      "wts-1",
      "wts-2"
    ],
    "files": [
      "crates/waggledance/src/worktree_sweep.rs",
      "crates/waggledance-core/src/worktree_sweep.rs"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "read_first": [
      "docs/history/worktree-sweep/CONTEXT.md",
      "docs/worktree-sweep-skill.md"
    ],
    "action": "Without reading the implementer's reasoning, check wts-2 against CONTEXT D1-D8 and add the missing tests in the two files' test modules only: (1) a project whose only activity is a commit on a linked worktree branch inside 48 h is selected, the same commit at 49 h is inactive; (2) an untracked file touched inside a linked worktree selects it; (3) a project with no linked worktree is no-worktrees and gets no dispatch; (4) same day twice -> second is same-window with the first run id and one dispatcher call total; a different day after the run ended dispatches again; an open run gives running; (5) --dry-run leaves upkeep_dispatches and upkeep_ticks untouched; (6) the dispatched task starts with the header naming the request id and contains the skill text including `merge-tree --write-tree` and the forbidden list; (7) report parses a final transcript ending in a json block with skill worktree-sweep, and returns null with a note for a transcript without one; (8) a config holding `[worktree_sweep] enabled = true, interval_hours = 6` loads and has since_hours 48; (9) rg proves no `worktree prune` string outside docs/ and tests. Run the verify and record counts. No code comments. Commit with the cell trailer.",
    "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast sweep && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
    "must_haves": {
      "truths": [
        "all nine checks covered by a passing test or a recorded command"
      ],
      "artifacts": [],
      "key_links": [],
      "prohibitions": [
        "no production code change except a bug the tests expose, reported as a deviation",
        "no code comments"
      ],
      "open_choices": [],
      "why": "a code cell never certifies itself",
      "out_of_scope": [
        "live dispatch to other projects"
      ]
    }
  }
]
```

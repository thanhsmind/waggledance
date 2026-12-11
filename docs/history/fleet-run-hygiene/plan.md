# fleet-run-hygiene — plan

Lane: standard. Decisions: `CONTEXT.md` D1-D8.
Situation: skills/bee-planning/playbooks/feature/feature.md.

## Summary

Three read-or-check levers from the talos study and one throttle: a
worktree ledger that proves or flags every project worktree a leader left
behind (board, state, ask_state); a release fingerprint that refuses a
changed shipped surface under an unchanged version and lets the binary name
its own source; and a workload tier that caps how many leaders one upkeep
pass may start.

architect skipped: the one new data shape is a four-variant verdict enum
over a flat facts record, classified by a pure function; no shape here
crosses a crate boundary that later work depends on, so a second design
lane would compare two spellings of the same enum.
tutorial skipped: no new API another crate calls; the surfaces are fields
added to existing CLI/MCP answers and one dev-only `cargo xtask` verb.
statechart skipped: the ledger is a stateless read; nothing here has an
event order.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | A vanished herdr pane caps its run `lost` | read | crates/waggledance/src/reaper.rs:92 | `from the ledger alone.` |
| 2 | A Paseo run ends `lost` when its leader is archived | read | docs/knowledge/patterns/paseo-leader-dispatch.md:366 | `once the leader is archived` |
| 3 | Runs are readable by feature | read | crates/waggledance-core/src/engine.rs:192 | `pub fn list_live_runs_for_feature(&self, project_id: &str, feature: &str)` |
| 4 | One upkeep pass dispatches to every due project in a loop | read | crates/waggledance/src/upkeep.rs:408 | `for project in engine.list_projects()? {` |
| 5 | No dispatch concurrency cap exists | ran | rg 'max_concurrent\|max_parallel\|concurrency' crates | `crates/waggledance-core/src/config.rs:1` (one doc-comment hit, no setting) |
| 6 | The version lives once in `[workspace.package]` | read | Cargo.toml:6 | `version = "0.5.7"` |
| 7 | `release.yml` builds `-p waggledance` with no version check | read | .github/workflows/release.yml:64 | `cargo build --release -p waggledance --target ${{ matrix.target }}` |
| 8 | CI has never run in this fork | read | docs/knowledge/patterns/ci-has-never-run-in-this-fork.md:25 | `Only the run list tells the truth` |
| 9 | Per-project settings live in `.waggledance.toml` | read | crates/waggledance-core/src/project_settings.rs:4 | `pub const FILE_NAME: &str = ".waggledance.toml";` |

## Throughput checkpoint

- Blocking first steps: n/a — gates auto-approved under full bypass.
- Independent workstreams: ledger core (core crate, new file), fingerprint
  (new xtask crate, build.rs), workload tier (upkeep,
  config). Surfaces (mcp.rs, agent_cli.rs, board.rs) need the ledger.
- Shared mutable state: none between frh-1 and frh-3 — the fingerprint
  function lives in `crates/xtask/src/fingerprint.rs` and `build.rs` pulls it
  in by `#[path]`, so frh-3 never touches the core `lib.rs`; frh-4 shares `agent_cli.rs`/`mcp.rs` with frh-2, so frh-4 waits on frh-2.
- Smallest safe decomposition: four implementers, two testers, one docs
  cell. Waves: {frh-1, frh-3} → {frh-2} → {frh-4, frh-5} → {frh-7} → {frh-6}.

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| frh-1 | Classify each project worktree as promoted, in-flight, unpromoted or orphaned | crates/waggledance-core/src/worktree_ledger.rs, crates/waggledance-core/src/lib.rs | — | classify is pure and orders live_owner, dirty, ahead | rgo}/bin:$PATH" cargo test -p waggledance-core --no-fail-fast -- worktree_ledger |
| frh-3 | Fingerprint the shipped surface and refuse a changed release without a bump | crates/xtask/Cargo.toml, crates/xtask/src/main.rs, crates/xtask/src/fingerprint.rs, Cargo.toml, Cargo.lock, .cargo/config.toml, release-fingerprint.json, crates/waggledance/build.rs, crates/waggledance/Cargo.toml, crates/waggledance/src/cli.rs, .github/workflows/release.yml | — | release-check passes on the recorded commit | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p xtask --no-fail-fast |
| frh-2 | Show unfinished worktrees on state, ask_state and the supervisor board | crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs, crates/waggledance/src/board.rs | frh-1 | one-project ask_state carries worktrees rows | argo}/bin:$PATH" cargo test -p waggledance --no-fail-fast -- mcp agent_cli board |
| frh-4 | Throttle upkeep dispatch fan-out with a workload tier | crates/waggledance-core/src/config.rs, crates/waggledance-core/src/project_settings.rs, crates/waggledance/src/upkeep.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/agent_cli.rs | frh-2 | default aggressive keeps today's upkeep behavior | :$PATH" cargo test -p waggledance-core --no-fail-fast -- config project_settings |
| frh-5 | Test the worktree ledger and its surfaces independently | crates/waggledance-core/src/worktree_ledger.rs, crates/waggledance/tests/worktree_ledger_surfaces.rs | frh-1, frh-2 | each of the four verdicts is produced from a real git fixture | rgo}/bin:$PATH" cargo test -p waggledance-core --no-fail-fast -- worktree_ledger |
| frh-6 | Test the release fingerprint and the workload tier independently | crates/xtask/src/fingerprint.rs, crates/xtask/tests/release_check.rs, crates/waggledance/src/upkeep.rs, crates/waggledance-core/src/config.rs | frh-3, frh-4, frh-7 | a src change under an unchanged version fails release-check | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p xtask --no-fail-fast |
| frh-7 | Record the worktree ledger, release fingerprint and workload tier in the knowledge bundle | docs/knowledge/patterns/fleet-worktree-ledger.md, docs/knowledge/patterns/release-fingerprint.md, docs/knowledge/patterns/workload-tier.md, docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md, docs/knowledge/patterns/supervisor-board.md, docs/knowledge/patterns/index.md, docs/knowledge/index.md | frh-2, frh-4, frh-3 | three concepts exist with real anchors | .bee/bin/bee knowledge check |

```json
[
 {
  "id": "frh-1",
  "feature": "fleet-run-hygiene",
  "title": "Classify each project worktree as promoted, in-flight, unpromoted or orphaned",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "files": [
   "crates/waggledance-core/src/worktree_ledger.rs",
   "crates/waggledance-core/src/lib.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md",
   "crates/waggledance-core/src/worktree_sweep.rs"
  ],
  "action": "Implement CONTEXT D1 as a new module crates/waggledance-core/src/worktree_ledger.rs (add `pub mod worktree_ledger;` to lib.rs). Data shape: `pub enum Verdict { Promoted, InFlight, Unpromoted, Orphaned }` (serde snake_case); `pub struct WorktreeFacts { path: PathBuf, branch: Option<String>, ahead: u32, dirty: bool, last_commit_at: Option<String>, live_owner: bool, newest_run: Option<RunRef> }` with `RunRef { id, status }`; `pub struct WorktreeRow { path, branch, feature: Option<String>, ahead, dirty, last_commit_at, verdict, runs: Vec<RunRef>, reason: String }` (Serialize). A pure `pub fn classify(facts: &WorktreeFacts) -> (Verdict, String)` with this order: live_owner -> InFlight; else dirty -> Orphaned; else ahead > 0 -> Unpromoted; else Promoted. The reason is one short English sentence; when newest_run status is `lost` and verdict is Unpromoted or Orphaned it names the run id and says its leader is gone. `feature` is the branch name with a leading `wt/` stripped (None when the branch is not `wt/...`). Git probe: `pub fn probe(root: &Path) -> Result<Vec<RawWorktree>, String>` runs `git -C root worktree list --porcelain`, skips the first entry (the main checkout), skips `prunable`/missing paths with a note, and per worktree reads ahead with `git rev-list --count <main HEAD sha>..<worktree HEAD>` where main HEAD is `git -C root rev-parse HEAD`, dirty with `git -C <wt> status --porcelain --untracked-files=no` non-empty, last commit with `git -C <wt> log -1 --format=%cI`. Then `pub fn ledger(root: &Path, owner: &dyn Fn(&RawWorktree) -> (bool, Vec<RunRef>)) -> Result<Vec<WorktreeRow>, String>` combines probe + caller-supplied owner facts + classify; runs listed newest first, newest_run = first. Also `pub fn bee_session_live(worktree: &Path) -> bool` reusing the existing bee snapshot liveness reader in crates/waggledance-core/src/bee.rs (find how `sessions[].live` is computed and reuse it; read only `.bee/` inside that worktree). Reuse the git invocation helper style of crates/waggledance-core/src/worktree_sweep.rs (search `worktree list --porcelain` there) rather than inventing a new one. Keep git failures as Err(String) per project. Add a few unit tests of classify only (tester adds the rest). Commit with trailer `cell: frh-1`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --no-fail-fast -- worktree_ledger && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "classify is pure and orders live_owner, dirty, ahead",
    "a lost newest run is named in the reason of an unpromoted or orphaned row",
    "the main checkout is never a row"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "never run a mutating git command (no prune, remove, merge, branch -d, fetch)"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 },
 {
  "id": "frh-3",
  "feature": "fleet-run-hygiene",
  "title": "Fingerprint the shipped surface and refuse a changed release without a bump",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "files": [
   "crates/xtask/Cargo.toml",
   "crates/xtask/src/main.rs",
   "crates/xtask/src/fingerprint.rs",
   "Cargo.toml",
   "Cargo.lock",
   ".cargo/config.toml",
   "release-fingerprint.json",
   "crates/waggledance/build.rs",
   "crates/waggledance/Cargo.toml",
   "crates/waggledance/src/cli.rs",
   ".github/workflows/release.yml"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md",
   "docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md",
   "docs/knowledge/patterns/ci-has-never-run-in-this-fork.md"
  ],
  "action": "Implement CONTEXT D4-D6. (a) crates/xtask (publish = false, workspace member, deps: sha2 workspace, serde_json, anyhow; no dependency on the waggledance crates). crates/xtask/src/fingerprint.rs holds the ONE algorithm, std + sha2 only so build.rs can `#[path]` it: `pub fn shipped(paths: &[String]) -> Vec<String>` filters a list of repo-relative posix paths to the shipped surface \u2014 exactly `Cargo.toml`, `Cargo.lock`, `crates/<c>/Cargo.toml`, `crates/<c>/build.rs`, `crates/<c>/src/**`, excluding the xtask crate itself and any path with a segment `tests` or `testdata`; `pub fn include_targets(rel: &str, text: &str) -> Vec<String>` finds every `include_str!(\"..\")` / `include_bytes!(\"..\")` literal in a shipped .rs file and resolves it relative to that file's dir to a normalized repo-relative path (skip results with tests/testdata segments); `pub fn digest(files: &[(String, Vec<u8>)]) -> String` sorts by path and sha256-hashes `path\\0bytes\\0` per file, hex. Surface = shipped(list) plus include targets of the shipped .rs files, deduplicated. (b) crates/xtask/src/main.rs: `release-check [--update]`. Reads the file list from `git ls-tree -r --name-only HEAD` and contents with `git cat-file blob HEAD:<path>` at the workspace root (CARGO_MANIFEST_DIR/../..). Reads the workspace version from Cargo.toml `[workspace.package] version`. Check mode: fail (exit 1, message naming recorded vs current hash prefix and the remedy) when release-fingerprint.json is missing, when its version differs from Cargo.toml's, or when its `shipped` differs while versions are equal; else print `release-check: <version> \u2014 shipped surface (<n> files) matches`. `--update`: refuse when release-fingerprint.json already holds the same version with a different hash ('bump the version first'); else write `{\"version\",\"shipped\",\"files\"}` pretty JSON + newline. .cargo/config.toml alias `xtask = \"run -p xtask --quiet --\"`. Run `cargo xtask release-check --update` once after committing the code so release-fingerprint.json records 0.5.7 over HEAD; commit the JSON in the same cell commit (amend is fine) \u2014 note: the JSON itself is outside the shipped surface. Add a test in crates/xtask (src/main.rs #[cfg(test)] or tests/) asserting release-fingerprint.json's version equals the workspace version. (c) crates/waggledance/build.rs: `#[path = \"../xtask/src/fingerprint.rs\"] mod fingerprint;` lists files with `git ls-files` at the workspace root (fallback: walk crates/ when git fails), reads WORKING-TREE bytes, computes the same surface and digest, emits `cargo:rustc-env=WAGGLEDANCE_SOURCE_FINGERPRINT=<hex>` and `cargo:rerun-if-changed` for every surface file plus Cargo.lock; sha2 as a build-dependency. On any failure emit `unknown`, never fail the build. (d) `waggledance version` (Command::Version in cli.rs) prints a second line `source <hex>`; clap `--version` output is unchanged. (e) release.yml: before Build, a step `cargo xtask release-check` (it needs no target). Commit with trailer `cell: frh-3`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p xtask --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo xtask release-check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p xtask -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo build --profile fast -p waggledance",
  "must_haves": {
   "truths": [
    "release-check passes on the recorded commit",
    "the fingerprint function exists once and build.rs includes it by path",
    "waggledance version prints a source line",
    "clap --version output unchanged"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "the xtask crate never ships: publish = false and release.yml still builds only -p waggledance"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 },
 {
  "id": "frh-2",
  "feature": "fleet-run-hygiene",
  "title": "Show unfinished worktrees on state, ask_state and the supervisor board",
  "lane": "standard",
  "role": "code",
  "deps": [
   "frh-1"
  ],
  "files": [
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/board.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md",
   "docs/knowledge/patterns/supervisor-board.md"
  ],
  "action": "Implement CONTEXT D3 on top of waggledance_core::worktree_ledger (frh-1). Owner facts for a worktree: live when `engine.list_live_runs_for_feature(project, feature)` returns any working run, or `worktree_ledger::bee_session_live(path)`; runs = that feature's runs (use the existing store reads; newest first, cap 3). (1) mcp.rs handle_ask_state one-project answer: add `worktrees: [WorktreeRow]` (all verdicts) to the digest, or `worktrees_error: <msg>` when git fails. Rollup (no project): per project add `worktrees: {unpromoted, orphaned, in_flight}` counts only when any is non-zero (promoted residue counted as `prunable` only when non-zero). Update ask_state_schema description text. CLI `waggledance state` summary rows (agent_cli.rs) carry the same counts; `state <project>` summary prints the rows' branch, verdict, ahead, reason. `--full` must still equal the MCP structuredContent (existing test state_full_equals_the_mcp_structured_content). (2) board.rs: supervisor role only, add `unpromoted: [{project_id, branch, verdict, ahead, reason, answer}]` for verdicts unpromoted and orphaned across every registered project, where answer is `waggledance dispatch --project <id> --leader --task \"merge or drop <branch>: <reason>\"`; probe projects in registry order and stop when 1500 ms have elapsed, setting `unpromoted_truncated: true`. The readable (non-JSON) board prints the list under its own heading after the asks. The board opens registry.db itself and must not go through the daemon; keep that. A project whose git probe fails is skipped silently on the board. Fix existing tests the new fields move. Commit with trailer `cell: frh-2`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast -- mcp agent_cli board && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "one-project ask_state carries worktrees rows",
    "rollup and state summary carry counts only when non-zero",
    "board lists unpromoted and orphaned fleet-wide with a deadline flag",
    "state --full equals MCP structuredContent"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no worktree mutation",
    "the board never calls the daemon"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 },
 {
  "id": "frh-4",
  "feature": "fleet-run-hygiene",
  "title": "Throttle upkeep dispatch fan-out with a workload tier",
  "lane": "standard",
  "role": "code",
  "deps": [
   "frh-2"
  ],
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance-core/src/project_settings.rs",
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md"
  ],
  "action": "Implement CONTEXT D7-D8. config.rs: `pub enum WorkloadTier { Aggressive, Standard, Conservative }` (serde lowercase, Default Aggressive) with `per_pass_cap() -> Option<usize>` (None, Some(3), Some(1)) and `skips_busy_project() -> bool` (false, true, true); new `[fleet]` table `FleetConfig { workload_tier: Option<String> }` on Config (serde default). One resolver `pub fn fleet_tier(env: Option<&str>, config: &Config) -> (WorkloadTier, &'static str source, Vec<String> warnings)`: env WAGGLEDANCE_WORKLOAD_TIER > fleet.workload_tier > default; an unknown value warns and falls through. project_settings.rs: allow top key `workload_tier` (add to TOP_KEYS), field Option<String>; project tier = valid project value else the fleet tier (unknown warns). upkeep.rs `pass`: resolve the fleet tier once per pass (read the env via std::env::var at the run_pass edge and pass it into pass so tests inject it); count Dispatched outcomes; when the cap is reached, every further would-be dispatch becomes a deferred outcome (reuse or add a KindOutcome variant reported as deferred with reason `workload tier <tier>: <n> dispatches this pass`) without calling the dispatcher, and the kind stays due (do not record it as dispatched). Before dispatching for a project whose tier skips busy projects, if the project has any `working` run, defer with reason `workload tier <tier>: project has a working run`. Explicit dispatch paths (handle_dispatch, CLI dispatch) are not touched. Show the tier: ask_state rollup and `waggledance state` summary add top-level `workload_tier: {tier, source}`; one-project digest adds `workload_tier` (the project's effective tier). Commit with trailer `cell: frh-4`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --no-fail-fast -- config project_settings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast -- upkeep mcp agent_cli && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "default aggressive keeps today's upkeep behavior",
    "standard caps at 3 and conservative at 1 per pass",
    "a deferred kind stays due",
    "explicit dispatch is never capped"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "never cap or defer handle_dispatch or CLI dispatch"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 },
 {
  "id": "frh-5",
  "feature": "fleet-run-hygiene",
  "title": "Test the worktree ledger and its surfaces independently",
  "lane": "standard",
  "role": "test",
  "deps": [
   "frh-1",
   "frh-2"
  ],
  "files": [
   "crates/waggledance-core/src/worktree_ledger.rs",
   "crates/waggledance/tests/worktree_ledger_surfaces.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md"
  ],
  "action": "You did not write frh-1/frh-2; verify them against CONTEXT D1-D3 and add tests. Core: build a real git fixture in a tempdir (main repo with one commit, plus linked worktrees made with `git worktree add -b wt/<f>`): one merged (ahead 0, clean) -> promoted; one with a new commit -> unpromoted; one with an uncommitted edit to a tracked file -> orphaned; one with owner live -> in_flight; a lost newest run named in the reason; the main checkout never appears; a non-git root returns Err. Surfaces: a test that drives ask_state one-project and rollup (and board JSON for a supervisor) against a registered fixture project, asserting the rows/counts/answer line and that promoted alone produces no rollup counts except prunable. Follow existing test harness patterns in crates/waggledance/src/mcp.rs tests and board.rs tests (search for how they build an Engine and a registry). Report any behavior that contradicts CONTEXT as a finding rather than changing production code. Commit with trailer `cell: frh-5`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --no-fail-fast -- worktree_ledger && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast -- worktree && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "each of the four verdicts is produced from a real git fixture",
    "surfaces carry rows, counts and the board answer line"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "do not edit production code paths beyond test modules"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 },
 {
  "id": "frh-6",
  "feature": "fleet-run-hygiene",
  "title": "Test the release fingerprint and the workload tier independently",
  "lane": "standard",
  "role": "test",
  "deps": [
   "frh-3",
   "frh-4",
   "frh-7"
  ],
  "files": [
   "crates/xtask/src/fingerprint.rs",
   "crates/xtask/tests/release_check.rs",
   "crates/waggledance/src/upkeep.rs",
   "crates/waggledance-core/src/config.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md"
  ],
  "action": "You did not write frh-3/frh-4; verify them against CONTEXT D4-D8 and add tests. Fingerprint: shipped() excludes tests/testdata and xtask, includes manifests/lockfile/src/build.rs; include_targets resolves `../../../docs/x.md` from crates/waggledance/src/a.rs to docs/x.md; digest is order-independent of input order and changes when one byte changes. release-check: in a tempdir git repo with a minimal workspace layout, record with --update, then commit a src change -> check fails; --update under the same version refuses; bump the version -> --update records and check passes; a test-only change under crates/<c>/tests does not change the hash. Workload tier: resolver precedence env > config > default with an unknown value warning; upkeep pass under standard dispatches at most 3 of 5 due projects and reports the rest deferred and still due; conservative 1; aggressive all 5 (unchanged behavior); a project with a working run is deferred under standard and dispatched under aggressive. Use upkeep.rs's existing fake Prober/Dispatcher test seams. Also confirm by running `./target/.../waggledance version` from `cargo build --profile fast -p waggledance --message-format=json` (resolve the executable path from the JSON) that the source line equals `cargo xtask release-check`'s recorded hash on a clean tree \u2014 report it in the cap proof. Report contradictions as findings. Commit with trailer `cell: frh-6`. Also check frh-7's three knowledge concepts against the code you tested (anchors exist, claims match behavior) and run `.bee/bin/bee knowledge check`; report mismatches as findings.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p xtask --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --no-fail-fast -- upkeep && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --no-fail-fast -- config && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p xtask -p waggledance-core -p waggledance --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a src change under an unchanged version fails release-check",
    "tier caps and deferral proven with the upkeep fakes",
    "the binary's source hash matches HEAD on a clean tree"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "do not edit production code paths beyond test modules"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 },
 {
  "id": "frh-7",
  "feature": "fleet-run-hygiene",
  "title": "Record the worktree ledger, release fingerprint and workload tier in the knowledge bundle",
  "lane": "standard",
  "role": "docs",
  "deps": [
   "frh-2",
   "frh-4",
   "frh-3"
  ],
  "files": [
   "docs/knowledge/patterns/fleet-worktree-ledger.md",
   "docs/knowledge/patterns/release-fingerprint.md",
   "docs/knowledge/patterns/workload-tier.md",
   "docs/knowledge/patterns/the-binary-you-ran-is-not-the-one-you-built.md",
   "docs/knowledge/patterns/supervisor-board.md",
   "docs/knowledge/patterns/index.md",
   "docs/knowledge/index.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/fleet-run-hygiene/CONTEXT.md",
   "docs/history/fleet-run-hygiene/plan.md"
  ],
  "action": "Write three bee.pattern concepts in the frontmatter shape of docs/knowledge/patterns/supervisor-board.md (type, title, description, timestamp 2026-12-11, bee: id, lifecycle active, areas, anchors to the real files, sources the CONTEXT/plan, polarity practice, signature). fleet-worktree-ledger: the four verdicts and their order, owner facts, where they surface, never mutates, the board deadline. release-fingerprint: the surface, HEAD vs working tree, `cargo xtask release-check [--update]`, the bump flow (commit code, bump version, `--update`, commit JSON), the version test, `waggledance version` source line. workload-tier: values, caps, precedence, what it never changes. Add a short pointer section to the-binary-you-ran-is-not-the-one-you-built.md naming `waggledance version`'s source line as the content check, and to supervisor-board.md naming the unpromoted list. Add index lines. Prose plain and short; do not copy struct fields, point to the files. Run `.bee/bin/bee knowledge check` and fix what it flags for these files. Commit with trailer `cell: frh-7`.",
  "verify": ".bee/bin/bee knowledge check",
  "must_haves": {
   "truths": [
    "three concepts exist with real anchors",
    "index lists them",
    "binary pattern points to the source line"
   ],
   "artifacts": [],
   "key_links": [],
   "prohibitions": [
    "no code comments"
   ],
   "open_choices": [],
   "why": "spec drop sup-20261211-1b7b: talos lessons, waggledance share",
   "out_of_scope": [
    "any worktree mutation",
    "bee's own worker parallelism"
   ]
  }
 }
]
```

## Test matrix

| Scenario | Pass when |
|---|---|
| happy: one worktree per verdict in a git fixture | Pass when classify yields promoted, in_flight, unpromoted, orphaned for the four |
| edge: newest run `lost` on an unpromoted worktree | Pass when the reason names the run id |
| error: project root not a git repo | Pass when that project shows a worktrees_error and the rest still answer |
| happy: release-check on the recording commit | Pass when it exits 0 |
| error: src edit under the same version | Pass when release-check exits 1 naming both hashes |
| edge: test-only edit | Pass when the hash is unchanged |
| happy: standard tier, 5 due projects | Pass when 3 dispatched and 2 deferred, still due |
| same scenario on main and head: aggressive tier | Pass when all 5 dispatch, as on main |

## Open Questions

(none) — `.github/workflows/release.yml` is an owner-first path, so the
merged gate waits for the owner.

## Proof

- Cell: its filtered tests + clippy on the touched crate.
- Feature: `bee test` in the worktree. Live (`green:live`, verify-app):
  rebuilt binary, `waggledance state`, `state waggledance --full` and
  `board --json` in a disposable HOME against a git fixture with one
  worktree per verdict; `cargo xtask release-check` green on the bump
  commit and red after a src edit; `waggledance version` hash equals the
  xtask HEAD hash on a clean tree.

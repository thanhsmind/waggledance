# wd-goal-verification plan

Epic map by PRD ID. Each code cell has its own independent test cell. Cells that add a migration to `repository.rs` run in a chain so they never edit it at once. Decisions are in `CONTEXT.md`. The Bee contract draft is `protocol-v1.md`.

Deviation, recorded: the multi-phase skeleton asks for ten live reviewer lanes per PR. Eleven IDs times ten lanes costs more than the build. Each cell proves itself with unit tests plus an independent tester. The live proof runs once at the end through `verify-app` against a disposable HOME.

## P0, first wave

| ID | Cells | Depends on |
|---|---|---|
| WD-01 | wgv-1, wgv-1t (guard, transitions, requeue cap) · wgv-2, wgv-2t (reconcile, 24h warning) | wgv-2 after wgv-1 |
| WD-02 | wgv-3, wgv-3t (parser, evaluator, fixtures) · wgv-4, wgv-4t (store, show, accept) | wgv-4 after wgv-1, wgv-2, wgv-3 |
| WD-03 | wgv-5, wgv-5t (mode, pilot, permissions) | after wgv-4 (migration chain) |
| WD-06 | wgv-6, wgv-6t (runner label, ci trigger, doctor drift, local package) | none |

## P1 and P2, second wave

Added once the first wave lands, so their briefs cite the real code: WD-04 deps, WD-05 report, WD-07 continuation, WD-08 limits, WD-09 routing, WD-10 goals, WD-11 nightly review.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | Status writes overwrite any status, terminal included | read | crates/waggledance-core/src/repository.rs:583 | `"UPDATE runs SET status=?2, updated_at=?3,` ... `WHERE id=?1"` |
| 2 | finish_run has no terminal guard either | read | crates/waggledance-core/src/repository.rs:732 | `"UPDATE runs SET status=?2, updated_at=?3,` |
| 3 | Requeue increments attempts with no cap | read | crates/waggledance-core/src/repository.rs:541 | `"UPDATE runs SET status='queued', attempts=attempts+1 WHERE id=?1 AND status='working'"` |
| 4 | Default leader mode is bypass | read | crates/waggledance-core/src/config.rs:57 | `mode: "bypassPermissions".into(),` |
| 5 | Nine old working runs exist | ran | sqlite3 -readonly ~/.waggledance/registry.db | `run-0bbd09e2fd49f9ee|beehive|2026-09-20T15:06:18` plus 8 goglbe-tools rows |
| 6 | ci workflow never ran | ran | gh api repos/{owner}/{repo}/actions/workflows/ci.yml/runs | `0` |
| 7 | macOS release job rejected at queue | ran | gh api .../check-runs/149990822810/annotations | `The configuration 'macos-14-arm64-us-default' is not supported` |
| 8 | Migrations are a numbered list ending at 20 | read | crates/waggledance-core/src/repository.rs:1456 | `(20, migration_20_inbox_answered),` |
| 9 | The merged WD reader still parses the superseded bee.result/v1 draft | ran | rg -l "bee.result/v1" crates | `crates/waggledance-core/tests/bee_result_fixtures.rs` |

## Cells — current slice (preview)

Slice 3 (plan rev 29; rev 29 adds wg-48 + wg-48t: wg-47t found D1, a generated_at that does not parse hides later honest verdicts, D2, required CI is met by a non-ci ref, D3, the skew is whole seconds, and D4, a skipped job of the check name passes; after wg-47t in series; rev 28 adds wg-47 + wg-47t: owner request improve-261219-wd02-fixture-evidence-boundary-v1 (WD-02 fixture-evidence boundary); a required CI pass with no well-formed ref adds no reason, the live CI check accepts any workflow at the headSha, a far-future generated_at hides later verdicts, and a legacy result after a verdict becomes latest; after wg-46t in series; rev 27 adds docs cell wg-46 + tester wg-46t: the rev26 independent review found P3-2, the knowledge text gives the wrong cause for F-43t-2 and reads as denying the post-fold resolve; after wg-45t in series; rev 26 adds wg-45 + wg-45t: the rev25 independent review found P2-1, resolve pops a .. lexically after the first missing component so a .. across an existing symlink into another project counts; resolve now follows every existing component of the tail; after wg-44t in series; rev 26 adds wg-45 + wg-45t: the rev25 independent review found P2-1, resolve pops a .. lexically after the first missing component so a .. across an existing symlink into another project counts; resolve now follows every existing component of the tail; after wg-44t in series; rev 25 adds wg-44 + wg-44t: the rev24 independent review found P2-A, a .. after a missing component lands on an existing --wt-- symlink that resolve never follows and the fold strips, so another project's cost counts; P3-A, the new agent_usage fixtures cannot pass on Windows; P3-B, the knowledge text overstates a --wt-- root; the guard now folds only a fully physical path; after wg-43t in series; rev 24 adds wg-43 + wg-43t: the rev23 independent review found P2-1, the fold-first branch trusts a raw --wt-- spelling so a sibling worktree symlink into another project counts, P2-2, a dangling or looping symlink inside the root is judged by its spelling, and P3-1, a root whose own name holds --wt-- never counts; the guard now trusts only resolved paths; after wg-42t in series; rev 23 adds wg-42 + wg-42t: wg-41t found D-41t-1, folding a resolved path can uncover a symlink that points into another project, so the folded path is resolved again; wg-42 also syncs the knowledge line; a nested registered project (O-41t-1) is reported as a limit; after wg-41t in series; rev 22 adds wg-41 + wg-41t: wg-40t found D-40t-1, the registered-spelling branch counts a session in a symlink inside the root that points into another project, so a directory is local only through its resolved path or its resolved folded worktree, and a relative directory is unknown; after wg-40t in series; rev 21 adds wg-40 + wg-40t: wg-38t2 found D-38t2-1..3, the session directory guard compares a removed or ..-spelled cwd lexically and against the canonical root only, so a removed ../proj-2 path counts another project and a symlink-registered root drops its own cost; wg-40 judges the resolved path and the registered spelling, after wg-39t2 in series; rev 20 adds wg-38 + wg-38t2: wg-38t found D-38t-1, a run whose OpenCode or pi session sits in another directory is costed as its own, so the cost reads unknown unless the session directory is the run's project root, below it or its worktree; and wg-39 + wg-39t2: CI 50432246718 test-windows showed the new-leader mode check can run twice when the run ends during the mode settle, so the check runs once; all four touch delivery.rs and run in series; rev 19 rev 22 adds wg-41 + wg-41t: wg-40t found D-40t-1, the registered-spelling branch counts a session in a symlink inside the root that points into another project, so a directory is local only through its resolved path or its resolved folded worktree, and a relative directory is unknown; after wg-40t in series; rev 21 adds wg-40 + wg-40t: wg-38t2 found D-38t2-1..3, the session directory guard compares a removed or ..-spelled cwd lexically and against the canonical root only, so a removed ../proj-2 path counts another project and a symlink-registered root drops its own cost; wg-40 judges the resolved path and the registered spelling, after wg-39t2 in series; rev 20 adds wg-38 + wg-38t2: wg-38t found D-38t-1, a run whose OpenCode or pi session sits in another directory is costed as its own, so the cost reads unknown unless the session directory is the run's project root, below it or its worktree; and wg-39 + wg-39t2: CI 50432246718 test-windows showed the new-leader mode check can run twice when the run ends during the mode settle, so the check runs once; all four touch delivery.rs and run in series; rev 19 rev 21 adds wg-40 + wg-40t: wg-38t2 found D-38t2-1..3, the session directory guard compares a removed or ..-spelled cwd lexically and against the canonical root only, so a removed ../proj-2 path counts another project and a symlink-registered root drops its own cost; wg-40 judges the resolved path and the registered spelling, after wg-39t2 in series; rev 20 adds wg-38 + wg-38t2: wg-38t found D-38t-1, a run whose OpenCode or pi session sits in another directory is costed as its own, so the cost reads unknown unless the session directory is the run's project root, below it or its worktree; and wg-39 + wg-39t2: CI 50432246718 test-windows showed the new-leader mode check can run twice when the run ends during the mode settle, so the check runs once; all four touch delivery.rs and run in series; rev 19 rev 20 adds wg-38 + wg-38t2: wg-38t found D-38t-1, a run whose OpenCode or pi session sits in another directory is costed as its own, so the cost reads unknown unless the session directory is the run's project root, below it or its worktree; and wg-39 + wg-39t2: CI 50432246718 test-windows showed the new-leader mode check can run twice when the run ends during the mode settle, so the check runs once; all four touch delivery.rs and run in series; rev 19 rev 19 adds wg-38t: wg-32t proved the daily budget only with pi transcripts, so an OpenCode-format store in a sandbox home is driven through the real delivery tick (own-window cost, session reuse, unknown when missing, upkeep held at or over the budget while owner work goes on); a fix cell follows only if it finds a defect; rev 18 rev 18 adds wg-36t/wg-36/wg-36t2 for the residual P3 of wg-35t (julianday keeps milliseconds while times are written in nanoseconds, so a result mail under 1 ms before a run may release a hold), probed also under other offsets and across a restart, fixed only if the probe shows a defect, and wg-37t, a sandbox comparison of position-first and score-first ranking for a policy with no order that changes no policy (owner decides, audit f6be6e78); rev 17 rev 17 adds wg-35/wg-35t after the independent review of rev 16: a requeued run of another corr kept a leader's hold until expiry (P2-1), so only a working or blocked run counts as waiting, and mail and run times are compared as instants instead of text (P3-1); rev 16 rev 16 adds wg-32/wg-32t, wg-33/wg-33t and wg-34t after the owner's review of 0b46c88: the daily budget never holds upkeep because report_rows hardcodes run cost unknown, so wg-32 records each pi or opencode run's cost from its own runner transcript by exact Paseo id join and wg-32t drives known, equal, over and unknown budgets through the real tick; D-1 (a result mail for one corr ends another corr's wait on a shared leader) gets a minimal cross-corr hold ownership check with the repro kept as a negative test (wg-33); case 3 coverage returns on the PRD branch through neutral probes that a mail never stands in for a human decision (wg-33t); and WD-09 is compared against the benchmark order in a sandbox instead of the old DB's zero fallbacks (wg-34t); rev 15 rev 15 adds wg-30/wg-30t/wg-31t after the owner's review of 44a2b3b: the handoff note of run-7bc1e7509186b17d named leader 5c90bd55 (the grandparent's) instead of 5eb37190, because a fresh leader's pane stays `paseo:pending` until its first turn ends; the wider result-mail release of wg-29 needs an independent edge-case probe; and the daily budget must be driven through the real delivery tick; rev 14 rev 14 adds wg-29/wg-29t after a read-only copy of the live DB showed run-6ebbbaecd1f7a25e queued 31 minutes after its family's work was reported: the result mail for an owner-dispatched corr (no wd task row) never releases the hold the handed-off leader set, so the parent run stays working until the 120-minute hold expires and its follow-ups wait; rev 13 adds wg-28/wg-28t after ci 50355992531 at cb2ad7e showed test-windows hang 41 minutes in the e2e_daemon restart test: the detached daemon inherits the `waggledance restart` stdout pipe on Windows, so a caller reading it never sees EOF; rev 12 adds wg-27 after `cargo fmt --all --check`, the first CI step, reported three diffs in reply.rs and waggledance_home.rs at ed48662, and drops the doc comment wg-23 added to data_dir_choice; rev 11 adds wg-23/wg-23t, wg-24/wg-24t and wg-25/wg-25t after the owner directive run-9a1470150d4a2439 lifted the Windows seams: WAGGLEDANCE_HOME data dir isolation (32 Windows reds at 0bf0b5d), the reply timeout tree kill and the doctor CRLF snippet, plus the WD-04 transitive and replay cycle refusal, the WD-09 final status assertion and the ETXTBSY upkeep flake; the release.yml macos-15 and dry-run change waits for a human-approved owner-first gate; rev 10 adds wg-21/wg-21t and wg-22/wg-22t after the owner asked to check WD-01 and WD-08 against their criteria and the leader found at 65f1fcd that no test reopens a file-backed DB with the nine old runs and applies again, and no test drains an upkeep queue over several rounds of a slow mock; rev 9 adds wg-20/wg-20t after wg-14r reported, and the leader reproduced through the real binary on a temp DB at ea9d33f, that `result ingest` prints acceptance not_required for F02 and F07 while `result show` prints pending for the same row; CONTEXT D3 and protocol section 5 make pending the answer, so ingest is the bug; rev 8 adds wg-18/wg-18t after ci 50301588704 at 7be9c93 showed the Linux test job red only in bee_wg14_recheck, which read a local-only /tmp bundle the repo already vendors, and wg-19/wg-19t for the Windows failures traced to test fixtures that assume Unix (CRLF checkout of a digest fixture, raw Windows paths spliced into JSON, verbatim canonical paths given to git, a mixed-separator expected path); the CLI tests whose temp HOME is ignored on Windows because data_dir uses dirs::home_dir, the e2e daemon tests, the reply timeout kill and the doctor CRLF snippet stay out, owner gate; rev 7 adds wg-17/wg-17t after ci 50294760979 at 95d54a5 showed test-windows stop after its first binary with 11 failures, each traced to a test fixture that assumes Unix (verbatim canonical paths given to git, a raw Windows path in a JSON literal, /bin/sh and /bin/echo argv, a Unix absolute path), and wg-14r to re-confirm independently the two production fixes tester wg-14t made; the doctor CRLF snippet failure and the delivery mode flake stay out, owner gate; rev 6 adds wg-16 after the owner's 2026-12-18 review reproduced at ceccf1f that a confirmation file a worker writes itself, with correct path, hash, scope and by=human, reads accepted, and that a request with no required criterion reads verified on a bare claim; rev 5 adds wg-15 after the first ci run at 9da2a34 showed the Windows job never compiled: Unix-only test code without a cfg(unix) gate; rev 3 added wg-14b after wg-14 left identity adopted from the verdict when no request was stored; rev 4 adds wg-14c after a sibling reconciliation reproduced on a42bf2c a dangling evidence ref read as verified and an agent-made acceptance read as accepted, and widens wg-14t to all 17 Bee samples, store-level F08/F09 on a temporary DB and five adversarial cases with positive controls). Slices 1 and 2 (wg-1..wg-13t) are capped and merged at 3ebc2f4.

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| wg-14 | Read bee-verdict/1 from the real Bee CLI and re-check it against the stored request | crates/waggledance-core/src/bee_verdict.rs (new), bee_result.rs, verification.rs, mcp.rs, agent_cli.rs, protocol-v1.md | — | WD reads Bee's real verdict and never upgrades it | cargo test + clippy |
| wg-14b | Store the verify request WD issues and fail closed without one | verification.rs, bee_verdict.rs, mcp.rs, agent_cli.rs, cli.rs, goals.rs, repository.rs, protocol-v1.md | wg-14 | a swapped task or a run with no stored request is never verified | cargo test + clippy |
| wg-14c | Resolve every evidence ref at the revision and accept only a resolved human confirmation | bee_verdict.rs, verification.rs, protocol-v1.md | wg-14, wg-14b | a ref that does not resolve to a real record at the SHA is never verified; an agent or unresolved confirmation is never accepted | cargo test + clippy |
| wg-14t | Run Bee's real fixtures and CLI output through the WD reader | crates/waggledance-core/tests/fixtures/bee-verdict-v1/ (new), tests/bee_verdict_fixtures.rs (new), crates/waggledance/tests/bee_verdict_store.rs (new), reports/wg-14t.md | wg-14, wg-14b, wg-14c | 17 Bee samples, F08/F09 on a temporary DB, adversarial A–E with positive controls, live bin/bee | cargo test bee_verdict + live bin/bee table |
| wg-15 | Gate Unix-only test code so the Windows CI job compiles | agent_usage.rs, bee_verdict.rs, tests/bee_global_config_cli.rs, bee_upgrade.rs, mcp.rs, agent_cli.rs, paseo.rs (test code only) | wg-14t | the ci test-windows job compiles | clippy + cargo test, then ci at the pushed SHA |
| wg-15t | Check every Unix-only test use is gated and the Linux suite is unchanged | reports/wg-15t.md | wg-15 | a table of every Unix-only use and its gate | workspace clippy + test against the 54700de baseline |
| wg-16 | Accept only on a trusted human decision and never verify a request with no required proof | bee_verdict.rs, verification.rs, tests/bee_verdict_fixtures.rs, protocol-v1.md | wg-15 | a self-made confirmation file is never accepted; no required criterion is never verified | cargo test bee_verdict verification + clippy |
| wg-16t | Independently test trusted human acceptance and the no-required-proof case through the real Bee CLI | tests/bee_acceptance_trust.rs (new), reports/wg-16t.md | wg-16 | negatives through the real binary, positive controls with a simulated trusted source, live bin/bee, red check | cargo test bee_acceptance_trust + live bin/bee |
| wg-17 | Make the Unix-only test fixtures run on the Windows CI job and run every test binary there | agent_cli.rs, board.rs, mcp.rs, reply.rs, setup.rs, wake.rs (test code only), ci.yml test-windows step | wg-16t | the 11 fixtures run on Windows; every binary runs with --no-fail-fast | clippy + cargo test, then ci at the pushed SHA |
| wg-17t | Check the Windows fixture fixes keep every assertion and the Linux suite unchanged | reports/wg-17t.md | wg-17 | an assert table per test and equal Linux counts | workspace clippy + test at wg-17 and its parent |
| wg-14r | Independently re-confirm the two production fixes wg-14t made, F01-F09 on a temp DB, A-E and the real Bee CLI | tests/bee_wg14_recheck.rs (new), reports/wg-14r.md | wg-16t | F07 null identity reads unverified, F09 stale order holds, each red when its fix is reverted | cargo test + live bin/bee |
| wg-18 | Read the wg-14r recheck bundle from the vendored fixtures instead of /tmp | tests/bee_wg14_recheck.rs | wg-14r | the recheck runs 10/0 without /tmp/bee-wd-exchange | clippy + cargo test --test bee_wg14_recheck |
| wg-18t | Check the recheck test runs from a clean checkout and keeps every assertion | reports/wg-18t.md | wg-18 | an assert table, counts from a git archive export, a red check | cargo test --test bee_wg14_recheck |
| wg-19 | Make the remaining Unix-only test fixtures valid on Windows | .gitattributes, tests/bee_verdict_fixtures.rs, bee.rs, worktree_ledger.rs (test code only), tests/worktree_ledger_surfaces.rs, tests/bee_global_config_cli.rs | wg-14r | 15 fixtures valid on Windows, no production hunk | clippy + the listed tests, then ci at the pushed SHA |
| wg-19t | Check the Windows fixture fixes keep every assertion and change no production code | reports/wg-19t.md | wg-19 | a hunk check, an assert table and equal Linux counts | workspace clippy + test at wg-19 and its parent |
| wg-23 | Let WAGGLEDANCE_HOME choose the data directory and isolate the test harnesses on Windows | crates/waggledance-core/src/config.rs, crates/waggledance-core/src/bee_global_config.rs, crates/waggledance/src/doctor.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/setup.rs, crates/waggledance/src/paseo.rs, crates/waggledance/src/delivery.rs, crates/waggledance/tests/bee_acceptance_parity.rs, crates/waggledance/tests/bee_acceptance_trust.rs, crates/waggledance/tests/bee_verdict_store.rs, crates/waggledance/tests/bee_wg14_recheck.rs, crates/waggledance/tests/e2e_daemon.rs, crates/waggledance/tests/bee_global_config_cli.rs, crates/waggledance/tests/worktree_ledger_surfaces.rs, docs/history/wd-goal-verification/protocol-v1.md | — | WAGGLEDANCE_HOME non-empty sets the data dir and skips the D2 migration; unset or empty WAGGLEDANCE_HOME leaves the data dir exactly as before; every waggledance data path goes through data_dir(); a leader never receives WAGGLEDANCE_HOME from a payload or project config; every CLI test harness pins WAGGLEDANCE_HOME inside its temp HOME | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test --workspace --no-fail-fast |
| wg-23t | Independently prove WAGGLEDANCE_HOME isolates data and never reaches a leader | crates/waggledance/tests/waggledance_home.rs, docs/history/wd-goal-verification/reports/wg-23t.md | wg-23 | data, registry and config follow WAGGLEDANCE_HOME through the real binary; nothing is written under the real HOME when it is set; the leader env never carries WAGGLEDANCE_HOME; the tests go red when the fix is reverted | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance-core config:: |
| wg-24 | Kill the reply command's whole process tree on timeout and normalise CRLF in the doctor template | crates/waggledance/src/reply.rs, crates/waggledance/Cargo.toml, Cargo.lock, crates/waggledance/src/doctor.rs, .gitattributes | wg-23t | on timeout the route command and its descendants are killed on Windows and Unix; no process outside the command's tree is touched; the doctor snippet is the same for CRLF and LF templates; templates check out with LF | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance doctor:: |
| wg-24t | Independently prove the timeout kills only the command's tree and the doctor snippet ignores line endings | crates/waggledance/src/reply.rs, crates/waggledance/src/doctor.rs, docs/history/wd-goal-verification/reports/wg-24t.md | wg-24 | the unrelated process survives the timeout; command and grandchild are gone after the timeout; CRLF and mixed templates give the LF snippet; each new test goes red when its fix is reverted | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance doctor:: |
| wg-25 | Refuse transitive dependency cycles including on replay, assert the final status when every provider fails, retry ETXTBSY in the upkeep git test | crates/waggledance-core/src/engine.rs, crates/waggledance-core/src/repository.rs, crates/waggledance/src/mcp.rs, crates/waggledance/src/delivery.rs, crates/waggledance/src/upkeep.rs, docs/history/wd-goal-verification/protocol-v1.md | wg-24t | a transitive cycle of three or more hops is refused at dispatch; a replay that would close a cycle is refused; a different-deps replay is reported, an identical one returns the existing run; the final status and reason after every provider fails are asserted; the upkeep real_git test retries ETXTBSY | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance upkeep:: |
| wg-25t | Independently prove transitive and replay cycles are refused and the all-providers-failed status is final | crates/waggledance/tests/dependency_cycles.rs, crates/waggledance/src/delivery.rs, docs/history/wd-goal-verification/reports/wg-25t.md | wg-25 | transitive and replay cycles are refused through the real surface; the all-providers-failed run ends lost with the reason; the tests go red without the transitive walk | PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" cargo test -p waggledance delivery:: |
| wg-27 | Format reply.rs and waggledance_home.rs and drop the new doc comment on data_dir_choice | crates/waggledance/src/reply.rs, crates/waggledance/tests/waggledance_home.rs, crates/waggledance-core/src/config.rs | wg-25t | `cargo fmt --all --check` is clean and no new comment remains | cargo fmt --check + clippy + reply:: + waggledance_home |
| wg-27t | Independently confirm wg-27 changes only formatting and the three comment lines | docs/history/wd-goal-verification/reports/wg-27t.md | wg-27 | a report proving the diff is format-only | cargo fmt --check + reply:: + waggledance_home |
| wg-28 | Keep the detached daemon from inheriting the caller's stdio handles on Windows, and make the e2e daemon helper unable to hang | crates/waggledance/src/runtime.rs, crates/waggledance/tests/e2e_daemon.rs | wg-27t | `waggledance restart` through a pipe returns on Windows; the e2e daemon helper returns by its deadline | cargo fmt --check + clippy + e2e_daemon + runtime:: |
| wg-28t | Independently confirm the Windows handle fix is scoped and the e2e daemon helper cannot hang | docs/history/wd-goal-verification/reports/wg-28t.md | wg-28 | a report proving the fix is Windows-only and the helper is bounded | cargo fmt --check + e2e_daemon + runtime:: |
| wg-29 | Release the hold of a corr's open-run leaders when its result mail arrives, even without a wd task row | crates/waggledance/src/mail.rs | wg-28t | a result mail on an owner corr frees the handed-off leader's hold | fmt + clippy + mail:: |
| wg-29t | Independently prove the observed handoff case on a temp DB: release, owner, restart, criteria, reviewer, retry bound, single delivery | crates/waggledance/src/delivery.rs, docs/history/wd-goal-verification/reports/wg-29t.md | wg-29 | the observed case reproduced on a temp DB, green after, red before | fmt + clippy + delivery:: + mail:: |
| wg-30 | Name the handed-off run's own leader in the handoff note, never an older family leader | crates/waggledance/src/delivery.rs, docs/knowledge/patterns/paseo-leader-dispatch.md | wg-29t | the handoff header names the leader that actually handed off | fmt + clippy + delivery:: |
| wg-30t | Independently probe the result-mail hold release on edge cases and the corrected handoff note | crates/waggledance/src/delivery.rs, docs/history/wd-goal-verification/reports/wg-30t.md | wg-30 | a per-case verdict with any defect reproduced | fmt + clippy + delivery:: + mail:: |
| wg-31t | Drive the daily budget through the real delivery tick on a temp DB and pin where spend comes from | crates/waggledance/src/delivery.rs, docs/history/wd-goal-verification/reports/wg-31t.md | wg-30t | a per-budget table through the real tick and the exact cost-source limit | fmt + clippy + delivery:: |
| wg-32 | Record each run's cost from its own runner transcript so the daily budget can hold upkeep | repository.rs, engine.rs, config.rs, agent_usage.rs, delivery.rs, report.rs, supervisor-daemon.md | wg-31t | known spend at or over budget holds upkeep; unknown stays unknown | fmt + clippy + core lib + delivery:: + report:: |
| wg-32t | Drive the daily budget with known and unknown run cost through the real delivery tick on a temp DB | delivery.rs, reports/wg-32t.md | wg-32 | per-budget table and WD-05 reconcile | fmt + clippy + delivery:: + report:: |
| wg-33 | Release a leader's hold on a result mail only when no other corr's open run still waits on that leader | mail.rs, delivery.rs, engine.rs, repository.rs, paseo-leader-dispatch.md | wg-32t | D-1 repro red then green and kept | fmt + clippy + delivery:: + mail:: |
| wg-33t | Probe that a result mail never stands in for a human decision on a blocked run, on both branches | delivery.rs, reports/wg-33t.md | wg-33 | per-probe verdict, branch-neutral | fmt + clippy + delivery:: + mail:: |
| wg-34t | Compare routed delivery against the benchmark order and prove each fallback carries its reason | delivery.rs, reports/wg-34t.md | wg-33t | per-scenario table | fmt + clippy + delivery:: + routing:: + report:: |
| wg-35 | Count only a working or blocked run of another corr as waiting on a leader, and order mail and run times as instants | mail.rs, repository.rs, delivery.rs | wg-34t | requeued-run repro and fraction-length order red then green | fmt + clippy + core result_mail + delivery:: + mail:: |
| wg-35t | Probe the requeued-run hold release and the instant ordering of mail and run times | delivery.rs, reports/wg-35t.md | wg-35 | per-probe table | fmt + clippy + delivery:: + mail:: |
| wg-36t | Probe the hold release for a mail under 1 ms before a run, other offsets and a restart | repository.rs, delivery.rs, reports/wg-36t.md | wg-35t | per-probe table with exact repro for each defect | fmt + clippy + core result_mail + delivery:: + mail:: |
| wg-36 | Order a result mail and a run by their full sub-millisecond instant (NOOP if wg-36t finds no defect) | repository.rs, mail.rs, delivery.rs | wg-36t | wg-36t repro red then green | fmt + clippy + core result_mail + delivery:: + mail:: |
| wg-36t2 | Independently probe the hold release after wg-36, with a mutation check | delivery.rs, reports/wg-36t2.md | wg-36 | per-probe table + mutation result | fmt + clippy + core result_mail + delivery:: + mail:: |
| wg-37t | Compare position-first and score-first ranking for a no-order policy in a sandbox, no policy change | routing.rs, reports/wg-37t.md | wg-34t | per-scenario table + pros/cons | fmt + clippy + routing:: |
| wg-38t | Drive the daily budget with OpenCode-format run cost through the real delivery tick | delivery.rs, reports/wg-38t.md | wg-36t2 | per-case table + SQL reconcile, exact repro per defect | fmt + clippy + delivery:: |
| wg-38 | Read a run's cost as unknown when its runner session belongs to another directory | agent_usage.rs, delivery.rs | wg-38t | red-first D-38t-1 repro + agent_usage unit tests | fmt + clippy + agent_usage:: + delivery:: |
| wg-38t2 | Independently probe the foreign-session cost guard through delivery | delivery.rs, reports/wg-38t2.md | wg-38 | probes + mutation | fmt + clippy + delivery:: |
| wg-39 | Check a new leader's mode once even when its run ends during the mode settle | delivery.rs | wg-38t2 | deterministic red-first double set_mode test | fmt + clippy + delivery:: |
| wg-39t2 | Independently probe the single mode check under run-end races | delivery.rs, reports/wg-39t2.md | wg-39 | four orderings + 20-run loop + mutation | fmt + clippy + delivery:: |
| wg-40 | Judge a session directory by its resolved path and its registered spelling | agent_usage.rs, delivery.rs | wg-39t2 | red-first wg38t2_repro tests + agent_usage unit tests | fmt + clippy + agent_usage:: + delivery:: |
| wg-40t | Independently probe the resolved session directory guard | delivery.rs, reports/wg-40t.md | wg-40 | probes + mutation | fmt + clippy + delivery:: |
| wg-41 | Resolve the folded worktree path instead of trusting the registered spelling | agent_usage.rs, delivery.rs | wg-40t | red-first wg40t_repro + agent_usage unit tests | fmt + clippy + agent_usage:: + delivery:: |
| wg-41t | Independently probe the resolved-only session directory guard | delivery.rs, reports/wg-41t.md | wg-41 | probes + mutation | fmt + clippy + delivery:: |
| wg-42 | Follow a symlink the worktree fold uncovers before judging the session directory | agent_usage.rs, delivery.rs, supervisor-daemon.md | wg-41t | red-first wg41t_repro + agent_usage unit test | fmt + clippy + agent_usage:: + delivery:: |
| wg-42t | Independently probe the twice-resolved session directory guard | delivery.rs, reports/wg-42t.md | wg-42 | probes + mutation | fmt + clippy + delivery:: |
| wg-43 | Judge a session directory only by where it physically resolves | agent_usage.rs, delivery.rs, supervisor-daemon.md | wg-42t | red-first per review case + agent_usage unit tests | fmt + clippy + agent_usage:: + delivery:: |
| wg-43t | Independently probe the physical-location session directory guard | delivery.rs, reports/wg-43t.md | wg-43 | probes + mutations | fmt + clippy + delivery:: |
| wg-44 | Follow every symlink a dot-dot replay uncovers before judging a session directory | agent_usage.rs, delivery.rs, supervisor-daemon.md | wg-43t | red-first per review case + agent_usage unit tests | fmt + clippy + agent_usage:: + delivery:: |
| wg-44t | Independently probe dot-dot spellings against the session directory guard | delivery.rs, reports/wg-44t.md | wg-44 | probes + mutations | fmt + clippy + delivery:: |
| wg-45 | Follow every existing component while replaying a session directory tail | agent_usage.rs, delivery.rs, supervisor-daemon.md | wg-44t | red-first per review case + agent_usage unit tests | fmt + clippy + agent_usage:: + delivery:: |
| wg-45t | Independently probe dot-dot replays across existing symlinks | delivery.rs, reports/wg-45t.md | wg-45 | probes + mutations | fmt + clippy + delivery:: |
| wg-46 | State the real reason a --wt-- root's own worktrees read unknown | supervisor-daemon.md | wg-45t | wording check against agent_usage.rs | rg pointer check |
| wg-46t | Independently check the --wt-- root wording against the code | reports/wg-46t.md | wg-46 | trace each claim to agent_usage.rs | agent_usage:: |
| wg-47 | Keep fixture or ref-less CI evidence and replayed results from reading verified or latest | bee_verdict.rs, repository.rs, verification.rs, goal-verification.md | wg-46t | red-first per gap (1, 3, 4, 5) | fmt + clippy + bee_verdict + repository:: + verification:: |
| wg-47t | Independently probe fixture CI evidence and replay ordering after wg-47 | verification.rs, bee_verdict_fixtures.rs, reports/wg-47t.md | wg-47 | probes + mutations | fmt + clippy + bee_verdict_fixtures + verification:: |
| wg-48 | Require a ci ref for required CI and close the junk-timestamp and skipped-job holes | bee_verdict.rs, repository.rs, verification.rs, goal-verification.md | wg-47t | red-first per defect D1-D4 | fmt + clippy + bee_verdict + repository:: + verification:: |
| wg-48t | Independently probe the tightened CI ref, timestamp and job rules after wg-48 | verification.rs, bee_verdict_fixtures.rs, reports/wg-48t.md | wg-48 | probes + mutations | fmt + clippy + bee_verdict_fixtures + verification:: |

Cell packets for the current slice:

```json
[
 {
  "id": "wg-14",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Read bee-verdict/1 from the real Bee CLI and re-check it against the stored request",
  "files": [
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance-core/src/lib.rs",
   "crates/waggledance/src/verification.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance-core/src/bee_result.rs",
   "crates/waggledance/src/verification.rs"
  ],
  "action": "The Bee and WD leaders locked protocol v1 r3.1 (beehive SHA 08075e20c). It replaces WD's bee.result/v1 draft. Move the WD reader to it. (1) New module crates/waggledance-core/src/bee_verdict.rs with serde types. Request `bee-verify-request/1`: schema, request_id, event_id, project, goal_id, task_id, profile, expected_revision (nullable), criteria[{criterion_id, text, required, scope[], evidence_kind}], ci{required: bool, checks: [string], default [\"CI\",\"Windows\"]}, budget, depends_on[], issued_at. Verdict `bee-verdict/1`: schema, request_id, event_id, project, goal_id, task_id, profile, expected_revision (top-level echo), revision{kind, sha, matches_expected}, run_state (finished|running|failed|cancelled), verification (verified|unverified|rejected), acceptance{state: pending_human|accepted|declined|not_required, by, at, scope{goal_id, task_id, revision}, confirmation_ref}, criteria[{criterion_id, required, outcome: pass|fail|missing|stale|not_applicable, evidence_ref (string like bee-test-record:<path>#<sha> or ci:<run_id>@<sha> or artifact:<path>@<sha256>), executor: bee-test|ci:github|rerun:isolated-worktree|reviewer|self-reported|human, observed_at, tests{ran, passed, failed, skipped, exit_code}, reason}], remaining[], reasons[], report{done, proof, left, where}, generated_at, bee_version, duplicate (bool, default false), stale (bool, default false). Unknown fields are ignored. A schema whose major is not 1 is a typed UnknownSchema, never a panic; minor versions parse. (2) WD's own check, a pure fn rederive(verdict, stored_request) -> Derived { verification, reasons: Vec<Reason> }. WD never upgrades: its result is the stricter of Bee's verification and its own (rejected > unverified > verified). WD's own rules: the 7 identity fields (project, goal_id, task_id, request_id, event_id, profile, expected_revision) must equal the stored request verbatim, else unverified identity_mismatch; WD ignores revision.matches_expected and compares revision.sha with expected_revision itself (else wrong_revision); ci.required comes only from the stored request; when it is true a verdict whose CI criteria are missing or not passing cannot be verified (ci_missing / ci_cancelled / ci_failed, failure or timed_out is rejected); every required criterion_id in the stored request must appear with outcome pass and a trusted executor (bee-test, ci:github, rerun:isolated-worktree, reviewer), else unverified (evidence_missing, self_reported, untrusted_executor); skipped tests never count as pass; when Bee's verification differs from WD's, add claim_mismatch. Reason codes use the shared list: unknown_schema_version, dangling_evidence, evidence_missing, ci_requirement_lowered, criteria_changed_since_lock, identity_mismatch, self_reported, untrusted_executor, ci_failed, ci_cancelled, ci_missing, open_p1_review, wrong_revision, stale_result, plus WD-only claim_mismatch; Bee's own reasons are carried through unchanged. Acceptance counts as accepted only when acceptance.state is accepted AND confirmation_ref is non-empty AND scope equals the stored request's goal_id, task_id and expected_revision; human plus declined is declined. (3) Storage and ordering: keep run_results, add the verdict schema; a verdict older in generated_at than the stored newest one for the same request is kept with stale=1 and never replaces the newest; a duplicate (request_id, event_id) stores nothing new. (4) Fetch: the WD verification module runs exactly [<project_root>/.bee/bin/bee, verdict, show, --request-id, <id>, --json] (exit 0 found, 1 none) and for a check [<bee>, verdict, check, --request, <file WD wrote from the stored request>, --json] (exit 0 verdict, 2 usage or unknown schema, whose JSON still parses as unverified). No shell. The id is validated as [A-Za-z0-9._:-]{1,128}. Accept an optional bee binary path override (env WAGGLEDANCE_BEE_BIN) for tests. (5) Keep reading old bee.result/v1 rows as legacy, labelled unverified. CLI `waggledance result ingest` and MCP waggledance_result accept both. (6) Update docs/history/wd-goal-verification/protocol-v1.md to the r3.1 field names, verbs, exit codes and the WD re-check rules above; mark the old draft superseded. Unit tests for each rule above using inline JSON. No code comments. Commit with trailer `cell: wg-14`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "WD never upgrades a Bee verdict",
    "identity, revision and CI requirement are checked against the stored request",
    "acceptance needs state, confirmation_ref and an exact scope"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_verdict.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no shell, no argv from a payload",
    "do not read the beehive repo"
   ],
   "open_choices": [],
   "why": "PRD WD-02, locked protocol r3.1",
   "out_of_scope": [
    "copying the beehive fixture bundle (wg-14t)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-14b",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-14"
  ],
  "title": "Store the verify request WD issues and fail closed without one",
  "files": [
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/cli.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/goals.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/repository.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/src/bee_verdict.rs"
  ],
  "action": "wg-14 left a hole: crates/waggledance/src/verification.rs stored_request() synthesizes a request when runs.request is empty and ADOPTS goal_id, task_id, event_id and profile from the verdict, so a verdict for a swapped task passes identity. Nothing in production writes runs.request. Fix both sides. (1) Authoring: add a CLI verb `waggledance result request --run <id> --goal <goal_id> --task <task_id> --event <event_id> --profile <profile> --criterion <id> (repeatable, required>=1) [--expected-revision <sha>] [--ci-required] [--ci-check <name> repeatable, default CI and Windows when --ci-required] [--depends-on <id> repeatable]` and the same fields on the MCP waggledance_result tool (action request). It builds a bee-verify-request/1 (request_id from the run, project from the run, issued_at now), validates ids as [A-Za-z0-9._:-]{1,128}, stores it with set_run_request_body and the expectation (criteria ids, expected_revision), refuses to overwrite a stored body unless it is byte-identical, and prints the request JSON so it can be handed to `bee verdict check --request`. When goals attach (goals.rs attach) and a body exists, goal_id/task_id must match or attach refuses. (2) Fail closed: with no stored body, stored_request never adopts identity from the verdict; rederive caps the result at unverified with reason identity_mismatch (reason text names no stored request). A legacy expectation-only run still reads criteria but can never be verified. (3) The `--check` path writes the request file from the stored body only; no stored body means the check refuses with an error naming `waggledance result request`. Unit tests: swapped task_id, swapped goal_id, swapped event_id, swapped profile each give unverified identity_mismatch against a stored body; no stored body gives unverified even when the verdict is fully passing; request authoring round-trips through Request::from_json; overwrite with a different body refuses. Update protocol-v1.md. No code comments. Commit with trailer `cell: wg-14b`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
  "must_haves": {
   "truths": [
    "a verdict is never verified without a stored request WD authored",
    "every identity field is compared with the stored request, never adopted from the verdict",
    "a stored request is never silently replaced"
   ],
   "artifacts": [
    "crates/waggledance/src/verification.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no shell, no argv from a payload",
    "do not read the beehive repo"
   ],
   "open_choices": [],
   "why": "PRD WD-02: WD re-checks Bee against the request it issued; the task-swap adversarial case must fail",
   "out_of_scope": [
    "copying the beehive fixture bundle (wg-14t)"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-14c",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-14",
   "wg-14b"
  ],
  "title": "Resolve every evidence ref at the revision and accept only a resolved human confirmation",
  "files": [
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance/src/verification.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance/src/verification.rs"
  ],
  "action": "Two holes reproduced on a42bf2c with Bee's real F01 output. (A) evidence_is_wellformed only checks the prefix, so a verdict whose every evidence_ref is `bee-test-record:.bee/does-not-exist.json#<sha>` while Bee says verified is read as verified. (B) acceptance_state returns Accepted for {state accepted, by \"agent\", confirmation_ref \"made-up\", exact scope}, and verification.rs facts() shows it when no WD human row exists. Fix both, fail closed.\n\n(1) In crates/waggledance-core/src/bee_verdict.rs add a trait EvidenceResolver { fn evidence(&self, evidence_ref: &str, revision: Option<&str>) -> Result<(), String>; fn confirmation(&self, confirmation_ref: &str, scope: &<the existing acceptance scope type>) -> Result<(), String>; }. rederive and acceptance_state take `resolver: &dyn EvidenceResolver` as a new last argument; rederive_without_request is unchanged. In criterion_reasons, a pass whose ref is wellformed but whose resolver.evidence returns Err gets DanglingEvidence with the criterion id as subject (the Err text may follow after a colon); a malformed ref keeps today's DanglingEvidence. The revision passed is verdict.revision.sha. When Bee said verified and WD did not, settle already adds claim_mismatch; keep that.\n\n(2) A production resolver ProjectResolver { root: PathBuf, ci: Box<dyn Fn(&str, &str) -> Result<(), String>> } in waggledance-core (the gh spawn closure may live in crates/waggledance/src/verification.rs). Rules: `bee-test-record:<path>#<sha>`: <path> relative, no `..`, no absolute or prefix component, and it must resolve under root (canonicalize both, require starts_with); the file parses as JSON with `head` equal to <sha>, <sha> equal to the revision, `green` true, and every `commands[].exit` equal 0 (no commands is Err). `artifact:<path>@<sha256>`: same path rules; the sha256 hex of the file bytes equals <sha256> (use sha2 if already a dependency, else add it at workspace level). `ci:<run_id>@<sha>`: <run_id> all ASCII digits, <sha> equal to the revision, then the injected ci check; in production it runs exactly [`gh`, `run`, `view`, <run_id>, `--json`, `headSha,status,conclusion`] with current_dir root and no shell, and accepts only headSha == <sha>, status completed, conclusion success; a spawn error, non-zero exit or parse error is Err. Any other prefix is Err.\n\n(3) Acceptance: Accepted only when by == Some(\"human\") AND confirmation_ref is non-empty AND scope equals the stored request's goal_id, task_id and expected_revision exactly AND resolver.confirmation(ref, scope) is Ok. ProjectResolver resolves only `confirmation:<path>@<sha256>`: same path rules and digest check as artifact; the file parses as JSON with state \"accepted\", by \"human\", and goal_id, task_id, revision each equal to the scope; anything else is Err. Declined stays human-only. A WD human row from `waggledance task accept` still wins as today.\n\n(4) verification.rs: build ProjectResolver from project_root_of(engine, run) in ingest_verdict and verdict_acceptance; when the project root cannot be found use a resolver that returns Err for everything. Store the reasons as today.\n\n(5) Unit tests with inline JSON and tempdir files: dangling bee-test-record path gives unverified with dangling_evidence and claim_mismatch; a record whose head is another sha gives unverified; a record with a non-zero exit or green false gives unverified; a `..` path and an absolute path give unverified; artifact digest mismatch gives unverified; a ci ref whose sha differs from the revision gives unverified without calling the ci check; a ci check Err gives unverified. POSITIVE CONTROLS: a real record with the right head, green and exit 0 gives verified with no reasons; a matching artifact gives verified; a ci check returning Ok gives verified. Acceptance: by agent with a resolvable confirmation gives pending; by human with confirmation_ref \"made-up\" gives pending; by human with a confirmation file whose task_id differs gives pending; POSITIVE CONTROL: by human with a matching confirmation file and digest gives accepted. Existing tests pass a resolver; an accept-everything test resolver is allowed only where the test is about something else.\n\n(6) protocol-v1.md: record the resolution rules and the `confirmation:<path>@<sha256>` form as a WD-side rule awaiting Bee agreement.\n\nNo code comments. Commit with trailer `cell: wg-14c`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core -p waggledance --no-fail-fast",
  "must_haves": {
   "truths": [
    "a wellformed ref that does not resolve to a real record at the revision is never verified",
    "accepted needs by human plus a resolved confirmation for the exact scope",
    "a valid record and a valid human confirmation still verify and accept"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_verdict.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no shell, no command text taken from the payload",
    "never read the beehive repo",
    "no change to Pi Durable, spool retry or mail flow"
   ],
   "open_choices": [],
   "why": "PRD WD-02: never accept without proof; run-3a01e7572c1fca3d items A and B",
   "out_of_scope": [
    "Bee-side changes"
   ]
  },
  "tester_rule": false,
  "decisions": []
 },
 {
  "id": "wg-14t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-14",
   "wg-14b",
   "wg-14c"
  ],
  "title": "Run Bee's real fixtures and CLI output through the WD reader",
  "files": [
   "crates/waggledance-core/tests/fixtures/bee-verdict-v1/",
   "crates/waggledance-core/tests/bee_verdict_fixtures.rs",
   "crates/waggledance/tests/bee_verdict_store.rs",
   "docs/history/wd-goal-verification/reports/wg-14t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "action": "Without reading the implementer's reasoning. Bee's bundle is at /tmp/bee-wd-exchange/08075e20c/ (fixtures/, bin/bee, outputs/<ID>.json and <ID>.exit, outputs/RUN.md, MANIFEST.sha256). If it is absent, stop and report BLOCKED naming that path. First run `sha256sum -c MANIFEST.sha256` inside it and record the exit code, the sha256 of MANIFEST.sha256 (expected b58df20a8336e4664e5aa2f8f4c7a4bc8656722cfb7c12e09016296f570cf5f6) and of bin/bee (expected 09451727fae72a9b6f506ec2ae70428f26316b0ff7b1cccc109e582dfb55d2ac).\n\nCopy fixtures/ (with fixtures/store/) and outputs/ (not bin/) into crates/waggledance-core/tests/fixtures/bee-verdict-v1/ and add SOURCE.md naming beehive SHA 08075e20c, the manifest sha256 and `bee 2.135.0`.\n\nWrite crates/waggledance-core/tests/bee_verdict_fixtures.rs: for all 17 samples F01-F15, X1, X2, parse Bee's real stored output with the WD reader and re-derive it against the fixture's request (F10 and F12: the stored request is the .lock.request.json, since that is what WD issued) using the production resolver rooted at a fresh tempdir laid out as RUN.md describes (copy fixtures/store, rename dot-bee to .bee); inject the ci check from fixtures/store/ci/runs-*.json by databaseId. Assert: F01 and F02 verified; F03 unverified wrong_revision; F04 unverified self_reported; F05 rejected ci_failed; F06 unverified evidence_missing; F07 unknown schema, unverified; F10 unverified ci_requirement_lowered; F11 acceptance declined, never accepted; F12 unverified identity_mismatch; F13 unverified dangling_evidence; F14 unverified ci_cancelled; F15 rejected; X1 and X2 never verified and no command text from them is executed.\n\nStore-level in crates/waggledance/tests/bee_verdict_store.rs against a TEMPORARY sqlite DB in a tempdir HOME (never ~/.waggledance/registry.db): F08 ingesting F08.pre.json then F08.json stores exactly one row; F09 ingesting F09.json then the older F09.pre.json, and the reverse order, keeps the newer verdict latest and marks the older stale.\n\nFive adversarial cases A-E, each built by editing a copy of F01's real output, each NOT verified or accepted, each with a positive control beside it that IS verified or accepted: A CI lowered (the verdict drops or un-requires its CI criterion while the stored request says ci required) is not verified; B human declined is declined, never accepted; C task_id swapped in the verdict is unverified identity_mismatch; D every evidence_ref rewritten to `bee-test-record:.bee/does-not-exist.json#<same sha>`, plus a variant pointing at .bee/logs/test-results-other.json (a real file at another sha), with Bee still saying verified, is unverified with dangling_evidence and claim_mismatch; E acceptance {state accepted, by agent, confirmation_ref made-up, exact scope} and {by human, confirmation_ref made-up} are not accepted, and the positive control, a `confirmation:<path>@<sha256>` file with by human and exact scope, is accepted.\n\nThen a live run through Bee's real binary: with WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee, in fresh dirs from mktemp -d set up per RUN.md (env BEEHIVE_CONFIG_DIR=<P>/global), drive all 17 samples (with their pre/lock steps) through the WD fetch path (run_check/ingest_checked, or the `waggledance result` CLI with a temporary HOME) and compare each live Bee output with the stored one on exit, verification, reasons, duplicate, stale and acceptance.\n\nWrite docs/history/wd-goal-verification/reports/wg-14t.md with a table: fixture id, exact command, Bee exit, Bee verification, WD verification, WD reasons, WD acceptance, live matches stored (y/n); plus the WD SHA (git rev-parse HEAD), Bee SHA 08075e20c, and the pass/fail/ignored counts of every cargo command you ran.\n\nRed-check: temporarily bypass the wg-14c resolver call, show test D fails, restore. Skipped or ignored tests never count as passing. No code comments. Commit with trailer `cell: wg-14t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core -p waggledance --no-fail-fast bee_verdict",
  "must_haves": {
   "truths": [
    "every Bee fixture read through the WD reader",
    "four adversarial cases never verified",
    "live CLI output matches the stored output"
   ],
   "artifacts": [
    "crates/waggledance-core/tests/bee_verdict_fixtures.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no production code change except a bug, reported as a deviation",
    "no code comments",
    "never read the beehive repo directly"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself; PRD asks WD to read Bee's real output",
   "out_of_scope": []
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-15",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-14t"
  ],
  "title": "Gate Unix-only test code so the Windows CI job compiles",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance/tests/bee_global_config_cli.rs",
   "crates/waggledance-core/src/bee_upgrade.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/paseo.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   ".github/workflows/ci.yml"
  ],
  "action": "The ci workflow's test-windows job fails to compile (run https://github.com/thanhsmind/waggledance/actions/runs/50290433908): E0433 `cannot find unix in os` at crates/waggledance-core/src/agent_usage.rs:1235 and :1261, crates/waggledance-core/src/bee_verdict.rs:1552, crates/waggledance/tests/bee_global_config_cli.rs:327, and E0599 `Permissions::from_mode` at bee_global_config_cli.rs:328. Each is a test that uses std::os::unix (symlink, PermissionsExt) without a #[cfg(unix)] gate. Put #[cfg(unix)] on each such test fn (or on the smallest enclosing item) so it compiles out on Windows; keep its Linux behaviour byte-identical. Then check every other std::os::unix / PermissionsExt / from_mode use in the listed files (bee_upgrade.rs ~605/661/760/1223, mcp.rs ~7313, agent_cli.rs ~1043, paseo.rs ~2389) and gate it the same way only if no enclosing item already carries #[cfg(unix)]; also gate any import or helper that becomes unused on Windows. No change to non-test code. Windows cannot be compiled locally here (no MinGW C compiler for ring/libsqlite3-sys), so the Linux suite plus the CI Windows job is the proof; list in your report every location you gated and every one you left because it was already gated.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core -p waggledance --no-fail-fast",
  "must_haves": {
   "truths": [
    "every std::os::unix use in test code of the listed files sits under cfg(unix)",
    "Linux test count and results unchanged"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_verdict.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to non-test code",
    "no change to Pi Durable, spool retry or mail flow",
    "never write ~/.waggledance/registry.db"
   ],
   "open_choices": [],
   "why": "PRD WD-06: CI must run green at the pushed SHA; Windows job never compiled",
   "out_of_scope": [
    "fixing Windows runtime failures beyond compilation",
    "release.yml"
   ]
  },
  "tester_rule": false,
  "decisions": []
 },
 {
  "id": "wg-15t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-15"
  ],
  "title": "Check every Unix-only test use is gated and the Linux suite is unchanged",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-15t.md"
  ],
  "read_first": [
   ".github/workflows/ci.yml"
  ],
  "affects_specs": [],
  "affects_skills": [],
  "action": "Without reading the implementer's reasoning. For every use of std::os::unix, PermissionsExt, OpenOptionsExt, CommandExt, symlink or Permissions::from_mode under crates/, find the nearest enclosing item and record whether it carries #[cfg(unix)] (or sits in a cfg(unix) module); any use that would compile on Windows without such a gate is a failure. Also confirm wg-15's diff touches only test code (items under #[cfg(test)] modules or files under tests/). Run the workspace clippy and test commands and compare pass/fail/ignored with the baseline at 54700de: 1651 passed, 0 failed, 4 ignored. Write docs/history/wd-goal-verification/reports/wg-15t.md with the table of locations, the gate found, and the counts. Windows cannot be compiled locally (no MinGW C compiler); say so; the ci test-windows job is the final proof and is the leader's to run.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy --workspace --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --workspace --no-fail-fast",
  "must_haves": {
   "truths": [
    "no ungated Unix-only use remains in crates/",
    "Linux suite counts equal the 54700de baseline"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-15t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no production code change",
    "no code comments",
    "never write ~/.waggledance/registry.db"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": [
    "Windows runtime failures"
   ]
  },
  "tester_rule": true,
  "decisions": [],
  "full_suite_reason": "the cfg gates span both crates and many test modules; the only Linux proof that no test was dropped is the whole-suite count against the 54700de baseline"
 },
 {
  "id": "wg-16",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-15"
  ],
  "title": "Accept only on a trusted human decision and never verify a request with no required proof",
  "files": [
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/tests/bee_verdict_fixtures.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/protocol-v1.md",
   "docs/knowledge/areas/goal-verification.md"
  ],
  "action": "Two fail-open paths remain in the WD reader at 22e856b. (1) acceptance_state (crates/waggledance-core/src/bee_verdict.rs, fn acceptance_state) returns Accepted when the verdict says accepted, by=human, scope equals the stored request, and confirmation_ref resolves to a file under the project root whose sha256 and JSON match. Any agent in that project can write such a file, so a hash proves content and scope only, never that a human with authority decided. Reproduced: cargo test -p waggledance-core --test bee_verdict_fixtures adversarial_ passes with case E's control reading Accepted on a file the test wrote itself. Fix: add a public trait HumanDecisions in bee_verdict.rs with one method returning the trusted human decision (accepted or declined, or none) for an AcceptanceScope, plus a public NoTrustedSource that always returns none. acceptance_state takes a &dyn HumanDecisions as a new last argument. Accepted is returned only when all of today's conditions hold AND the trusted source returns accepted for exactly that scope; any other combination with a verdict state of accepted returns Pending. Declined by human stays Declined; a trusted source returning declined for the exact scope also gives Declined even when the verdict says accepted. not_required keeps its current mapping. In crates/waggledance/src/verification.rs pass NoTrustedSource at both call sites (ingest_verdict and verdict_acceptance), so in production no verdict or confirmation file can make a run accepted; the existing local run_acceptance human row path in facts() and accept() stays unchanged. (2) rederive returns Verified when the stored request has no required criterion and ci.required is false, because no reason is pushed. Fix: in rederive, when request.criteria has no required entry and request.ci.required is false, push Reason::wd(ReasonCode::EvidenceMissing, Some(\"no required criterion\")). No new reason code. Tests, unit in bee_verdict.rs and the adversarial file: a self-written confirmation file with correct path, hash, scope and by=human under NoTrustedSource reads Pending (this must be red before the fix); positive control with a test HumanDecisions that returns accepted for the exact scope reads Accepted; the same trusted source with a wrong-scope verdict, a made-up confirmation ref, or by=agent reads Pending; trusted declined reads Declined; a request whose only criterion is required=false (and one with criteria all optional) with a verdict claiming verified reads Unverified with evidence_missing, while the control with one required passing criterion still reads Verified. Update existing tests that expected Accepted from a file alone (bee_verdict.rs unit tests near accepted_needs_a_human_and_a_confirmation_that_resolves_for_this_scope, verification.rs tests near acceptance_in_the_verdict_counts_only_with_a_reference_and_the_exact_scope, bee_verdict_fixtures.rs cases B and E) so they assert Pending without a trusted source and Accepted only with the test source. Update protocol-v1.md's acceptance paragraph to state: a confirmation file is a scope record, accepted needs a trusted human decision source independent of the payload and of project files; with none configured WD reads pending; a request with no required criterion and no required CI never reads verified. Never write ~/.waggledance/registry.db; never record a real UAT.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core -p waggledance --no-fail-fast bee_verdict verification",
  "must_haves": {
   "truths": [
    "a self-made confirmation file with correct path, hash, scope and by=human is never accepted without a trusted human decision",
    "accepted needs a trusted source match for the exact scope",
    "a request with no required criterion and no required CI never reads verified",
    "production passes NoTrustedSource"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_verdict.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to the local run_acceptance row path or to waggledance task accept",
    "no change to Pi Durable, spool retry or mail flow",
    "never write ~/.waggledance/registry.db",
    "never record a real UAT"
   ],
   "open_choices": [],
   "why": "PRD WD-02 owner review 2026-12-18: hash proves content, not a human decision; missing trusted source keeps pending",
   "out_of_scope": [
    "choosing a production trusted source (owner gate)",
    "changing who may call waggledance task accept (locked D3, owner gate)",
    "Bee's writer verb p-a97490c7"
   ]
  },
  "tester_rule": false,
  "decisions": []
 },
 {
  "id": "wg-16t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-16"
  ],
  "title": "Independently test trusted human acceptance and the no-required-proof case through the real Bee CLI",
  "files": [
   "crates/waggledance/tests/bee_acceptance_trust.rs",
   "docs/history/wd-goal-verification/reports/wg-16t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md",
   "docs/history/wd-goal-verification/reports/wg-14t.md",
   "crates/waggledance/tests/bee_verdict_store.rs"
  ],
  "affects_specs": [],
  "affects_skills": [],
  "action": "Without reading the implementer's reasoning. In a new integration test file that runs the real waggledance binary with HOME set to a tempdir (the pattern in crates/waggledance/tests/bee_verdict_store.rs; the DB is <tmp>/.waggledance/registry.db, never ~/.waggledance/registry.db), act as a worker inside the sandbox project: write .bee/confirmations/t-1@<40-hex sha>.json with compact JSON {state accepted, by human, goal_id, task_id, revision} matching the stored request exactly, put that confirmation:<path>@<sha256> on a verdict with acceptance accepted by human and exact scope, ingest it with `waggledance result ingest --file`, and assert `waggledance result show` reads acceptance pending (negative). Also run these negatives the same way: declined by human reads declined; wrong scope reads pending; a fake ref (missing file, wrong digest) reads pending; by agent reads pending; a request with no required criterion ingested with a verdict claiming verified reads unverified with evidence_missing. Positive controls at the library level (crates/waggledance-core public API): a test HumanDecisions source that returns accepted for the exact scope makes acceptance_state Accepted; returning declined makes Declined; and a request with one required passing criterion still reads Verified. Then cross-check the real Bee CLI to WD at the final SHA: with WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee run the existing ignored live test (cargo test -p waggledance --test bee_verdict_store -- --ignored) and the 17-sample fixtures test (cargo test -p waggledance-core --test bee_verdict_fixtures), record pass/fail per sample. Run the new negative self-made-file test against the parent commit of wg-16 too (git worktree or stash-free checkout of that commit in a temp dir under .bee/tmp) and record that it fails there (red check). Write docs/history/wd-goal-verification/reports/wg-16t.md with every command, its exit code, each case's expected and actual result (negative and positive), the WD SHA and the Bee bundle version. Do not record a real UAT.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test bee_acceptance_trust --no-fail-fast",
  "must_haves": {
   "truths": [
    "a worker-made confirmation file never reads accepted through the real binary",
    "positive controls with a simulated trusted source read accepted and declined",
    "no required criterion reads unverified",
    "red check against wg-16's parent recorded"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-16t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no production code change",
    "no code comments",
    "never write ~/.waggledance/registry.db",
    "never record a real UAT"
   ],
   "open_choices": [],
   "why": "a code cell never certifies itself",
   "out_of_scope": [
    "Windows runtime",
    "release.yml"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-17",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-16t"
  ],
  "title": "Make the Unix-only test fixtures run on the Windows CI job and run every test binary there",
  "files": [
   "crates/waggledance/src/agent_cli.rs",
   "crates/waggledance/src/board.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/reply.rs",
   "crates/waggledance/src/setup.rs",
   "crates/waggledance/src/wake.rs",
   ".github/workflows/ci.yml"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/plan.md"
  ],
  "action": "PRD WD-06 asks for a green CI at the pushed SHA. ci run https://github.com/thanhsmind/waggledance/actions/runs/50294760979 at 95d54a5: job test-windows ran only the first test binary (unittests src/main.rs of waggledance: 880 passed, 11 failed, 3 ignored) and stopped, so no other binary ran on Windows. The 11 failures, with the exact panic text: (1) agent_cli::tests::one_project_state_lists_worktree_rows_and_the_rollup_counts_them (agent_cli.rs:1235 git_in) and board::tests::{a_live_working_run_for_the_feature_makes_the_worktree_in_flight, an_elapsed_budget_stops_the_probe_and_flags_truncation, the_supervisor_board_lists_unpromoted_worktrees_with_a_dispatch_answer} (board.rs:897 sh, via repo_with_unpromoted_branch): std::fs::canonicalize on Windows returns a verbatim path \\\\?\\C:\\...; `git worktree add` with it fails `fatal: could not create leading directories of '//?/C:/...': Invalid argument`. (2) mcp::tests::panes_keep_what_the_project_owns_and_publish_no_name_or_title (mcp.rs:3491, left Null right \"Blocked\"): the fixture formats `cwd = inside.display()` raw into a JSON string literal, so a Windows path with backslashes makes the session file invalid JSON. (3) reply::tests::{command_runner_delivers_stdin_and_refuses_relative_argv0 (`route command /bin/sh must be an absolute path`), dot_a_and_dot_b_fixture_commands_receive_only_their_own_events (left (3,0,0,0) right (0,3,0,0)), timeout_counts_as_a_failure_and_kills_the_command}: the fixture argv0 `/bin/sh` is not an absolute path on Windows. (4) wake::tests::wake_cli_run_awaits_a_child_inside_the_running_runtime: `/bin/echo` and `/bin/sh` do not exist on Windows (os error 3). (5) setup::tests::openclaw_workspace_follows_the_configured_agent_id (left \"C:/srv/main\" right \"/srv/main\"): the fixture's absolute workspace `/srv/main` is not absolute on Windows. Fix each in test code only: (1) strip the verbatim prefix from the canonicalized temp path in those test helpers (a test-only helper; on non-Windows it returns the path unchanged); (2) build the session JSON so the cwd is JSON-escaped (serde_json); (3)(4) a test-only helper giving an absolute shell path: on unix exactly \"/bin/sh\" (and keep /bin/echo on unix), on Windows the absolute path of sh.exe found on PATH (Git for Windows on the runner), with echo done through that shell on Windows only; (5) use an absolute path native to the platform in the fixture JSON (serialized with serde_json) and assert against that same path. Every assertion stays, with the same expected values on Linux; Linux behaviour of every test stays identical. Then in .github/workflows/ci.yml change only the test-windows Test step to `cargo test --workspace --no-fail-fast` so every test binary runs and reports. If a fixture fix exposes product code (non-test) that mishandles a Windows path, stop and return [BLOCKED] naming the product function: product behaviour outside the PRD is the owner's gate. Not in scope: doctor::agent_instruction_tests::snippet_strips_preamble (product reads include_str! with \"\\n---\\n\" on a CRLF checkout; owner gate) and the delivery mode flake. Windows cannot be compiled locally; the Linux suite plus the CI Windows job is the proof, run by the leader after push.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy --workspace --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --bin waggledance --no-fail-fast",
  "must_haves": {
   "truths": [
    "each of the 11 fixtures uses a path or program valid on Windows",
    "every assertion and expected value is unchanged on Linux",
    "the test-windows job runs every test binary with --no-fail-fast",
    "no non-test code changes"
   ],
   "artifacts": [
    ".github/workflows/ci.yml"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no cfg that removes a test on Windows, no removed or weakened assertion, no skipped job",
    "no change to doctor.rs, delivery.rs or any non-test code",
    "no change to the Linux test job",
    "no change to Pi Durable, spool retry or mail flow",
    "never write ~/.waggledance/registry.db"
   ],
   "open_choices": [],
   "why": "PRD WD-06: CI green at the pushed SHA; owner 2026-12-18: fix harness and PRD regressions only, never skip or take Linux only",
   "out_of_scope": [
    "doctor CRLF snippet (product, owner gate)",
    "delivery mode flake",
    "release.yml macOS runner (owner gate)"
   ]
  },
  "tester_rule": true,
  "decisions": [],
  "full_suite_reason": "test fixtures in six modules of the waggledance binary change; the whole unit-test binary is the related scope"
 },
 {
  "id": "wg-17t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-17"
  ],
  "title": "Check the Windows fixture fixes keep every assertion and the Linux suite unchanged",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-17t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/plan.md"
  ],
  "action": "Without reading the implementer's reasoning. For each of the 11 tests wg-17 touched (agent_cli one_project_state_lists_worktree_rows_and_the_rollup_counts_them; board a_live_working_run_for_the_feature_makes_the_worktree_in_flight, an_elapsed_budget_stops_the_probe_and_flags_truncation, the_supervisor_board_lists_unpromoted_worktrees_with_a_dispatch_answer; mcp panes_keep_what_the_project_owns_and_publish_no_name_or_title; reply command_runner_delivers_stdin_and_refuses_relative_argv0, dot_a_and_dot_b_fixture_commands_receive_only_their_own_events, timeout_counts_as_a_failure_and_kills_the_command; setup openclaw_workspace_follows_the_configured_agent_id; wake wake_cli_run_awaits_a_child_inside_the_running_runtime) compare its body at wg-17's parent and at wg-17: list every assert line before and after; any removed or weakened assertion, any #[ignore], any cfg that removes a test on Windows is a failure. Confirm wg-17's diff touches only #[cfg(test)] items and the test-windows Test step of .github/workflows/ci.yml (now with --no-fail-fast), and that the Linux test job is unchanged. Run workspace clippy and `cargo test --workspace --no-fail-fast` at wg-17 and at its parent (a detached worktree under .bee/tmp, removed after) and compare passed/failed/ignored per binary; they must be equal. Windows cannot be compiled locally; say so; the CI test-windows job at the pushed SHA is the leader's to run. Write docs/history/wd-goal-verification/reports/wg-17t.md with the per-test assert table and the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy --workspace --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --workspace --no-fail-fast",
  "must_haves": {
   "truths": [
    "every assertion in the 11 tests is kept",
    "Linux suite counts equal at wg-17 and its parent",
    "only test code and the test-windows step changed"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-17t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to code; report only",
    "never write ~/.waggledance/registry.db"
   ],
   "open_choices": [],
   "why": "owner 2026-12-18: keep coverage and assertions, independent check, full suite",
   "out_of_scope": [
    "running Windows locally",
    "doctor CRLF snippet",
    "delivery mode flake"
   ]
  },
  "tester_rule": true,
  "decisions": [],
  "full_suite_reason": "the cell's proof is equal per-binary Linux counts across the workspace at wg-17 and its parent"
 },
 {
  "id": "wg-14r",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-16t"
  ],
  "title": "Independently re-confirm the two production fixes wg-14t made, F01-F09 on a temp DB, A-E and the real Bee CLI",
  "files": [
   "crates/waggledance/tests/bee_wg14_recheck.rs",
   "docs/history/wd-goal-verification/reports/wg-14r.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance/tests/bee_verdict_store.rs"
  ],
  "action": "wg-14t was a tester cell but changed production code (commit 78ea0fa on main, replayed as 5d136b4 on origin/feat/wd-goal-verification): (1) crates/waggledance-core/src/bee_verdict.rs: the eight top-level string fields of Verdict read null as empty, so Bee's exit-2 output (sample F07, project/goal/task/profile null) parses and reads unverified with identity_mismatch instead of being refused as Malformed; (2) repository.rs, engine.rs, verification.rs: insert_verdict_result takes Bee's own stale flag and stores the row stale when Bee says so or when it is older, so for F09 (two verdicts with the same generated_at) a late evt-old after evt-new stays stale and evt-new stays the latest. Without reading wg-14t's reasoning, re-confirm both from the protocol: write crates/waggledance/tests/bee_wg14_recheck.rs that drives the real waggledance binary (CARGO_BIN_EXE_waggledance) with HOME set to a tempdir (assert the DB sits under it; never open ~/.waggledance/registry.db) over the bundle /tmp/bee-wd-exchange/08075e20c (fixtures/store, dot-bee renamed to .bee): F01 to F09 ingested through `waggledance result ingest --file` into that temp DB with `result show` for each, expected values from the protocol and the bundle's expected outputs; F07 ingests and reads unverified with identity_mismatch; F09 in both orders keeps evt-new latest and evt-old stale. Red check: in a detached worktree of the current HEAD under .bee/tmp, revert only fix (1) and run the F07 test, then revert only fix (2) and run the F09 test; each must fail for the stated reason; record exit codes and panic text; remove the worktree. Also rerun at the current HEAD: `cargo test -p waggledance-core --test bee_verdict_fixtures` (A-E adversarial and F cases) and `WAGGLEDANCE_BEE_BIN=/tmp/bee-wd-exchange/08075e20c/bin/bee cargo test -p waggledance --test bee_verdict_store -- --ignored` (live Bee 2.135.0; check `sha256sum -c MANIFEST.sha256` first). Write docs/history/wd-goal-verification/reports/wg-14r.md: SHA under test, the commit each fix landed in on main and feat, per-sample table, red/green exit codes, every command. Ignored tests never count as passing. No real UAT.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test bee_wg14_recheck --no-fail-fast",
  "must_haves": {
   "truths": [
    "F07 null identity parses and reads unverified identity_mismatch through the binary",
    "F09 keeps evt-new latest and evt-old stale in both orders on a temp DB",
    "each fix reverted alone turns its test red",
    "A-E and live Bee 2.135.0 rerun at the current SHA"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-14r.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no production code change",
    "never write ~/.waggledance/registry.db",
    "never record a real UAT"
   ],
   "open_choices": [],
   "why": "owner 2026-12-18: re-confirm independently the two production changes a tester wrote",
   "out_of_scope": [
    "changing the fixes",
    "choosing a trusted human-decision source"
   ]
  },
  "tester_rule": true,
  "decisions": []
 },
 {
  "id": "wg-18",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-14r"
  ],
  "title": "Read the wg-14r recheck bundle from the vendored fixtures instead of /tmp",
  "files": [
   "crates/waggledance/tests/bee_wg14_recheck.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/plan.md",
   "crates/waggledance/tests/bee_verdict_store.rs"
  ],
  "action": "ci run https://github.com/thanhsmind/waggledance/actions/runs/50301588704 at 7be9c93: the Linux test job fails only in crates/waggledance/tests/bee_wg14_recheck.rs, all 10 tests, panic at bee_wg14_recheck.rs:16 `bundle file missing: /tmp/bee-wd-exchange/08075e20c/outputs/F01.exit`. The test hard-codes `const BUNDLE: &str = \"/tmp/bee-wd-exchange/08075e20c\"` (line 10), a local-only directory. The repo already vendors the same bundle at crates/waggledance-core/tests/fixtures/bee-verdict-v1 (diff -rq against /tmp/bee-wd-exchange/08075e20c shows identical fixtures/ and outputs/; only bin/ and MANIFEST.sha256 differ, and this test reads neither). crates/waggledance/tests/bee_verdict_store.rs:14-16 already resolves it as Path::new(env!(\"CARGO_MANIFEST_DIR\")).join(\"../waggledance-core/tests/fixtures/bee-verdict-v1\"). Change bee_wg14_recheck.rs to resolve its bundle the same way, and nothing else: keep every test, every assertion, the exists() assert in bundle(), and the temp-DB guards; no #[ignore], no cfg gate. Prove it by running the test with /tmp/bee-wd-exchange hidden: `env -u WAGGLEDANCE_BEE_BIN cargo test -p waggledance --test bee_wg14_recheck` after temporarily renaming /tmp/bee-wd-exchange to /tmp/bee-wd-exchange.off and restoring it afterwards (restore even on failure); paste the 10 passed line. Then run clippy for the workspace.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --tests -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test bee_wg14_recheck",
  "must_haves": {
   "truths": [
    "bee_wg14_recheck passes 10/0 with /tmp/bee-wd-exchange absent",
    "no assertion removed and no test ignored or gated"
   ],
   "artifacts": [
    "crates/waggledance/tests/bee_wg14_recheck.rs"
   ],
   "why": "PRD WD-06 needs a green CI; the Linux job is red only because this test reads a local-only /tmp bundle",
   "out_of_scope": [
    "any other test file",
    "production code",
    "the Windows home-dir seam"
   ]
  }
 },
 {
  "id": "wg-18t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-18"
  ],
  "title": "Check the recheck test runs from a clean checkout and keeps every assertion",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-18t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/plan.md"
  ],
  "action": "Without reading the implementer's reasoning. Diff wg-18's commit against its parent: it must touch only crates/waggledance/tests/bee_wg14_recheck.rs; list every assert/assert_eq/assert_ne/panic line before and after and fail on any removed or weakened one, any #[ignore] or any cfg gate. Prove the test no longer depends on /tmp: git archive the wg-18 commit into a fresh directory under .bee/tmp (removed after), and run `cargo test -p waggledance --test bee_wg14_recheck` there; for the run rename /tmp/bee-wd-exchange to /tmp/bee-wd-exchange.off and restore it after, even on failure. Record passed/failed/ignored. Then make one fix red on purpose to show the test still bites: in that export only, change one expected value the test reads (e.g. edit outputs/F01.exit in the exported vendored bundle) and show the matching test fails, then discard the export. Write docs/history/wd-goal-verification/reports/wg-18t.md with the assert table, the counts and the red check.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test bee_wg14_recheck",
  "must_haves": {
   "truths": [
    "the test passes from a git archive export with /tmp/bee-wd-exchange absent",
    "a corrupted vendored file turns the matching test red"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-18t.md"
   ],
   "why": "a fix to a verification test must be shown to still bite and to keep its assertions, by someone who did not write it",
   "out_of_scope": [
    "changing any code"
   ]
  }
 },
 {
  "id": "wg-19",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-14r"
  ],
  "title": "Make the remaining Unix-only test fixtures valid on Windows",
  "files": [
   ".gitattributes",
   "crates/waggledance-core/tests/bee_verdict_fixtures.rs",
   "crates/waggledance-core/src/bee.rs",
   "crates/waggledance-core/src/worktree_ledger.rs",
   "crates/waggledance/tests/worktree_ledger_surfaces.rs",
   "crates/waggledance/tests/bee_global_config_cli.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/plan.md"
  ],
  "action": "ci run https://github.com/thanhsmind/waggledance/actions/runs/50301588704 job test-windows at 7be9c93. Fix ONLY test code and checkout attributes for these failures, each traced to a fixture that assumes Unix. Never change production code (only items under #[cfg(test)] / mod tests in src files), never remove or weaken an assertion, no #[ignore], no cfg gate that drops a test on Windows. (A) crates/waggledance-core/tests/bee_verdict_fixtures.rs:345 bee_verdict_f01_and_f02_are_verified: F02 reads Unverified, DanglingEvidence `audit/report.md digest is a02e550e..., not 80299d38...`. Cause, checked: the Windows checkout converts crates/waggledance-core/tests/fixtures/bee-verdict-v1/fixtures/store/audit/report.md to CRLF; sha256 of that file with LF is 80299d38..., with CRLF a02e550e.... Fix with a .gitattributes line outside the `# BEE:START`..`# BEE:END` block marking crates/waggledance-core/tests/fixtures/** as -text (byte-exact fixtures); do not touch the BEE block. (B) bee_verdict_fixtures.rs:241 (request_value) in bee_verdict_x1_and_x2_are_never_verified_and_run_no_payload_command and bee_verdict_every_sample_parses_through_the_wd_reader: serde_json Error(\"invalid escape\", line 13, column 25): a raw Windows path is spliced into a JSON string by .replace(MARKER, ...). Splice the JSON-escaped form instead (e.g. serde_json::to_string of the path string without its surrounding quotes), so Unix behavior is byte-identical. (C) crates/waggledance-core/src/bee.rs:11689 tests::state_json_waiting_on_subject_is_scrubbed_of_absolute_paths: unwrap on None because the test writes state.json with a raw Windows path inside a JSON string literal (format! of r#\"...{file}...\"#), so the state does not parse; escape the path the same way; keep the scrub assertions. (D) crates/waggledance-core/src/worktree_ledger.rs:315 (4 tests: a_real_git_fleet_yields_each_of_the_four_verdicts, a_worktree_whose_directory_is_gone_is_skipped, only_a_lost_newest_run_is_named_in_the_reason, the_main_checkout_never_appears_in_the_ledger) and crates/waggledance/tests/worktree_ledger_surfaces.rs:28 (4 tests: one_project_ask_state_carries_a_worktree_row_per_linked_worktree, the_rollup_counts_unfinished_worktrees_and_promoted_residue_only_as_prunable, the_supervisor_board_lists_unpromoted_and_orphaned_worktrees_with_a_dispatch_answer, a_leader_board_carries_no_worktree_list): `git worktree add ... \\\\?\\C:\\...` fails `could not create leading directories of '//?/C:/...'`: the fixture hands git a verbatim canonical path. wg-17 fixed the same pattern in crates/waggledance/src/board.rs with a test helper plain_canonical that strips the `\\\\?\\` prefix on Windows only (see `git show b1bced3 -- crates/waggledance/src/board.rs`); apply the same approach in these two fixtures. (E) crates/waggledance/tests/bee_global_config_cli.rs:77 path_honours_beehive_dir_then_xdg_then_home_with_empty_as_unset: output `...\\xdg\\beehive\\config.json (does not exist)` does not start with expected `...\\xdg\\beehive/config.json`: the test builds expected paths with join(\"beehive/config.json\") and join(\".config/beehive/config.json\") (lines 98-105); build them from separate components. If after that the HOME branch (line 103/105) still cannot pass on Windows because production resolves home without the HOME env var, do NOT change production: stop, leave that assertion as is, and report the exact line and cause in your result. Linux proof: workspace clippy -D warnings and the listed tests green: cargo test -p waggledance-core --test bee_verdict_fixtures; cargo test -p waggledance-core --lib bee::tests::state_json_waiting_on_subject_is_scrubbed_of_absolute_paths worktree_ledger::tests; cargo test -p waggledance --test worktree_ledger_surfaces --test bee_global_config_cli. Windows cannot be compiled locally; say so; the CI job is the leader's to run. Known limit, do not fix: on Windows dirs::home_dir ignores HOME and USERPROFILE (dirs 5.0.1 win.rs:5 uses SHGetKnownFolderPath), so any test that runs the waggledance binary with .env(\"HOME\", ...) (worktree_ledger_surfaces.rs:53, bee_global_config_cli.rs:30) may still fail there for that reason after your fix; that is a production data-dir seam outside this cell, owner gate. Name in your result which of your targeted tests depend on it.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --tests -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --test bee_verdict_fixtures && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --lib worktree_ledger::tests && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --lib bee::tests::state_json_waiting_on && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test worktree_ledger_surfaces --test bee_global_config_cli",
  "must_haves": {
   "truths": [
    "only test code and .gitattributes change",
    "every listed test passes on Linux with no assertion removed, no #[ignore], no cfg gate"
   ],
   "artifacts": [
    ".gitattributes",
    "crates/waggledance-core/tests/bee_verdict_fixtures.rs"
   ],
   "why": "PRD WD-06 needs every Windows binary to run; these 15 failures come from fixtures that assume Unix, not from product behaviour",
   "out_of_scope": [
    "production code",
    "the data-dir HOME seam (owner gate)",
    "reply timeout kill (owner gate)",
    "e2e_daemon (owner gate)",
    "doctor CRLF snippet (owner gate)",
    "ci.yml"
   ]
  }
 },
 {
  "id": "wg-19t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-19"
  ],
  "title": "Check the Windows fixture fixes keep every assertion and change no production code",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-19t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/plan.md"
  ],
  "action": "Without reading the implementer's reasoning. For wg-19's commit against its parent: (1) confirm every hunk in crates/waggledance-core/src/bee.rs and crates/waggledance-core/src/worktree_ledger.rs lies inside #[cfg(test)] / mod tests, and the .gitattributes change is outside the BEE:START..BEE:END block; (2) for each of the 15 tests wg-19 targets (bee_verdict_fixtures: bee_verdict_f01_and_f02_are_verified, bee_verdict_x1_and_x2_are_never_verified_and_run_no_payload_command, bee_verdict_every_sample_parses_through_the_wd_reader; bee::tests::state_json_waiting_on_subject_is_scrubbed_of_absolute_paths; worktree_ledger::tests: the four git-fleet tests; worktree_ledger_surfaces: the four tests; bee_global_config_cli: path_honours_beehive_dir_then_xdg_then_home_with_empty_as_unset) list every assert line before and after; any removed or weakened assertion, #[ignore] or cfg that drops a test on Windows is a failure; (3) show the JSON-escape change leaves Unix behavior unchanged by the existing tests passing unchanged; (4) show `git check-attr text crates/waggledance-core/tests/fixtures/bee-verdict-v1/fixtures/store/audit/report.md` reports unset; (5) run workspace clippy and `cargo test --workspace --no-fail-fast` at wg-19 and at its parent in a detached worktree under .bee/tmp (removed after) and compare passed/failed/ignored per binary: they must be equal. Windows cannot be compiled locally; say so. Write docs/history/wd-goal-verification/reports/wg-19t.md with the hunk check, the assert table and the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy --workspace --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --workspace --no-fail-fast",
  "must_haves": {
   "truths": [
    "no production hunk",
    "no assertion removed",
    "Linux per-binary counts equal at wg-19 and its parent"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-19t.md"
   ],
   "why": "test-only fixes must be shown to keep every assertion and leave Linux counts unchanged, by someone who did not write them",
   "out_of_scope": [
    "changing any code"
   ]
  },
  "full_suite_reason": "the tester compares per-binary passed/failed/ignored counts at wg-19 and its parent, which needs every binary"
 },
 {
  "id": "wg-20",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-18"
  ],
  "title": "Read a not_required acceptance claim as pending on ingest, the same as show",
  "files": [
   "crates/waggledance-core/src/bee_verdict.rs",
   "docs/knowledge/areas/goal-verification.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/protocol-v1.md",
   "docs/history/wd-goal-verification/reports/wg-14r.md"
  ],
  "action": "Reproduced at ea9d33f through the real binary on a temp DB (cargo test -p waggledance --test bee_wg14_recheck -- wg14r_f02 wg14r_f07 --nocapture): `waggledance result ingest` prints acceptance not_required for F02 (verified) and F07 (unverified, reasons identity_mismatch, wrong_revision, evidence_missing, unknown_schema_version), while `waggledance result show` prints pending for the same stored row. Cause: bee_verdict.rs fn acceptance_state maps AcceptanceKind::NotRequired to AcceptanceState::NotRequired; verification.rs ingest_verdict prints that value, while verification.rs facts() (used by show, decorate, runs) maps everything except Accepted/Declined to pending. The locked contract decides it: CONTEXT D3 says acceptance is pending|accepted|declined, actor human only; protocol-v1.md section 5 says accepted and declined count only under their rules and 'Anything else reads pending'. Fix in bee_verdict.rs only: acceptance_state returns Pending for a verdict acceptance state not_required (any by), and remove the AcceptanceState::NotRequired variant and its as_str arm so the value cannot be produced again. Update the one unit test in bee_verdict.rs (human_declined_is_declined_and_other_states_stay_pending) so the not_required case asserts Pending; that assertion encoded the bug, name it in the cap. Do not touch verification.rs, the trust rule, NoTrustedSource, the declined rules, the confirmation rules or verification derivation. Add one sentence to docs/knowledge/areas/goal-verification.md: a Bee acceptance state not_required reads pending on every surface (ingest, show, runs), per CONTEXT D3 and protocol section 5. Run the verify and paste the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --lib bee_verdict && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --test bee_verdict_fixtures && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --lib verification && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test bee_wg14_recheck --test bee_acceptance_trust --test bee_verdict_store",
  "must_haves": {
   "truths": [
    "result ingest and result show give the same acceptance for every Bee sample",
    "a not_required acceptance claim reads pending and never accepted or not_required",
    "verification, declined by human, the trusted-source rule and the anti-forgery cases are unchanged"
   ],
   "artifacts": [
    "crates/waggledance-core/src/bee_verdict.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no cfg gate",
    "no change outside the listed files"
   ],
   "why": "WD-02 keeps verification and acceptance apart; one stored row must not read two acceptance values on two surfaces",
   "out_of_scope": [
    "verification.rs",
    "the Windows HOME seam",
    "release or CI files"
   ]
  }
 },
 {
  "id": "wg-20t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-20"
  ],
  "title": "Prove ingest and show agree on acceptance before and after a re-read and a restart",
  "files": [
   "crates/waggledance/tests/bee_acceptance_parity.rs",
   "docs/history/wd-goal-verification/reports/wg-20t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/protocol-v1.md",
   "crates/waggledance/tests/bee_wg14_recheck.rs"
  ],
  "action": "Without reading the implementer's reasoning. Write crates/waggledance/tests/bee_acceptance_parity.rs, driving the real waggledance binary (env!(\"CARGO_BIN_EXE_waggledance\")) on a temp HOME and temp DB, with the same guards as bee_wg14_recheck.rs (assert the DB is under the temp HOME and is not the real ~/.waggledance/registry.db), the vendored bundle crates/waggledance-core/tests/fixtures/bee-verdict-v1 resolved from CARGO_MANIFEST_DIR, and a stored request seeded the way bee_wg14_recheck.rs seeds it. Cases: (1) F02: ingest prints verification verified and acceptance pending; show prints the same; (2) F07: verification unverified, reasons include identity_mismatch and Bee's unknown_schema_version, acceptance pending on ingest and show, no field from the unreadable identity adopted (project/goal/task in show equal the stored request or absent, never F07's nulls), never verified, never accepted; (3) every other sample output in the bundle whose ingest succeeds: ingest acceptance equals show acceptance and is never not_required; (4) declined: a copy of a sample with acceptance {state declined, by human, scope = stored request} reads declined on ingest and show; (5) forgery: acceptance {state not_required or accepted, by human, correct scope, a confirmation file written by the test} reads pending on both. For each case read show twice (re-read) and again after a restart: a fresh waggledance process after the previous one exited, and also MCP stdio (`waggledance mcp`, tools/call waggledance_result action show) from a new process; all reads must agree. Prove the test bites: run it at wg-20's parent commit (git worktree under .bee/tmp, removed after) and paste the failing lines (ingest not_required vs show pending), then green at wg-20. Also run bee_acceptance_trust, bee_verdict_store, bee_wg14_recheck and bee_verdict_fixtures green at wg-20. Write docs/history/wd-goal-verification/reports/wg-20t.md: case table (ingest / show / re-read / restart / MCP), red-at-parent lines, green counts, and anything skipped. No #[ignore], no cfg gate.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --tests -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test bee_acceptance_parity --test bee_acceptance_trust --test bee_wg14_recheck --test bee_verdict_store && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --test bee_verdict_fixtures",
  "must_haves": {
   "truths": [
    "the new test fails at wg-20's parent and passes at wg-20",
    "ingest, show, re-read, restart and MCP give one acceptance per case",
    "F02 stays verified and F07 stays unverified with unknown_schema_version, neither accepted",
    "declined by human stays declined and forged acceptance stays pending"
   ],
   "artifacts": [
    "crates/waggledance/tests/bee_acceptance_parity.rs",
    "docs/history/wd-goal-verification/reports/wg-20t.md"
   ],
   "why": "an independent regression proves both surfaces read the locked acceptance rule from the stored row, across processes",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-21",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Prove nine old working runs close once across a restart and a retry on a file-backed DB",
  "files": [
   "crates/waggledance/src/reconcile.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/knowledge/patterns/reconcile-closes-a-silent-run-only-when-its-agent-is-provably-gone.md"
  ],
  "action": "WD-01 owner criterion: the nine old working runs (plan.md load-bearing claim 5: one beehive run and eight goglbe-tools runs, status working, silent since 2026-09) must close with no repeated side effect after a daemon restart and a retry, on a temporary DB, never the real ~/.waggledance/registry.db. The existing reconcile tests (crates/waggledance/src/reconcile.rs mod tests) use SqliteStore::open_in_memory and one apply, so a restart is never exercised. Add one #[tokio::test] in reconcile.rs mod tests that: opens Engine::new(SqliteStore::open(<tempdir>/registry.db), Config::default()) and asserts the path is under the tempdir; inserts nine runs with status working, updated_at about 90 days ago, one with project_id beehive and eight with goglbe-tools, each on its own pane; uses the existing Fake liveness with every pane Some(false). Round 1: reconcile dry-run lists nine close_lost rows and writes nothing (statuses still working, no new transition). Round 2: apply closes nine, each run lost with exactly one applied transition by ACTOR with REASON. Restart: drop the engine, reopen the same file with a new Engine, statuses still lost, transitions unchanged. Retry: apply again on the reopened engine reports closed 0 and lists no row; engine.requeue_run on every lost run leaves it lost and adds no applied transition; a late finish of one lost run to done (the same guarded call delivery uses, see a_late_reply_on_a_lost_run_keeps_it_lost_and_stores_the_transcript in delivery.rs) leaves it lost; stale_count is 0. Count transitions per run before and after the retry and assert equal. If any assertion exposes a real repeat in production code, stop and report [BLOCKED] with the failing output instead of changing production code. Run the verify and paste the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance reconcile::",
  "must_haves": {
   "truths": [
    "nine old working runs on a file-backed temp DB close lost exactly once",
    "after reopening the DB and applying again nothing changes and no transition is added",
    "requeue and a late reply on a lost run change nothing"
   ],
   "artifacts": [
    "crates/waggledance/src/reconcile.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no cfg gate",
    "never open the real ~/.waggledance/registry.db",
    "no change outside the listed files"
   ],
   "why": "WD-01 asks for proof that restart and retry repeat no side effect on the nine old runs",
   "out_of_scope": [
    "production code",
    "Windows data dir, reply timeout, doctor CRLF"
   ]
  }
 },
 {
  "id": "wg-21t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-21"
  ],
  "title": "Independently prove nine old runs survive restart and retry with no repeated effect",
  "files": [
   "crates/waggledance/src/reconcile.rs",
   "docs/history/wd-goal-verification/reports/wg-21t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/knowledge/patterns/reconcile-closes-a-silent-run-only-when-its-agent-is-provably-gone.md"
  ],
  "action": "Without reading the implementer's reasoning. Check wg-21's test against the WD-01 criterion: nine old working runs, a restart and a retry cause no repeated side effect on a temporary DB. Add one independent #[tokio::test] in reconcile.rs mod tests on a file-backed temp DB with nine aged runs where liveness is mixed (some Some(false), some None, one Some(true)): apply, reopen the DB through a new Engine twice, apply after each reopen, and assert every run's status and transition count are identical after the first apply; only Some(false) rows close. Prove the test can catch a repeat: call update_run_status to lost a second time on one closed run and assert it returns Refused, the refusal is recorded as not applied, and the applied transition count is unchanged. Write docs/history/wd-goal-verification/reports/wg-21t.md with the commands, the per-test counts and a verdict line. Run the verify and paste the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance reconcile::",
  "must_haves": {
   "truths": [
    "repeated restarts and applies leave status and transition counts unchanged",
    "only provably gone runs close; unknown and alive stay open",
    "a second lost write is refused and recorded as not applied"
   ],
   "artifacts": [
    "crates/waggledance/src/reconcile.rs",
    "docs/history/wd-goal-verification/reports/wg-21t.md"
   ],
   "why": "an independent tester confirms WD-01's restart and retry criterion",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-22",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Prove the upkeep cap holds over several rounds with a slow mock while owner work goes first",
  "files": [
   "crates/waggledance/src/delivery.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "WD-08 owner criterion: load above the limit over several rounds, the mock must not finish instantly, priority work still served. The existing test ten_upkeep_runs_under_an_upkeep_cap_of_two_leave_eight_queued_and_owner_work_sends (crates/waggledance/src/delivery.rs) runs one round and ends with eight still queued. Add one #[tokio::test] in the same tests module using the same helpers (settled_rig, limited, queue_upkeep, still_queued, held_header, started_tasks, r.fake.state run_after): max_active_upkeep 2, run_after 300 ms, queue ten upkeep runs. Loop ticks (tick, then sleep about 100 ms, join finished tasks) until every upkeep run is terminal or a bound of 60 iterations. At every iteration assert engine.active_load().upkeep is at most 2. After the first round queue one owner run and assert it leaves queued at the next tick while at least four upkeep runs are still queued. At the end assert all ten upkeep runs and the owner run were each started exactly once (no duplicate in started_tasks), at least five distinct rounds started upkeep work, and the elapsed wall time is at least 5 x 300 ms, so the mock did not finish instantly. If any assertion exposes a real fault in production code, stop and report [BLOCKED] with the failing output instead of changing production code. Run the verify and paste the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "active upkeep never exceeds the cap in any round",
    "the queue drains over at least five rounds of a slow mock with each run started once",
    "owner work queued mid-load starts at the next tick ahead of remaining upkeep"
   ],
   "artifacts": [
    "crates/waggledance/src/delivery.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no cfg gate",
    "no change outside the listed files"
   ],
   "why": "WD-08 asks for the cap and priority under sustained load, not a single tick",
   "out_of_scope": [
    "production code",
    "budget and cost, which stay unknown"
   ]
  }
 },
 {
  "id": "wg-22t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-22"
  ],
  "title": "Independently prove the cap and owner priority hold across rounds of a slow mock",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-22t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning. Check wg-22's test against the WD-08 criterion: load above the limit over several rounds, the mock does not finish instantly, priority work still served. Add one independent #[tokio::test] in delivery.rs tests: max_active_upkeep 2 and max_active_per_project 3 together, run_after at least 250 ms, twelve upkeep runs across two projects plus two owner runs queued at different rounds. Over the rounds assert neither cap is ever exceeded, each owner run starts at the first tick after it is queued, no run starts twice, and every run ends terminal. Also prove the test can fail: show with a run_after of 0 that your elapsed-time or round-count assertion would not hold, by asserting the measured rounds for the 0 ms case are fewer than for the slow case within the same test. Write docs/history/wd-goal-verification/reports/wg-22t.md with the commands, the per-test counts and a verdict line. Run the verify and paste the counts.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "both caps hold in every round under a slow mock",
    "owner runs start at the next tick after they are queued",
    "no run starts twice and every run ends terminal"
   ],
   "artifacts": [
    "crates/waggledance/src/delivery.rs",
    "docs/history/wd-goal-verification/reports/wg-22t.md"
   ],
   "why": "an independent tester confirms WD-08 under sustained load",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-23",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [],
  "title": "Let WAGGLEDANCE_HOME choose the data directory and isolate the test harnesses on Windows",
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance-core/src/bee_global_config.rs",
   "crates/waggledance/src/doctor.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/setup.rs",
   "crates/waggledance/src/paseo.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/tests/bee_acceptance_parity.rs",
   "crates/waggledance/tests/bee_acceptance_trust.rs",
   "crates/waggledance/tests/bee_verdict_store.rs",
   "crates/waggledance/tests/bee_wg14_recheck.rs",
   "crates/waggledance/tests/e2e_daemon.rs",
   "crates/waggledance/tests/bee_global_config_cli.rs",
   "crates/waggledance/tests/worktree_ledger_surfaces.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Owner-approved product fix (directive run-9a1470150d4a2439, seam 1). Windows CI 50325831624 at 0bf0b5d fails 32 tests because the CLI test harnesses set HOME to a temp dir but data_dir() (crates/waggledance-core/src/config.rs:624) and legacy_data_dir() (:632) call dirs::home_dir(), which ignores HOME on Windows, so the binary reads and writes the runner's real profile. (1) Add WAGGLEDANCE_HOME: when set and non-empty, data_dir() returns exactly that path and the D2 ~/.mdview migration is skipped; unset or empty keeps today's behaviour byte for byte. Keep the decision in one pure function taking the env value and the home dir (unit-testable without touching process env). (2) Unify: rg every place that builds a path under the waggledance data dir by hand (e.g. dirs::home_dir().join(\".waggledance\") in doctor.rs, mcp.rs, setup.rs and anywhere else rg finds) and route it through data_dir(), so the registry, config.toml, logs, locks and sockets all follow WAGGLEDANCE_HOME. Paths that are not waggledance data (paseo home, beehive config, node installs) stay as they are. (3) Payload safety: a dispatch payload or project .waggledance.toml env must never pass WAGGLEDANCE_HOME (nor change permissions) to a leader: find where the leader env is built (paseo.rs filter_env at ~:1280 and its callers) and always strip WAGGLEDANCE_HOME from leader env, whatever env_allow says. (4) In every harness listed under crates/waggledance/tests/ that sets HOME for the binary, also set WAGGLEDANCE_HOME to <that temp HOME>/.waggledance, and for in-process tests do the same where they set HOME. bee_global_config_cli's home case: make the HOME leg testable on Windows through the existing resolve_path seam, without changing which file is read when env is unset. (5) Add unit tests: set value -> exact path; empty -> default; unset -> default; migration skipped when set; the leader env strip drops WAGGLEDANCE_HOME even when env_allow lists it. Write the before/after count of the touched test files in the cap. Document the variable in protocol-v1.md only if it already lists env vars; otherwise leave docs to the leader.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --workspace --no-fail-fast",
  "must_haves": {
   "truths": [
    "WAGGLEDANCE_HOME non-empty sets the data dir and skips the D2 migration",
    "unset or empty WAGGLEDANCE_HOME leaves the data dir exactly as before",
    "every waggledance data path goes through data_dir()",
    "a leader never receives WAGGLEDANCE_HOME from a payload or project config",
    "every CLI test harness pins WAGGLEDANCE_HOME inside its temp HOME"
   ],
   "artifacts": [
    "crates/waggledance-core/src/config.rs",
    "crates/waggledance-core/src/bee_global_config.rs",
    "crates/waggledance/src/doctor.rs",
    "crates/waggledance/src/mcp.rs",
    "crates/waggledance/src/setup.rs",
    "crates/waggledance/src/paseo.rs",
    "crates/waggledance/src/delivery.rs",
    "crates/waggledance/tests/bee_acceptance_parity.rs",
    "crates/waggledance/tests/bee_acceptance_trust.rs",
    "crates/waggledance/tests/bee_verdict_store.rs",
    "crates/waggledance/tests/bee_wg14_recheck.rs",
    "crates/waggledance/tests/e2e_daemon.rs",
    "crates/waggledance/tests/bee_global_config_cli.rs",
    "crates/waggledance/tests/worktree_ledger_surfaces.rs",
    "docs/history/wd-goal-verification/protocol-v1.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no new cfg gate",
    "never weaken or delete an existing assertion",
    "no change outside the listed files"
   ],
   "why": "the Windows CLI tests touch the real profile because dirs::home_dir ignores HOME there; the owner approved a minimal env override",
   "out_of_scope": [
    "reply timeout",
    "doctor CRLF",
    "release.yml",
    "cfg(unix) gates"
   ]
  },
  "full_suite_reason": "WAGGLEDANCE_HOME changes data_dir for every crate and pins env in seven integration harnesses; only the whole workspace shows no test still reaches the real profile"
 },
 {
  "id": "wg-23t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-23"
  ],
  "title": "Independently prove WAGGLEDANCE_HOME isolates data and never reaches a leader",
  "files": [
   "crates/waggledance/tests/waggledance_home.rs",
   "docs/history/wd-goal-verification/reports/wg-23t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test wg-23 against the owner's terms: WAGGLEDANCE_HOME isolates data, registry and config; default unchanged when unset; the real profile is untouched; a payload can never change permissions. New integration test file crates/waggledance/tests/waggledance_home.rs driving the real binary (CARGO_BIN_EXE_waggledance): (a) with HOME=A and WAGGLEDANCE_HOME=B, `register` a temp git repo and `projects`: registry.db and config live under B, nothing is created under A/.waggledance; (b) with WAGGLEDANCE_HOME empty and HOME=A the files land under A/.waggledance on Unix (gate only this Unix-default leg with cfg(unix) because dirs::home_dir ignores HOME on Windows; name the reason in the report); (c) no ~/.mdview migration when WAGGLEDANCE_HOME is set (create A/.mdview and assert it is untouched). Add an in-process test (in the same file or via the public API) that the leader env builder drops WAGGLEDANCE_HOME even when the project env_allow lists it and even when the dispatch payload carries it. Prove the tests can fail: revert data_dir to dirs::home_dir only in a scratch edit you revert, record which tests go red, then restore. Write reports/wg-23t.md with commands, counts, the red check and a verdict line.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test waggledance_home && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core config::",
  "must_haves": {
   "truths": [
    "data, registry and config follow WAGGLEDANCE_HOME through the real binary",
    "nothing is written under the real HOME when it is set",
    "the leader env never carries WAGGLEDANCE_HOME",
    "the tests go red when the fix is reverted"
   ],
   "artifacts": [
    "crates/waggledance/tests/waggledance_home.rs",
    "docs/history/wd-goal-verification/reports/wg-23t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore]",
    "never weaken or delete an existing assertion",
    "no change outside the listed files"
   ],
   "why": "an independent tester confirms seam 1 without the implementer's context",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-24",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-23t"
  ],
  "title": "Kill the reply command's whole process tree on timeout and normalise CRLF in the doctor template",
  "files": [
   "crates/waggledance/src/reply.rs",
   "crates/waggledance/Cargo.toml",
   "Cargo.lock",
   "crates/waggledance/src/doctor.rs",
   ".gitattributes"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Owner-approved product fixes (directive run-9a1470150d4a2439, seams 2 and 3). Seam 2: crates/waggledance/src/reply.rs:38-60 CommandRunner spawns the route command with kill_on_drop, which kills only the direct child; on Windows the test reply::tests::timeout_counts_as_a_failure_and_kills_the_command (~reply.rs:720) fails because grandchildren survive. On timeout kill exactly that command's process tree and nothing else: on Windows put the child in a Job Object with JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE (windows-sys is already in Cargo.lock; add it as a target-specific dependency of crates/waggledance with the smallest feature set, reuse a version already locked) and terminate the job on timeout; on Unix spawn the command in its own process group and kill the group on timeout (check Unix behaviour first: if Unix already kills grandchildren in the test, keep Unix as is). Any unsafe block carries a SAFETY: line. Seam 3: doctor.rs:859-864 agent_instruction_snippet splits the include_str! template on \"\\n---\\n\", which misses on a CRLF checkout (doctor::agent_instruction_tests::snippet_strips_preamble fails on Windows). Make the split line-ending agnostic (normalise CRLF to LF before splitting, returning an owned or cached String as fits the callers) and add `.gitattributes` line `docs/waggledance-*-template.md text eol=lf`. Add unit tests: a CRLF template string yields the same snippet as the LF one; the timeout test additionally asserts a grandchild spawned by the command is gone after the timeout.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance reply:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance doctor::",
  "must_haves": {
   "truths": [
    "on timeout the route command and its descendants are killed on Windows and Unix",
    "no process outside the command's tree is touched",
    "the doctor snippet is the same for CRLF and LF templates",
    "templates check out with LF"
   ],
   "artifacts": [
    "crates/waggledance/src/reply.rs",
    "crates/waggledance/Cargo.toml",
    "Cargo.lock",
    "crates/waggledance/src/doctor.rs",
    ".gitattributes"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no new cfg gate",
    "never weaken or delete an existing assertion",
    "no change outside the listed files"
   ],
   "why": "the owner approved minimal fixes for the reply timeout and doctor CRLF seams on Windows",
   "out_of_scope": [
    "WAGGLEDANCE_HOME",
    "release.yml"
   ]
  }
 },
 {
  "id": "wg-24t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-24"
  ],
  "title": "Independently prove the timeout kills only the command's tree and the doctor snippet ignores line endings",
  "files": [
   "crates/waggledance/src/reply.rs",
   "crates/waggledance/src/doctor.rs",
   "docs/history/wd-goal-verification/reports/wg-24t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test wg-24. In reply.rs tests add a test where the route command starts a grandchild that would outlive it, plus an unrelated process spawned by the test itself outside the command; after the timeout assert the command and grandchild are gone and the unrelated process is still alive (then kill it). Use process spawning that works on both Linux and Windows CI, with cfg only around the argv, never around the assertions. In doctor.rs tests add a test feeding a CRLF version of the real template and a mixed-ending one. Prove the tests can fail by temporarily reverting each fix in a scratch edit, record which go red, then restore. Write reports/wg-24t.md with commands, counts, the red check and a verdict line.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance reply:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance doctor::",
  "must_haves": {
   "truths": [
    "the unrelated process survives the timeout",
    "command and grandchild are gone after the timeout",
    "CRLF and mixed templates give the LF snippet",
    "each new test goes red when its fix is reverted"
   ],
   "artifacts": [
    "crates/waggledance/src/reply.rs",
    "crates/waggledance/src/doctor.rs",
    "docs/history/wd-goal-verification/reports/wg-24t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no new cfg gate",
    "never weaken or delete an existing assertion",
    "no change outside the listed files"
   ],
   "why": "an independent tester confirms seams 2 and 3",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-25",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-24t"
  ],
  "title": "Refuse transitive dependency cycles including on replay, assert the final status when every provider fails, retry ETXTBSY in the upkeep git test",
  "files": [
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/upkeep.rs",
   "docs/history/wd-goal-verification/protocol-v1.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Three PRD gaps (gap report .bee/tmp/wdprd/gather-gaps-report.md in the main checkout /mnt/data/Projects/goglbe/waggledance, sections A and B). (1) WD-04: resolve_dependencies (crates/waggledance-core/src/engine.rs:514-545) refuses only a direct self-reference. Walk run_dependencies transitively from each resolved dependency and refuse with a message containing \"cycle\" when the walk reaches the run that owns own_request_id. Replay (repository.rs:262-305 insert_leader_run_after, ON CONFLICT DO NOTHING) silently drops a new depends_on: per CONTEXT D6 a replay still returns the existing run, but when the replay's depends_on would close a cycle through stored edges it must be refused at dispatch with \"cycle\"; when it differs from the stored edges without a cycle, the dispatch answer must report that depends_on was ignored on replay (a field or note in the MCP/CLI answer, following the existing answer shape). Update delivery.rs test closing_an_a_b_a_cycle_by_replay_writes_no_edge_and_a_still_runs so it asserts the refusal (keep its no-new-row and no-edge assertions; rename it to say refused). Add tests: a three-hop A->B->C->A transitive cycle refused, a diamond (non-cycle) accepted, an identical replay returns the existing run, a different-deps replay reports ignored. (2) WD-09: in delivery.rs test fallback_never_leaves_the_policy_and_tries_each_provider_once (~:2525) and a new sibling test, assert the final run status and reason after every provider fails: Reported/Failed -> status lost with the reason recorded; Spawn -> stays queued then lost with \"requeue cap reached\" once the cap is hit. If production disagrees with D2/D11, report [BLOCKED] with output instead of changing it. (3) Flake p-79a236fc: upkeep::tests::real_git::present_kinds_come_from_both_exit_codes_whatever_is_due fails intermittently with ETXTBSY (Text file busy) when exec'ing a freshly written script; apply the same retry the paseo.rs tests use for \"Text file busy\" (rg it), test code only. Update protocol-v1.md's depends_on section to state the transitive and replay rules.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core engine:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core repository:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mcp:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance upkeep::",
  "must_haves": {
   "truths": [
    "a transitive cycle of three or more hops is refused at dispatch",
    "a replay that would close a cycle is refused; a different-deps replay is reported, an identical one returns the existing run",
    "the final status and reason after every provider fails are asserted",
    "the upkeep real_git test retries ETXTBSY"
   ],
   "artifacts": [
    "crates/waggledance-core/src/engine.rs",
    "crates/waggledance-core/src/repository.rs",
    "crates/waggledance/src/mcp.rs",
    "crates/waggledance/src/delivery.rs",
    "crates/waggledance/src/upkeep.rs",
    "docs/history/wd-goal-verification/protocol-v1.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no new cfg gate",
    "no change outside the listed files"
   ],
   "why": "WD-04 and WD-09 are open PRD gaps and the ETXTBSY flake must not redden CI on the release SHA",
   "out_of_scope": [
    "context_exhausted (WD-07) and cost (WD-05), which are decisions"
   ]
  }
 },
 {
  "id": "wg-25t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-25"
  ],
  "title": "Independently prove transitive and replay cycles are refused and the all-providers-failed status is final",
  "files": [
   "crates/waggledance/tests/dependency_cycles.rs",
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-25t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, test wg-25 through the real surfaces. New integration test crates/waggledance/tests/dependency_cycles.rs (temp HOME with WAGGLEDANCE_HOME pinned inside it, the real binary or the MCP dispatch entry the other tests/ files use, paseo disabled or faked as they do): a four-hop cycle by request_id refused with \"cycle\" and no run row written; a replay closing a cycle refused; an identical replay returns the same run id; a diamond accepted. In delivery.rs tests add one test where three providers each fail with Reported and assert status lost, the reason naming the last provider and \"no provider left in the policy\", and each provider tried once. Prove the tests can fail by temporarily removing the transitive walk in a scratch edit, record the reds, restore. Write reports/wg-25t.md with commands, counts, the red check and a verdict line.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test dependency_cycles && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "transitive and replay cycles are refused through the real surface",
    "the all-providers-failed run ends lost with the reason",
    "the tests go red without the transitive walk"
   ],
   "artifacts": [
    "crates/waggledance/tests/dependency_cycles.rs",
    "crates/waggledance/src/delivery.rs",
    "docs/history/wd-goal-verification/reports/wg-25t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no #[ignore], no new cfg gate",
    "never weaken or delete an existing assertion",
    "no change outside the listed files"
   ],
   "why": "an independent tester confirms WD-04 and WD-09",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-27",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": ["wg-25t"],
  "title": "Format reply.rs and waggledance_home.rs and drop the new doc comment on data_dir_choice",
  "files": [
   "crates/waggledance/src/reply.rs",
   "crates/waggledance/tests/waggledance_home.rs",
   "crates/waggledance-core/src/config.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": ["docs/history/wd-goal-verification/CONTEXT.md"],
  "action": "CI runs `cargo fmt --all --check` before clippy and tests, and it reports three diffs: crates/waggledance/src/reply.rs (two hunks, around lines 143 and 826) and crates/waggledance/tests/waggledance_home.rs (around line 121). Run `cargo fmt --all` and keep only the changes it makes to those two files. Also delete the three-line `///` doc comment directly above `fn data_dir_choice` in crates/waggledance-core/src/config.rs (it starts \"The data directory for an env value\"); the repo forbids new code comments. Touch nothing else: no other comment, line or behaviour. Commit with trailer `cell: wg-27`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance reply:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test waggledance_home",
  "must_haves": {
   "truths": [
    "cargo fmt --all --check is clean",
    "data_dir_choice carries no doc comment",
    "no behaviour change"
   ],
   "artifacts": [
    "crates/waggledance/src/reply.rs",
    "crates/waggledance/tests/waggledance_home.rs",
    "crates/waggledance-core/src/config.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change beyond rustfmt output and the three comment lines"
   ],
   "why": "the CI format check fails on wg-24 and wg-23t output, and wg-23 added a doc comment the no-comments rule forbids",
   "out_of_scope": ["release.yml", "any other comment in config.rs"]
  }
 },
 {
  "id": "wg-27t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-27"
  ],
  "title": "Independently confirm wg-27 changes only formatting and the three comment lines",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-27t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, check the wg-27 commit: `cargo fmt --all --check` is clean; `git diff -w --ignore-blank-lines <wg-27>^ <wg-27>` shows no change except the removed `///` lines above fn data_dir_choice; no other file changed; `rg -n '^\\s*///' crates/waggledance-core/src/config.rs` no longer lists those three lines; clippy and the reply:: and waggledance_home tests pass. Write reports/wg-27t.md with the commands, their output counts and a verdict line. Commit with trailer `cell: wg-27t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance reply:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test waggledance_home",
  "must_haves": {
   "truths": [
    "the wg-27 diff is rustfmt output plus the three removed comment lines",
    "fmt check, reply:: and waggledance_home are green"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-27t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no change to source files",
    "no code comments"
   ],
   "why": "a code cell never certifies itself",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-28",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-27t"
  ],
  "title": "Keep the detached daemon from inheriting the caller's stdio handles on Windows, and make the e2e daemon helper unable to hang",
  "files": [
   "crates/waggledance/src/runtime.rs",
   "crates/waggledance/tests/e2e_daemon.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "CI run 50355992531 at cb2ad7e: on Windows, e2e_daemon test `restart_and_stop_keep_non_systemd_behavior_when_unit_does_not_exist` hung for 41 minutes until the job was cancelled; the four other e2e_daemon tests passed. Cause: Rust's std::process::Command on Windows calls CreateProcess with handle inheritance on, so the daemon that `spawn_daemon_detached` (crates/waggledance/src/runtime.rs) starts inherits every inheritable handle of the `waggledance restart` process, including the stdout/stderr pipe its caller gave it, even though the daemon's own stdio is set to null. The caller's read of that pipe then never sees EOF while the daemon lives. Unix is unaffected because std sets close-on-exec. Fix 1 (product): in spawn_daemon_detached, under #[cfg(windows)] only, before cmd.spawn(), clear HANDLE_FLAG_INHERIT on the current process's stdin, stdout and stderr handles (std::os::windows::io::AsRawHandle on std::io::stdin()/stdout()/stderr(), then windows_sys::Win32::Foundation::SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0); ignore a failure, skip null or invalid handles). The windows-sys dependency and its Win32_Foundation feature already exist in crates/waggledance/Cargo.toml; add no dependency or feature unless the build needs it, and if it does, add it to the files you report. The unsafe block takes one `// SAFETY:` line, no other comment. Unix behaviour must not change. Fix 2 (test): in crates/waggledance/tests/e2e_daemon.rs, make run_with_timeout_env unable to block past its deadline when a grandchild keeps the pipes open: drain stdout and stderr on reader threads started right after spawn, and once the child exits wait for the readers only until the deadline, then return what they collected. Keep every existing assertion. Commit with trailer `cell: wg-28`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test e2e_daemon && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance runtime::",
  "must_haves": {
   "truths": [
    "on Windows the detached daemon does not inherit the caller's stdio handles",
    "the e2e daemon helper returns by its deadline even when a grandchild holds the pipes",
    "Unix behaviour is unchanged"
   ],
   "artifacts": [
    "crates/waggledance/src/runtime.rs",
    "crates/waggledance/tests/e2e_daemon.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments except one SAFETY line per unsafe block",
    "no change to .github/workflows",
    "no weakened or removed assertion"
   ],
   "why": "the Windows CI job hangs on the restart test, and any caller that captures `waggledance restart` output through a pipe on Windows hangs the same way",
   "out_of_scope": [
    "release.yml",
    "ci.yml",
    "other spawn sites"
   ]
  }
 },
 {
  "id": "wg-28t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-28"
  ],
  "title": "Independently confirm the Windows handle fix is scoped and the e2e daemon helper cannot hang",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-28t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, check the wg-28 commit: the runtime.rs change is #[cfg(windows)] only, clears HANDLE_FLAG_INHERIT on the process's own std handles before the daemon spawn, and adds no comment besides SAFETY lines; the e2e_daemon helper drains the pipes on threads and returns by its deadline; no assertion was removed or weakened (diff the asserts). Prove the helper bound on Linux: write a throwaway test or script (not committed) that runs a command which backgrounds a long sleep holding stdout (for example `sh -c 'sleep 30 & echo hi'`) through the same helper logic and show it returns within the deadline, and that the pre-wg-28 helper blocks past it. Cross-compile check if the target is installed (`rustup target list --installed`; if x86_64-pc-windows-gnu or msvc is present run `cargo check -p waggledance --target <t> --all-targets`, else say it was skipped and why). Run fmt check, clippy and the e2e_daemon and runtime:: tests. Write reports/wg-28t.md with the commands, output counts and a verdict line. Commit with trailer `cell: wg-28t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance --test e2e_daemon && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance runtime::",
  "must_haves": {
   "truths": [
    "the runtime.rs change is Windows-only and scoped to the daemon spawn",
    "the helper returns by its deadline when a grandchild holds the pipe",
    "no assertion was weakened"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-28t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no change to source files",
    "no code comments"
   ],
   "why": "a code cell never certifies itself",
   "out_of_scope": [
    "production code"
   ]
  }
 },

 {
  "id": "wg-29",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-28t"
  ],
  "title": "Release the hold of a corr's open-run leaders when its result mail arrives, even without a wd task row",
  "files": [
   "crates/waggledance/src/mail.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Observed 2026-12-18 (copy of the live DB, read only): run-d17139df5f8e8589 (caller null, request_id improve-261219-resume-waggledance-fb1f6f9d16edddfb-v1, leader 5eb37190) handed off to run-7bc1e7509186b17d (leader a3375f08) and its leader ran `waggledance hold` (leader_holds row set 17:52:43, until 19:52:43). The successor sent the result mail for that corr at 19:21:06 (inbox seq 603). The hold was NOT released: mail.rs `send` (the `if kind == \"result\"` branch near line 178) releases only `engine.get_task(corr)?.leader_id`, and an owner-dispatched run has no `tasks` row. The parent stayed `working` until its transcript says `hold expired after 120 min` and ended at 19:52:48, and its family follow-up run-6ebbbaecd1f7a25e sat `queued` (delivery.rs follow_up_of -> Route::Wait because a family run is open) for 31 extra minutes. Fix, red before green: first add a unit test in mail.rs tests that reproduces it on an in-memory engine (a run whose request_id is the corr, pane `paseo:lead-old`, status working, no task row, a hold on lead-old, a hold on an unrelated lead-x; send a valid result mail for the corr; assert lead-old's hold is gone and lead-x's stays), run it and see it fail on the current code. Then change the result branch so it releases the hold of the task's leader as today AND of every started Paseo leader (pane `paseo:<id>`, not `paseo:pending`) of the corr's runs whose status is queued, working or blocked, via the existing `engine.runs_for_corr(corr)`; release each leader once. Do not change any other mail kind, any delivery code, the hold TTL, or the inbox write. Keep `a_result_mail_clears_the_hold_of_the_tasks_leader_and_other_kinds_do_not` green unchanged. Add a second assertion or test that a progress mail on the same corr releases nothing, and that a done run's leader of the same corr keeps its hold. Commit with trailer `cell: wg-29`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a result mail on a corr with no task row releases the hold of the leaders of that corr's open runs",
    "a result mail never releases the hold of an unrelated leader or of a done run's leader",
    "non-result mail kinds release nothing",
    "the new test fails on the pre-fix code"
   ],
   "artifacts": [
    "crates/waggledance/src/mail.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to delivery.rs, hold.rs, the hold TTL or the schema",
    "no weakened or removed assertion"
   ],
   "why": "a handed-off parent run stays working until its leader's hold expires, so its family follow-ups wait up to two hours after the work was already reported",
   "out_of_scope": [
    "delivery routing",
    "Route::Wait reason recording",
    "handoff note leader naming"
   ]
  }
 },
 {
  "id": "wg-29t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-29"
  ],
  "title": "Independently prove the observed handoff case on a temp DB: release, owner, restart, criteria, reviewer, retry bound, single delivery",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-29t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementer's reasoning, add regression tests to the delivery.rs test module (reuse its rig, fake Paseo and helpers such as the ones behind a_follow_up_of_an_old_run_goes_to_the_successor_even_when_queued_before_the_handoff, a_held_leaders_turn_end_keeps_the_run_working_until_the_hold_clears and delivery_restart_requeues_unsent_runs_and_keeps_watching_sent_ones_without_resending; use a file-backed SQLite in a tempdir where you need a restart, as reconcile.rs nine_old_working_runs_close_once_across_a_restart_and_a_retry does). Model the observed case: parent run P (owner-dispatched: caller none, request_id corr-P, criteria set) working on leader A whose turn ended while A holds (`set_hold`); handoff child C (handoff flag, follow_up_of P) done on leader B, B idle; follow-up F of P queued (no criteria of its own). Prove, each as its own assertion: (1) before any result mail F stays queued and P stays working (routing wait, no capacity header on F); (2) a result mail for corr-P sent through crate::mail ends the hold, P leaves working, and on the next ticks F is sent exactly once, to B (the successor), never to A, and no new leader starts; (3) the same after a delivery restart on the same file DB (new Delivery over a reopened store): F is delivered once, not twice; (4) F's prompt carries P's criteria when it opens a fresh leader (archive B in a variant) and a reviewer-profile follow-up of P never reuses A or B; (5) a pre-send failure on F stops at the requeue cap (attempts <= 3, then lost) and never sends; (6) no code path sets context_exhausted true (rg proof in the report). Also run the new case (2) against the pre-wg-29 mail.rs (git stash or a scratch copy, not committed) and show it fails there. Write reports/wg-29t.md with commands, counts, the red-on-old line and a verdict. Commit with trailer `cell: wg-29t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "the observed parent/child/follow-up case is reproduced on a temp DB",
    "after the result mail the follow-up reaches the successor leader exactly once, also across a restart",
    "criteria carry and the reviewer gets a fresh leader",
    "retry stops at the cap",
    "the release case fails on the pre-fix mail.rs"
   ],
   "artifacts": [
    "crates/waggledance/src/delivery.rs",
    "docs/history/wd-goal-verification/reports/wg-29t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no change to non-test code",
    "no code comments",
    "never touch the real ~/.waggledance data, daemon or Paseo"
   ],
   "why": "a code cell never certifies itself",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-30",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "code",
  "deps": [
   "wg-29t"
  ],
  "title": "Name the handed-off run's own leader in the handoff note, never an older family leader",
  "files": [
   "crates/waggledance/src/delivery.rs"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/knowledge/patterns/paseo-leader-dispatch.md"
  ],
  "action": "Observed 2026-12-18 (read-only copy of the live DB): run-7bc1e7509186b17d is a handoff of run-d17139df5f8e8589 and its transcript header reads `[waggledance] handoff of run run-d17139df5f8e8589: takes over from leader 5c90bd55-...`, but d17139df's leader is 5eb37190-... (5c90bd55 led the grandparent run-fb1f6f9d16edddfb). Cause: delivery.rs `handoff_of` takes the first `started_leader` of the reversed whole family, and a fresh leader's pane is written only by `sent()` after its first turn ends, so while the handed-off run's first turn is still running its pane is `paseo:pending` and an older family leader is named. The handoff run's `caller` column holds the dispatching Paseo agent id (5eb37190 here; mcp.rs `dispatch_caller` stores PASEO_AGENT_ID, else `openclaw:wd`). Fix only the note, red before green: first add a delivery.rs test where run P (pane `paseo:pending`, working) is in a family under an older done run G on leader `lead-g`, and a handoff H of P dispatched with caller `lead-p` is delivered; assert the header names `lead-p` and never `lead-g`; see it fail on the current code. Then change `handoff_of` so the note names the handed-off run's own started leader; when that run has no started leader, name the handoff run's caller if it is a Paseo agent id (not `paseo::WD_CALLER`, not empty); when neither is known, write `takes over from run <of> (its leader is not recorded yet)` and name no leader. Keep the returned `olds` list and the retire behaviour exactly as today. Keep `a_handoff_archives_the_old_leader_only_once_it_is_idle` green unchanged. Update the D2 sentence in docs/knowledge/patterns/paseo-leader-dispatch.md to say which leader the note names. Commit with trailer `cell: wg-30`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "the handoff note names the handed-off run's own leader, or its dispatching agent while its pane is pending",
    "the note never names a leader of another family run",
    "the retire list and routing are unchanged",
    "the new test fails on the pre-fix code"
   ],
   "artifacts": [
    "crates/waggledance/src/delivery.rs",
    "docs/knowledge/patterns/paseo-leader-dispatch.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no change to routing, retire, hold, mail or schema code",
    "no weakened or removed assertion"
   ],
   "why": "the handoff trace named the wrong previous leader, so an audit of who handed work to whom is misled",
   "out_of_scope": [
    "archiving the handed-off leader",
    "recording the pane before the first turn ends"
   ]
  }
 },
 {
  "id": "wg-30t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-30"
  ],
  "title": "Independently probe the result-mail hold release on edge cases and the corrected handoff note",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-30t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Without reading the implementers' reasoning, add regression tests to the delivery.rs test module, reusing its rig, fake Paseo and the wg-29t helpers (observed, mail_result, result_mail_child, file-backed tempdir DB). The release under test: a `result` mail on a corr releases the hold of the task's leader and of every started Paseo leader of the corr's queued, working or blocked runs (mail.rs). Probe, each as its own test with a clear verdict: (1) a late or duplicate result mail for corr-P that arrives after the successor B has taken its own new hold for its own open work on another corr: B's hold stays and B's run stays working; (2) two corrs whose open runs sit on the same leader pane, each waiting on handed-out work, and a result mail for only one of them: say exactly what happens to the other corr's run and hold (holds are per leader, so record whether a live job loses its wait), and whether any run is delivered twice; (3) a blocked run of the corr keeps its open question and is not auto-closed by the release; (4) a mail that is not valid (wrong kind, empty body, refused by mail validation) releases nothing; (5) a result mail that arrives while the corr's run is still in its first turn (pane `paseo:pending`) releases nothing and the run's later hold behaves as before; (6) criteria of the parent survive every case above in the follow-up prompt and stored expectation; (7) the wg-30 handoff note names the handed-off run's own leader (or its caller while pending) and never another family leader, on the observed P/G shape. Commit only green tests that assert today's behaviour. If a case shows a defect (live work loses its wait, double delivery, lost criteria), do NOT commit a failing test: write the reproduction (test body, command, output) into the report under a `Defects` heading with severity, and finish the cell. Write reports/wg-30t.md with commands, counts, each case's verdict and the defects section (empty when none). Commit with trailer `cell: wg-30t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "late, duplicate, shared-pane, blocked, invalid and first-turn mail cases each have a verdict",
    "no live job's hold is released without the report saying so",
    "no run is delivered twice and criteria survive",
    "the handoff note names the right leader on the observed shape"
   ],
   "artifacts": [
    "crates/waggledance/src/delivery.rs",
    "docs/history/wd-goal-verification/reports/wg-30t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no change to non-test code",
    "no code comments",
    "no committed failing test",
    "never touch the real ~/.waggledance data, daemon or Paseo"
   ],
   "why": "a code cell never certifies itself, and the owner asked for an independent check of the wider release",
   "out_of_scope": [
    "production code"
   ]
  }
 },
 {
  "id": "wg-31t",
  "feature": "wd-goal-verification",
  "lane": "standard",
  "role": "test",
  "deps": [
   "wg-30t"
  ],
  "title": "Drive the daily budget through the real delivery tick on a temp DB and pin where spend comes from",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-31t.md"
  ],
  "affects_skills": [],
  "affects_specs": [],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "Decision 7a06316b: run cost stays unknown and the daily budget never blocks on cost until a per-run cost source is joined to runs; never invent prices. D10: over a cap upkeep queues and owner-priority work still starts. Through the real `Delivery` tick (the delivery.rs rig with fake Paseo, a file-backed SQLite in a tempdir, `[limits] daily_budget_usd` set in the rig config), with queued upkeep runs (request_id `upkeep-...`) and owner runs side by side: (1) trace and report every path by which `Engine::spend_since` could return `Spend::Known` (repository.rs `report_rows` cost field, usage_rows.rs, routing.rs `cost_per_run_usd`, any runs or usage table) with file:line, and say whether any shipped data can make spend known; (2) with sample data that carries known per-run costs wherever the schema can hold them (usage rows, routing cost_per_run_usd, a seeded run_results row) and budgets under, equal to and over that sum, and with no cost data at all, tick and record for each budget: spend value, which runs are sent, which stay queued with a `[waggledance] queued:` header, and the warning; assert the observed behaviour (owner runs always sent; upkeep blocked only by the concurrency caps, never by cost while spend is unknown); (3) the over-cap concurrency case on the same rig to show the queued header names the cap key and owner work still starts. If (1) finds a shipped path that makes spend known, add the under/equal/over assertions through it; if it finds none, say so precisely in the report and do not build one. Write reports/wg-31t.md with commands, counts, per-budget table and the exact limit. Commit with trailer `cell: wg-31t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "every path to a known spend is named with file:line",
    "budget under, equal, over and no data are each ticked through the real delivery path",
    "owner work is never held by cost and upkeep is held only by caps while spend is unknown",
    "no price is invented and no cost integration is added"
   ],
   "artifacts": [
    "crates/waggledance/src/delivery.rs",
    "docs/history/wd-goal-verification/reports/wg-31t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no change to non-test code",
    "no code comments",
    "no invented prices",
    "never touch the real ~/.waggledance data, daemon or Paseo"
   ],
   "why": "unit tests on the refusal function do not prove the dispatch path honours the budget",
   "out_of_scope": [
    "joining a cost source to runs",
    "production code"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-32",
  "role": "code",
  "deps": [
   "wg-31t"
  ],
  "title": "Record each run's cost from its own runner transcript so the daily budget can hold upkeep",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/report.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/reports/wg-31t.md",
   ".bee/mailbox/job-1797630521614-3695747-1/report-1.md"
  ],
  "action": "WD-08 owner finding: the daily budget (D10, LimitsConfig::daily_budget_usd) never holds upkeep because repository.rs report_rows hardcodes `cost: None` (about line 1425), so Engine::spend_since (engine.rs ~813) is always Spend::Unknown and Delivery::capacity (delivery.rs ~663) never enforces. Join a trustworthy cost the repo already reads, minimally, and nothing else.\nSource rule (hard): cost comes only from the runner's own usage record: a pi transcript event `usage.cost` (agent_usage.rs ~263) or an opencode message `cost` (agent_usage.rs ~535). Join by exact id only: run pane `paseo:<agent_id>` -> the Paseo agent record `<paseo home>/agents/*/<agent_id>.json` parsed with agent_usage::parse_paseo -> key `{provider}:{session_id}` (PaseoAgent::run_key) -> that AgentRun's events. Never use: RouteProvider.cost_per_run_usd (a policy estimate), a run_results raw payload or bee verdict, a mail body, task text, or any value a leader writes (self-reported). claude, codex, herdr panes, unknown providers and `paseo:pending` give no cost.\nWindow: a run's cost = sum of `cost.total` of that session's events with ts_ms inside [the time delivery sent this run's prompt, the time the run ended]. Known only when the window has at least one event and every event in it has a cost; otherwise NULL (unknown). A leader session is reused across runs: when the new window overlaps a window already recorded for another run on the same `{provider}:{session_id}`, write NULL for the new run (never count an event twice).\nSteps, red before green: (1) add tests first in delivery.rs (temp DB file + temp agent homes holding a Paseo agent json and a pi session jsonl, driven through the real Delivery end-of-run path with the existing fake Paseo) and see them fail on the current code: pi window 0.4+0.6 inside and 5.0 outside -> cost 1.0; an event without cost in the window -> NULL; a claude leader -> NULL; two runs on one session with overlapping windows -> the second NULL; a cost_usd in a run_results payload or mail body -> still NULL. (2) idempotent migration in migrate() adding runs.cost_usd REAL and runs.cost_source TEXT (source = `{provider}:{session_id}@{from_ms}..{to_ms}`), following the neighbouring ALTER TABLE pattern. (3) Delivery gets its AgentHomes injected (production AgentHomes::default(), tests a temp dir) and writes the cost once when a paseo run ends; a read failure writes NULL and logs a warning, never changes the run's status. (4) report_rows reads cost_usd. (5) spend_since counts runs created or updated since day start that were sent to a runner (pane `paseo:<id>`, not pending) and have ended: all have a cost -> Spend::Known(sum); some lack one -> a new Spend::AtLeast(sum of known) that Limits::refusal treats like Known only when the known part already reaches the budget, and otherwise as not enforced with the existing warning; none sent -> Known(0.0) only if nothing was sent, else Unknown. Owner work is never held by cost (keep refusal's upkeep-only rule). (6) report.rs: total cost = sum of the stored per-run cost; add `cost_unknown_runs` (count of ended sent runs with NULL cost) per scope and total so a partial sum is never read as complete; keep `unknown` when no run has a cost. (7) Keep green and unchanged: seeded_cost_data_never_makes_spend_known_through_the_report_rows, every_budget_against_seeded_or_absent_cost_sends_owner_and_upkeep_and_warns, a_known_spend_at_or_over_the_budget_would_hold_upkeep, report.rs missing_cost_prints_unknown_and_never_zero. (8) One paragraph in docs/knowledge/areas/supervisor-daemon.md: where run cost comes from, the window and reuse rule, and that a runner transcript is a local file the runner writes (a bypass-mode leader could edit it), so the cost is as trustworthy as that file. Commit with trailer `cell: wg-32`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --lib && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance report::",
  "must_haves": {
   "truths": [
    "a pi or opencode run's cost is the sum of its own session events inside its own window, by exact id join",
    "any missing, foreign, overlapping or self-reported cost reads unknown, never zero",
    "a known spend at or over the budget holds upkeep and never owner work",
    "report totals equal the sum of stored per-run cost and name how many runs are unknown",
    "the new tests fail on the pre-fix code"
   ],
   "artifacts": [
    "crates/waggledance-core/src/repository.rs",
    "crates/waggledance/src/delivery.rs",
    "crates/waggledance/src/report.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no price table or inferred price",
    "no new service, network call or permission change",
    "no cost from payloads, mail, task text or policy estimates",
    "no weakened or removed assertion",
    "no change to blocking or pilot switches"
   ],
   "why": "the daily budget can never hold upkeep while every run's cost is hardcoded unknown",
   "out_of_scope": [
    "claude and codex cost",
    "an authenticated billing source",
    "enforcing the budget on owner work"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-32t",
  "role": "test",
  "deps": [
   "wg-32"
  ],
  "title": "Drive the daily budget with known and unknown run cost through the real delivery tick on a temp DB",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-32t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/reports/wg-31t.md"
  ],
  "action": "Independent tester for wg-32 (share no context with its implementer; read its commit only). On a temp file DB with temp agent homes (Paseo agent json + pi session jsonl written by the test, never ~/.paseo, ~/.pi or ~/.waggledance), drive the real Delivery tick: earlier today two pi runs ended with known window cost 1.0 and 2.0 (sum 3.0). Cases: budget 4.0 (under), 3.0 (equal), 2.0 (over), and unknown (a claude run ended today with no cost and budget 2.0 with known part 1.0 below it). For each: queue 3 upkeep runs (request `upkeep-...`) and 2 owner runs (one leader, one cli), tick, and assert: under -> upkeep sent; equal and over -> every upkeep run stays queued with header `[waggledance] queued: daily_budget_usd = <b> reached (<s> spent today)` and owner runs are sent; unknown -> upkeep sent and the not-enforced warning logged once; also AtLeast over (known 3.0 plus one unknown, budget 2.0) -> upkeep held. Reconcile WD-05: for each case `report_rows` cost per run equals `SELECT cost_usd FROM runs` and the report total equals the SQL SUM, with `cost_unknown_runs` equal to the SQL count of ended sent runs with NULL cost. Negative: a run_results payload `cost_usd`, a mail body naming a cost, and a policy cost_per_run_usd never change spend. Write docs/history/wd-goal-verification/reports/wg-32t.md: a table per case (budget, known/unknown spend, upkeep held or sent, owner sent, header text, test name), the reconcile numbers, and limits (claude/codex unknown, transcript is a local runner-written file). Report a defect with a failing repro rather than editing production code. Commit with trailer `cell: wg-32t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance report::",
  "must_haves": {
   "truths": [
    "under, equal, over, at-least and unknown are each ticked through the real delivery path",
    "upkeep is held at or over a known budget and owner work still runs",
    "report totals reconcile with the SQL sum of stored cost",
    "self-reported or estimated cost never changes spend"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-32t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no production code change",
    "no real HOME, registry, daemon or queue",
    "no weakened assertion"
   ],
   "why": "the owner asked to see the budget hold upkeep through the real delivery path with known cost",
   "out_of_scope": [
    "claude and codex cost"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-33",
  "role": "code",
  "deps": [
   "wg-32t"
  ],
  "title": "Release a leader's hold on a result mail only when no other corr's open run still waits on that leader",
  "files": [
   "crates/waggledance/src/mail.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/repository.rs",
   "docs/knowledge/patterns/paseo-leader-dispatch.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/reports/wg-30t.md",
   ".bee/mailbox/job-1797630522599-3695967-1/report-1.md"
  ],
  "action": "D-1 (wg-30t report, Defects): a result mail for corr-Y releases leader A's hold (mail.rs ~178-196, every started leader of the corr's open runs plus the task leader) even when an open run of corr-P also sits on `paseo:A`, so delivery ends P `done` while its handed-out work has not reported. Minimal fix, no schema change: before release_hold(L), check hold ownership across corrs. Release L only when no open run (queued, working, blocked) on pane `paseo:L` belongs to another corr whose own result mail has not arrived after that run's created_at (inbox kind result, same corr). Apply the same check to the task leader (tasks.leader_id can be shared across corrs; mcp.rs accept_task `sharing`). Derive a run's corr the way runs_for_corr does (id, request_id or `<corr>:<n>` prefix; repository.rs ~553). Red before green: first add the wg-30t D-1 repro (body in reports/wg-30t.md, rename to `a_result_mail_for_one_corr_keeps_another_corrs_wait_on_a_shared_leader`) as a delivery.rs test and see it fail; keep it as a permanent negative test. Then add: (a) restart path: a file DB with that shared-pane state, a fresh Delivery (recovered=false) runs recover() then the corr-Y mail: A's hold stays and P stays working; then P's own result mail releases it and P ends done; (b) task-leader path: corr-Y's task leader_id is A while corr-P's open run is on A: the hold stays; (c) the existing wg-29/wg-30t mail cases stay green unchanged (late, duplicate, invalid, first-turn, single-corr release). Also read paseo::held_work and recover()/follow_turn (delivery.rs ~708-748, ~1175) and state in the commit body whether any restart or recovery path releases or bypasses a hold; fix it only if it does, inside the same ownership rule. Update the hold sentence in docs/knowledge/patterns/paseo-leader-dispatch.md. Commit with trailer `cell: wg-33`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a result mail for one corr never ends another corr's wait on a shared leader",
    "the D-1 repro fails before the fix and is kept as a negative test",
    "the restart path keeps the hold until the right corr reports",
    "single-corr release behaviour is unchanged"
   ],
   "artifacts": [
    "crates/waggledance/src/mail.rs",
    "crates/waggledance/src/delivery.rs"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no schema change",
    "no change to acceptance, verification or question answering",
    "no weakened or removed assertion"
   ],
   "why": "a mail on another corr can end a run whose handed-out work has not reported",
   "out_of_scope": [
    "per-corr hold rows",
    "open-ask-holds-leader from main"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-33t",
  "role": "test",
  "deps": [
   "wg-33"
  ],
  "title": "Probe that a result mail never stands in for a human decision on a blocked run, on both branches",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-33t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md",
   "docs/history/wd-goal-verification/reports/wg-30t.md",
   ".bee/mailbox/job-1797630522599-3695967-1/report-1.md"
  ],
  "action": "Independent tester for wg-33 and for owner case 3 (WD-01/02/07). Probes must hold on this branch AND on the PRD branch, which lacks main's open-ask-holds-leader feature: assert only the invariants below, never whether the blocked run's leader is held. Add delivery.rs tests on a temp file DB through real Delivery ticks plus mail::send: (a) a blocked run (pending permission) with an open question (inbox kind question, answered_at NULL) gets a valid result mail on its own corr: run status stays in {blocked, done}; the question is still unanswered (unanswered_questions); no run_acceptance row; the task is not closed; no run_results row is written by the mail; a run that depends_on it (D6) stays not ready (dependency_gate Waiting or Blocked, never Ready); the leader gets no new send. (b) the same with the run's status already done before the mail. (c) a dependent whose dependency is done but has no verified result stays queued after several ticks. (d) the wg-33 negative D-1 test and a restart variant stay green (run them, do not copy them). Do not reuse the removed `probe_a_result_mail_frees_a_blocked_runs_leader_but_keeps_it_blocked_with_its_question` or `open_on`; write neutral helpers. Write docs/history/wd-goal-verification/reports/wg-33t.md: per-probe verdict, the anchors used (verification.rs accept actor HUMAN, repository.rs CHECK actor='human', domain.rs dependency_gate), any assertion that would differ on the PRD branch and why, and limits. Report a defect with a failing repro, never edit production code. Commit with trailer `cell: wg-33t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a result mail never answers a question, writes acceptance, closes a task, sets verification or releases a dependent",
    "the probes hold whether the run is blocked or already done",
    "the probes depend on no open-ask-holds-leader behaviour"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-33t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no production code change",
    "no real registry, daemon or queue",
    "no weakened assertion"
   ],
   "why": "the owner asked to restore case-3 coverage on the PRD branch and prove a mail never replaces a human decision",
   "out_of_scope": [
    "main's open-ask-holds-leader feature"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-34t",
  "role": "test",
  "deps": [
   "wg-33t"
  ],
  "title": "Compare routed delivery against the benchmark order and prove each fallback carries its reason",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-34t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/CONTEXT.md"
  ],
  "action": "WD-09 (D11): the old DB shows 0 fallbacks, which proves nothing. In a sandbox (temp file DB, fake Paseo provider list and per-provider spawn/turn failure, real Delivery ticks) prove: (1) benchmark: a [routing] policy of 4 providers with scores 0.9, 0.7, 0.5, 0.2 and no order picks them in descending score; a set `order` overrides score; a disabled provider is skipped; for each scenario compare the picked sequence against the expected sequence computed independently in the test from the policy table, and record the table in the report. (2) first provider down -> the run is delivered by the next, runs.provider is that provider and runs.fallback_reason names the failed provider and its error; `report_rows` and the `waggledance report` json show the same provider and reason. (3) every provider down -> the run ends lost (or requeues to the cap, per the existing code) with a reason naming the last provider; no provider outside the policy is tried and each is tried once per attempt. (4) baseline: the same runs without [routing] keep the configured provider and record no fallback. Do not duplicate the existing routing tests (delivery.rs ~2485-2800); add only the benchmark comparison and the report join. Write docs/history/wd-goal-verification/reports/wg-34t.md with the per-scenario table (policy, expected order, picked order, fallback reason, final status, test name) and limits (fake provider, no real model benchmark). Report a defect with a failing repro, never edit production code. Commit with trailer `cell: wg-34t`.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance routing:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance report::",
  "must_haves": {
   "truths": [
    "the picked provider order matches the benchmark order computed from the policy",
    "each fallback stores and reports the failed provider and reason",
    "all providers down ends with a reason and never leaves the policy",
    "without routing nothing changes"
   ],
   "artifacts": [
    "docs/history/wd-goal-verification/reports/wg-34t.md"
   ],
   "key_links": [],
   "prohibitions": [
    "no code comments",
    "no production code change",
    "no real provider, registry, daemon or queue",
    "no weakened assertion"
   ],
   "why": "the owner rejected the old DB's zero fallbacks as proof of WD-09",
   "out_of_scope": [
    "real model benchmarks"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-35",
  "role": "code",
  "deps": [
   "wg-34t"
  ],
  "title": "Count only a working or blocked run of another corr as waiting on a leader, and order mail and run times as instants",
  "files": [
   "crates/waggledance/src/mail.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/delivery.rs"
  ],
  "read_first": [
   ".bee/mailbox/job-1797637127429-619061-1/report-1.md",
   "docs/history/wd-goal-verification/reports/wg-33t.md"
  ],
  "action": "Independent review of rev16 (report .bee/mailbox/job-1797637127429-619061-1/report-1.md) P2-1 and P3-1. (1) mail.rs result branch (~194-222, the `waiting` set added by wg-33 from engine.list_open_runs()) counts a `queued` run of another corr sitting on `paseo:<leader>` as waiting; requeue_run (repository.rs ~1096) keeps pane_id, so a requeued run that the leader is not working on keeps the leader's hold until expiry and may block its own resend. Restrict the waiting set to runs whose status is `working` or `blocked`; do not change list_open_runs. (2) repository.rs result_mail_since (~562) compares RFC 3339 text whose fractional seconds vary in length (`...:05Z` sorts after `...:05.3Z`); compare as instants (for example `julianday(created_at) >= julianday(?2)`, which SQLite parses for `Z` timestamps with any fraction length). Red before green: add a delivery.rs test where another corr's run on the shared pane was requeued (status queued, pane kept) and a result mail for corr-Y arrives: before the fix the hold stays, after it the hold is released and the requeued run can be resent; and a waggledance-core test (name containing result_mail) where the mail is stamped `T:05Z` and the run `T:05.3Z` (mail earlier as an instant is wrong-ordered as text, and the reverse), showing text order was wrong and the new comparison is right. Keep every wg-29/wg-30t/wg-33/wg-33t test unchanged and green. No schema change, no code comments. Commit with trailer `cell: wg-35`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\").",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core result_mail && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a requeued run of another corr no longer keeps a leader's hold",
    "a working or blocked run of another corr still keeps it",
    "mail and run times compare as instants regardless of fraction length",
    "the new tests fail on the pre-fix code"
   ],
   "why": "A requeued run kept a leader's hold until expiry after an unrelated corr reported, which can stall delivery up to hold_max_minutes; text comparison of RFC 3339 times can misorder a mail and a run inside one second (rev 16 review P2-1, P3-1).",
   "out_of_scope": [
    "retrying a skipped hold release when the other run ends without mail (P3-4)",
    "run cost across a daemon restart (P3-3)",
    "opencode history caching (P3-2)",
    "renaming wg32t test identifiers (P3-5)",
    "any schema change"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-35t",
  "role": "test",
  "deps": [
   "wg-35"
  ],
  "title": "Probe the requeued-run hold release and the instant ordering of mail and run times",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-35t.md"
  ],
  "read_first": [
   ".bee/mailbox/job-1797637127429-619061-1/report-1.md"
  ],
  "action": "Independent tester for wg-35 (do not trust its tests; write your own). On a file-backed temp DB through real Delivery ticks with the fake Paseo: (a) leader A holds; corr-P's run on paseo:A is requeued after a failed turn; a result mail for corr-Y releases A's hold and P's run is resent and ends done, with no duplicate send and no lost criteria; (b) same with P's run working or blocked: the hold stays until P's own result mail, then releases; (c) a restart (fresh Delivery, recover) between the requeue and the mail gives the same outcome as (a); (d) mail and run created_at that differ only in fraction length order correctly in both directions. Also record whether delivery withholds a requeued run's resend while its leader is held (the reviewer's open unknown) with a test that shows it. Write reports/wg-35t.md with a per-probe table and any defect found. No production code change; if you find a defect, report it, do not fix it. Commit with trailer `cell: wg-35t`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\").",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a requeued run is resent after an unrelated corr's mail releases the hold",
    "a working or blocked run keeps the hold until its own mail",
    "restart gives the same outcome",
    "fraction-length timestamps order correctly both ways"
   ],
   "why": "wg-35 cannot certify itself; an independent tester shows the requeued run is resent, a live run keeps the hold, restart behaves the same, and times order as instants.",
   "out_of_scope": [
    "production code changes",
    "real daemon, registry, queue or Paseo"
   ]
  }
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-36t",
  "role": "test",
  "deps": [
   "wg-35t"
  ],
  "title": "Probe the hold release when a result mail lands under a millisecond before a run, under other offsets and across a restart",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-36t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-35t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core result_mail && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a result mail stamped under 1 ms before a run is probed through result_mail_since and the mail.rs hold release",
    "the same instants written with +07:00 and Z offsets are probed both ways",
    "a restart between the run and the mail is probed on a file-backed DB",
    "the report states for each probe whether a hold or dependent is released wrongly, with the exact repro"
   ],
   "why": "wg-35t left a residual P3: SQLite julianday keeps millisecond precision while now_rfc3339 writes nanoseconds, so a mail under 1 ms before a run may read as reported and release a leader hold wrongly (WD-01/WD-07).",
   "out_of_scope": [
    "production code changes",
    "any schema change",
    "real daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read-and-probe cell, no production change. repository.rs result_mail_since (~562) compares julianday(created_at)>=julianday(?2); julianday keeps whole milliseconds; engine.rs now_rfc3339 writes nanosecond RFC 3339 (time crate). mail.rs (~194-222) uses it to decide whether another corr's working/blocked run on the same leader already reported, which gates releasing the leader's hold. Probe, each as a test: (a) waggledance-core test named with result_mail: mail at T.1234560Z and run at T.1234563Z (mail 0.3 ms earlier) and the reverse, and mail/run 0.3 ms apart across a millisecond boundary; (b) the same instants written once as Z and once as +07:00 (e.g. 2026-12-19T08:00:05.1234560+07:00), both directions, and a whole-second vs fraction pair across offsets; (c) a delivery.rs/mail.rs-path test on a file-backed SQLite store (rig_on(SqliteStore::open(db_of(home))) like wg-35t): leader A held, another corr's working run on A, a result mail for that corr stamped under 1 ms BEFORE the run, then a result mail for an unrelated corr arrives: record whether A's hold is released (it must not be, since the other corr has not reported after its run started); repeat with a restart (fresh Delivery/engine on the same DB file) between the run and the mails. Every probe that shows correct behavior is committed as a passing test asserting the correct behavior. For every probe that shows wrong behavior, do NOT commit a failing or ignored test: put the exact test body and its failing output in reports/wg-36t.md under 'Defects' so the code cell wg-36 can turn it into its red-first test. Report a per-probe table (probe, inputs, expected, observed, PASS/DEFECT). Run tests with TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-36t`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\")."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-36",
  "role": "code",
  "deps": [
   "wg-36t"
  ],
  "title": "Order a result mail and a run by their full sub-millisecond instant when deciding a leader's hold",
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/mail.rs",
   "crates/waggledance/src/delivery.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-36t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core result_mail && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "every defect in reports/wg-36t.md has a regression test that fails on the pre-fix code",
    "a result mail under 1 ms before a run no longer counts as reported for that run",
    "offsets and fraction lengths still order as instants and every wg-35/wg-35t/wg-36t test stays green",
    "no schema change"
   ],
   "why": "Minimal fix for the sub-millisecond misorder found by wg-36t, so a leader's hold is never released by a mail that predates the run (WD-01/WD-07).",
   "out_of_scope": [
    "any schema change or stored-format migration",
    "changing now_rfc3339 or how times are written",
    "routing, budget or report code"
   ]
  },
  "action": "If reports/wg-36t.md lists no defect, stop with [NOOP] citing the report table. Otherwise, red first: turn each defect repro from the report into a test (waggledance-core name containing result_mail, and the delivery/mail path test) and watch it fail on the current code for the reported reason. Then the minimal fix in result_mail_since without a schema change: SQLite date functions keep only milliseconds (bundled SQLite via libsqlite3-sys 0.30.1), so compare at full precision in Rust, e.g. select the corr's result created_at values with a coarse julianday prefilter one millisecond wide and parse both sides with time::OffsetDateTime::parse(.., &Rfc3339) (nanoseconds, any offset), counting a mail only when its instant >= the run's instant; an unparseable created_at keeps today's julianday behavior. Keep every existing test green and unchanged. Run tests with TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-36`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\")."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-36t2",
  "role": "test",
  "deps": [
   "wg-36"
  ],
  "title": "Independently probe the sub-millisecond, offset and restart hold release after the fix",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-36t2.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-36t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core result_mail && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance mail::",
  "must_haves": {
   "truths": [
    "a mail under 1 ms before a run keeps the leader hold; a mail at or after the run releases it",
    "Z and +07:00 writings of the same instants give the same outcome",
    "a restart between run and mail gives the same outcome",
    "a mutation reverting the fix makes at least one new probe fail"
   ],
   "why": "wg-36 cannot certify itself; an independent tester shows the hold outcome end to end through delivery on a file-backed DB.",
   "out_of_scope": [
    "production code changes",
    "real daemon, registry, queue or Paseo"
   ]
  },
  "action": "If wg-36 ended [NOOP], stop with [NOOP]. Otherwise, without reading wg-36's tests first, write delivery.rs tests on a file-backed store driving the real hold path: (a) mail 0.3 ms before the run: hold stays; mail 0.3 ms after: hold released; (b) the same with times written in +07:00; (c) a fresh Delivery on the same DB file between run and mail. Mutation check: temporarily revert result_mail_since to the julianday-only query, show which probes fail, restore it with git checkout (not in the commit). Write reports/wg-36t2.md with a per-probe table and the mutation result. No production change; report defects, do not fix. Run tests with TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-36t2`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\")."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-37t",
  "role": "test",
  "deps": [
   "wg-34t"
  ],
  "title": "Compare position-first and score-first ranking for a routing policy with no order, in a sandbox",
  "files": [
   "crates/waggledance/src/routing.rs",
   "docs/history/wd-goal-verification/reports/wg-37t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-34t.md",
   "docs/knowledge/areas/goal-verification.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance routing::",
  "must_haves": {
   "truths": [
    "option A (current: declared list position first) and option B (benchmark score first) are both driven through routing::pick on the same no-order policies",
    "option B is expressed only inside tests by setting order explicitly to the score order; routing.rs production code is unchanged",
    "routing::tests::policy_order_wins_over_score stays green and unchanged",
    "reports/wg-37t.md lists pros and cons of each option and states that the policy stays as is pending the owner"
   ],
   "why": "WD-09: the owner holds the no-order rule (audit f6be6e78); this gives a sandbox comparison of the two readings of D11 to decide on, not a decision.",
   "out_of_scope": [
    "changing the rank closure or any routing policy default",
    "editing docs/knowledge or recording a decision",
    "real providers, registry, daemon or queue"
   ]
  },
  "action": "Sandbox comparison only, no policy change. In routing.rs tests, for policies with no `order`: (1) list p20:0.2, p70:0.7, p90:0.9, p50:0.5; (2) list already in score order; (3) ties in score with different cost; (4) one provider disabled; (5) first-ranked provider unavailable (excluded or failed) so the fallback chain is compared. For each, assert the order routing::pick produces today (option A, declared position first) and the order produced when the same policy is given explicit `order` values equal to the descending-score rank (option B, benchmark first), so both are real pick() outputs. Do not edit pick or rank. Write reports/wg-37t.md: per-scenario table (policy, A order, B order, differs?), then pros and cons of A (predictable, the operator's list is the contract, matches policy_order_wins_over_score and the knowledge doc; but a stale list ignores newer benchmarks) and B (follows the benchmark automatically; but a score change silently reorders, ties fall to cost, needs trustworthy scores), plus what switching to B would touch (rank closure, the inverted existing test, the knowledge doc). State plainly: current policy unchanged, owner decides. Run tests with TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-37t`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\")."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-38t",
  "role": "test",
  "deps": [
   "wg-36t2"
  ],
  "title": "Drive the daily budget with OpenCode-format run cost through the real delivery tick",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-38t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-32t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "an OpenCode-format store in a sandbox home gives each opencode run the cost of its own session only, through the real Delivery tick on a file-backed DB",
    "a session reused by two runs is never counted twice, and an overlapping or foreign session reads unknown",
    "a run with no matching OpenCode data reads unknown, never zero, and no price is inferred",
    "a known spend equal to or over daily_budget_usd holds upkeep while owner work is still sent; under it both are sent",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "WD-08: wg-32t proved the budget only with pi transcripts; the opencode join (agent_usage read_opencode, opencode_runs) was never driven through delivery.",
   "out_of_scope": [
    "production code changes",
    "re-running the pi-only wg32t cases",
    "real transcripts under ~/.local/share/opencode, ~/.pi or ~/.paseo",
    "any price table or self-declared cost",
    "real daemon, registry, queue or Paseo"
   ]
  },
  "action": "Test-only probe, mirror the wg-32t rig in crates/waggledance/src/delivery.rs tests (two Delivery instances in a row on one file-backed registry.db, homes_in(tempdir), Paseo agent records with provider opencode and persistence.sessionId) but put the run cost in an OpenCode-format SQLite store under the sandbox opencode home (homes.opencode, see delivery.rs ~1767 and agent_usage.rs read_opencode / opencode_runs / the opencode_fixture schema: session, message with data JSON role/providerID/modelID/cost/tokens, part). Cases: (1) two opencode runs, sessions ses_1 cost 1.0 and ses_2 cost 2.0, inside each run's window: each run stores its own cost, spend Known(3.0); then budget 4.0 sends upkeep and owner work, 3.0 and 2.0 hold every upkeep run with the queued header while owner runs are sent; (2) session reuse: a follow-up run on the same session id adds messages after its start: each run gets only the cost inside its own window and the day total equals the sum of message costs once (no double count), or, if the code reads it as unknown, record that; (3) a run whose session is missing, foreign (other directory/project) or has messages outside its window reads NULL/unknown, with AtLeast spend and the not-enforced warning behavior as in wg-32t; (4) a message without cost reads unknown, never 0 and never priced from tokens; (5) a subagent child session (parent_id set) is attributed as the code intends, stated in the report. Report each stored cost against SELECT cost_usd FROM runs and the report totals as wg-32t did. Every probe that shows correct behavior is committed as a passing test. For any wrong behavior do NOT commit a failing or ignored test: put the exact test body and failing output in reports/wg-38t.md under 'Defects'. Run tests with TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-38t`. When you cap, pass --deviation (\"followed the plan\" or \"<what> — <why> — <kind>\")."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-38",
  "role": "code",
  "deps": [
   "wg-38t"
  ],
  "title": "Read a run's cost as unknown when its runner session belongs to another directory",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-38t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a run whose pi or opencode session directory, folded through fold_worktree, is not the run's project root or below it stores cost NULL (unknown), never that session's cost",
    "a run whose session directory is the project root, a path below it, or its --wt-- worktree keeps its own known cost as before",
    "the D-38t-1 repro (wg38t foreign session) is committed as a passing test that was red before the fix",
    "every existing wg32t and wg38t test stays green with no change to its assertions"
   ],
   "why": "WD-08 D-38t-1: paseo_window_cost trusts persistence.sessionId alone, so another project's OpenCode session spend counts toward this project's budget.",
   "out_of_scope": [
    "child-session attribution and overlap split (reported limits)",
    "price tables or token-based cost",
    "schema changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Red first: add the D-38t-1 repro from reports/wg-38t.md (Defects) to delivery.rs mod tests and watch it fail with left Some(2.0). Then the minimal fix: give agent_usage::paseo_window_cost the run's project root (delivery.rs record_cost passes the project's root path it already resolves for the run) and return total None when the matched run's cwd, folded through fold_worktree and canonicalized like project_for does, is empty or not the root or below it. Keep the key so record_run_cost still records the source. Add agent_usage unit tests for root, subdir, --wt-- worktree, foreign dir and empty cwd. TMPDIR=/var/tmp for every cargo command. No code comments. Commit with trailer `cell: wg-38`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-38t2",
  "role": "test",
  "deps": [
   "wg-38"
  ],
  "title": "Independently probe the foreign-session cost guard through delivery",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-38t2.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-38t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick on a file-backed DB, an opencode and a pi run whose session directory is another project store NULL and spend reads AtLeast with the not-enforced warning",
    "a session in the project's --wt-- worktree or a subdirectory keeps its known cost",
    "a mutation that removes the directory check makes at least one new probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "Independent tester for wg-38: the implementer never certifies its own fix.",
   "out_of_scope": [
    "production code changes",
    "re-running wg32t or wg38t cases",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Do not read the wg-38 implementer's reasoning; read the diff and the cell truths. Add delivery.rs probes mirroring the wg38t rig: foreign directory (opencode and pi), symlinked root, --wt-- worktree, subdirectory, sibling dir sharing a name prefix (e.g. proj-1-other). Mutation: revert the directory check locally, show which probes go red, restore, do not commit the mutation. Report in reports/wg-38t2.md. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-38t2`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-39",
  "role": "code",
  "deps": [
   "wg-38t2"
  ],
  "title": "Check a new leader's mode once even when its run ends during the mode settle",
  "files": [
   "crates/waggledance/src/delivery.rs"
  ],
  "read_first": [
   ".bee/tmp/wdprd/finding-win-race.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "when run_and_wait resolves after the leader was found and set_mode was asked but before the mode check returns, set_mode is called exactly once and the check completes",
    "a deterministic test reproduces the double set_mode on the old code without relying on timer resolution",
    "a_new_leader_still_in_the_wrong_mode_is_named_in_the_reply_and_the_run_ends_done and the other mode tests stay green unchanged",
    "a run whose leader is never found before run_and_wait resolves still gets one mode check"
   ],
   "why": "CI 50432246718 test-windows red: the finder future is dropped mid-check_mode inside tokio::select and check_mode runs again, calling set_mode twice (also red at d587279).",
   "out_of_scope": [
    "mode policy changes",
    "settle or poll durations in production",
    "real daemon, registry, queue or Paseo"
   ]
  },
  "action": "Red first: write a delivery.rs test with a Paseo test double (like the wrappers around inner FakePaseo near the existing set_mode delegations) that makes run_and_wait resolve right after set_mode is called and before the second settle read returns; assert set_modes == one call; watch it fail on the current code. Minimal fix in the start loop (~delivery.rs 1013-1045): once the finder has started the check (found is Some), await the pinned finder to completion instead of running check_mode a second time; keep the path where the leader was not found. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-39`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-39t2",
  "role": "test",
  "deps": [
   "wg-39"
  ],
  "title": "Independently probe the single mode check under run-end races",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-39t2.md"
  ],
  "read_first": [
   ".bee/tmp/wdprd/finding-win-race.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "run_and_wait resolving before the leader is found, after it is found, after set_mode, and after the check each give exactly one mode check and the recorded effective mode",
    "the mode-mismatch transcript line appears once",
    "a mutation restoring the old select handling makes at least one new probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "Independent tester for wg-39.",
   "out_of_scope": [
    "production code changes",
    "real daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-39 diff and truths only. Add deterministic probes (no wall-clock races) for the four orderings, with stuck and fixable modes. Run the delivery:: mode tests 20 times in a loop with TMPDIR=/var/tmp and report the count. Mutation check as described, not committed. Report in reports/wg-39t2.md. No code comments. Commit with trailer `cell: wg-39t2`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-40",
  "role": "code",
  "deps": [
   "wg-39t2"
  ],
  "title": "Judge a session directory by its resolved path and its registered spelling",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-38t2.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a removed session cwd spelled with .. into another project (<root>/../proj-2/x) stores cost NULL (unknown), never that project's cost (D-38t2-3)",
    "a --wt-- worktree of a root registered through a symlink keeps its known cost (D-38t2-1)",
    "a removed directory spelled under a root registered through a symlink keeps its known cost (D-38t2-2)",
    "a removed directory below the project root is judged against the canonical root through its longest existing ancestor, so the Windows \\\\?\\ prefix cannot make it unknown",
    "the three wg38t2_repro tests from reports/wg-38t2.md are committed passing and were red before the fix; every existing wg32t, wg38t, wg38t2 and agent_usage test stays green with no change to its assertions"
   ],
   "why": "WD-08 D-38t2-3: the foreign-session guard compares a non-canonicalisable path lexically, so a removed ../proj-2 path counts another project's cost; D-38t2-1/2 drop a project's own cost when its root is registered through a symlink.",
   "out_of_scope": [
    "child-session attribution and overlap split",
    "schema changes",
    "price tables",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Red first: apply the repro patch from reports/wg-38t2.md (Defects) to delivery.rs mod tests and watch the three wg38t2_repro tests fail. Minimal fix in agent_usage.rs paseo_window_cost: resolve a cwd by canonicalizing its longest existing ancestor and appending the rest with . and .. folded lexically; the cwd is local when fold_worktree of that resolved path starts with canonical(root), or when the raw cwd has no .. component and fold_worktree of it starts with the registered root spelling. Empty cwd stays unknown. Add agent_usage unit tests for each case. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-40`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-40t",
  "role": "test",
  "deps": [
   "wg-40"
  ],
  "title": "Independently probe the resolved session directory guard",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-40t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-38t2.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick, removed, symlinked, ..-spelled and worktree session directories each read known or unknown as the wg-40 truths say, for opencode and pi",
    "a ..-spelled path through a symlink inside the root that really leaves the project reads unknown",
    "a mutation that drops the resolved-path check or the no-.. condition makes at least one probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-40 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-40 diff and truths only. Add probes through delivery for opencode and pi, plus a mutation run restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-40t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-41",
  "role": "code",
  "deps": [
   "wg-40t"
  ],
  "title": "Resolve the folded worktree path instead of trusting the registered spelling",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-40t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a session cwd under the root through a symlink that points into another project stores cost NULL whether the directory exists or was removed (D-40t-1)",
    "a relative session cwd stores cost NULL regardless of the daemon's working directory",
    "a cwd is local only when fold_worktree(resolve(cwd)) or resolve(fold_worktree(cwd)) starts with the canonical root; no branch accepts a raw spelling",
    "the wg40t_repro test from reports/wg-40t.md is committed passing and was red before the fix; every existing wg38t, wg38t2, wg40t, delivery and agent_usage test stays green with no change to its assertions, including the symlink-registered root worktree and removed-dir cases"
   ],
   "why": "WD-08 D-40t-1: wg-40's registered-spelling branch accepts any no-.. spelling under the root, so a symlink inside the root into another project counts that project's cost (unknown before 0bfca97).",
   "out_of_scope": [
    "child-session attribution and overlap split",
    "schema changes",
    "price tables",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Red first: apply the repro patch from reports/wg-40t.md (D-40t-1) to delivery.rs mod tests and watch wg40t_repro fail. Minimal fix in agent_usage.rs session_dir_is_local: unknown when the cwd is empty or not absolute; local when fold_worktree(resolve(cwd)) starts with the canonical root or resolve(fold_worktree(cwd)) starts with the canonical root; remove the raw registered-spelling branch (the root parameter may go if unused). Add agent_usage unit tests for the symlink-out (exists and removed), relative cwd and symlink-registered-root worktree cases. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-41`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-41t",
  "role": "test",
  "deps": [
   "wg-41"
  ],
  "title": "Independently probe the resolved-only session directory guard",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-41t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-40t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick, every directory case in reports/wg-38t2.md and reports/wg-40t.md reads as the wg-41 truths say, for opencode and pi",
    "a worktree whose name folds to a symlink inside the root that points out reads unknown",
    "a mutation that restores the raw-spelling branch or drops the resolve(fold_worktree) branch makes at least one probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-41 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-41 diff and truths only. Add probes through delivery for opencode and pi, plus mutations restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-41t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-42",
  "role": "code",
  "deps": [
   "wg-41t"
  ],
  "title": "Follow a symlink the worktree fold uncovers before judging the session directory",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-41t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a session cwd <root>/link-out--wt--f, where <root>/link-out is a symlink into another project, stores cost NULL whether the directory exists or was removed (D-41t-1)",
    "the first branch judges resolve(fold_worktree(resolve(cwd))) against the canonical root; the second branch and the absolute-path rule are unchanged",
    "the wg41t_repro test from reports/wg-41t.md is committed passing and was red before the fix; every existing wg38t, wg38t2, wg40t, wg41t, delivery and agent_usage test stays green with no change to its assertions",
    "docs/knowledge/areas/supervisor-daemon.md states the final session-directory rule"
   ],
   "why": "WD-08 D-41t-1: fold_worktree after resolve can uncover a symlink that is never followed, so a --wt-- directory named after a symlink pointing into another project counts that project's cost.",
   "out_of_scope": [
    "child-session attribution and overlap split",
    "schema changes",
    "price tables",
    "real transcripts, daemon, registry, queue or Paseo",
    "nested registered projects (O-41t-1, reported as a limit)"
   ]
  },
  "action": "Red first: apply the repro patch from reports/wg-41t.md (D-41t-1) to delivery.rs mod tests and watch wg41t_repro fail. Minimal fix in agent_usage.rs session_dir_is_local: the first branch becomes resolve(&fold_worktree(&resolve(cwd))).starts_with(canonical_root). Add an agent_usage unit test for the case. Then the knowledge sync: File: docs/knowledge/areas/supervisor-daemon.md line 106. Replace the last sentence (\"A session whose directory, folded through the `--wt--` worktree suffix, ... (WD-08 D-38t-1).\") with: A session's directory must prove the session belongs to this project, because the Paseo record's sessionId alone does not (WD-08 D-38t-1): the cost is known only when the directory is absolute and, resolved through its longest existing ancestor with `.` and `..` folded, then folded through the `--wt--` worktree suffix (or folded first, then resolved), it is the canonical project root or below it (`agent_usage::session_dir_is_local`). A raw spelling is never trusted, so a symlink inside the root that points into another project, a removed `../other` path and a relative directory all read unknown, while a root registered through a symlink keeps its worktrees and removed subdirectories (D-38t2-1..3, D-40t-1).  TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-42`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-42t",
  "role": "test",
  "deps": [
   "wg-42"
  ],
  "title": "Independently probe the twice-resolved session directory guard",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-42t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-41t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick, every directory case in reports/wg-38t2.md, wg-40t.md and wg-41t.md reads as the wg-41 and wg-42 truths say, for opencode and pi",
    "a chain of two symlinks, and a --wt-- name nested twice, each read as their physical location says",
    "a mutation that drops the second resolve in the first branch makes at least one probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-42 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-42 diff and truths only. Add probes through delivery for opencode and pi, plus a mutation restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-42t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-43",
  "role": "code",
  "deps": [
   "wg-42t"
  ],
  "title": "Judge a session directory only by where it physically resolves",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-42t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a session cwd <base>/proj-1--wt--f or <base>/proj-1--wt--f/x, where <base>/proj-1--wt--f is a symlink into another project, stores cost NULL (review P2-1)",
    "a session cwd through a symlink inside the root whose target is missing, looping or unreadable stores cost NULL, while a removed plain directory below the root keeps its cost (review P2-2)",
    "a session cwd equal to or below a registered root whose own name contains --wt-- keeps its cost (review P3-1)",
    "the guard trusts no raw spelling: it accepts resolve(cwd) under the canonical root or resolve(fold_worktree(resolve(cwd))) under it, resolve reports a symlink it cannot follow as unresolvable, and the absolute-path rule is unchanged",
    "each new case has a test that was red before the fix; every existing wg38t, wg38t2, wg40t, wg41t, wg42t, delivery and agent_usage test stays green with no change to its assertions",
    "docs/knowledge/areas/supervisor-daemon.md states the final session-directory rule"
   ],
   "why": "rev23 independent review (f89e6a9): P2-1 the fold-first branch resolve(fold_worktree(cwd)) trusts a raw --wt-- spelling, so a sibling <root>--wt--f symlink into another project counts that project's cost; P2-2 resolve climbs past a dangling, looping or unreadable symlink and appends the rest lexically, so it is judged by its spelling; P3-1 folding the root's own --wt-- name means such a root never counts its own sessions.",
   "out_of_scope": [
    "child-session attribution and overlap split",
    "schema changes",
    "price tables",
    "real transcripts, daemon, registry, queue or Paseo",
    "nested registered projects (O-41t-1, reported as a limit)",
    "new-fixture timing margins on slow CI (review P3-2, reported as a limit)"
   ]
  },
  "action": "Red first, one test per case in agent_usage.rs tests and through delivery for opencode: (1) <base>/proj-1--wt--f is a symlink to <base>/proj-2, cwd <base>/proj-1--wt--f and /x expect None; (2) <root>/dangling is a symlink to <base>/proj-2/gone (missing), cwd <root>/dangling and /y expect None, and a symlink loop inside the root expects None; (3) a root named <base>/proj-1--wt--a, cwd the root and the root/sub expect known. Watch each fail. Minimal fix in agent_usage.rs: drop the second branch resolve(&fold_worktree(cwd)); accept resolve(cwd) under the canonical root before folding; in resolve, when an ancestor step passes a component whose fs::symlink_metadata is a symlink, or canonicalize fails with an error other than NotFound, the directory is unresolvable and reads unknown. Keep the conservative direction. Knowledge sync: in docs/knowledge/areas/supervisor-daemon.md line 106 rewrite the session-directory sentence so it states exactly the final rule: absolute; resolved through its longest existing ancestor with . and .. folded, where a symlink that cannot be followed makes it unknown; known when that resolved path, or the resolved path folded through the --wt-- suffix and resolved again, is the canonical root or below it; cite D-38t2-1..3, D-40t-1, D-41t-1 and the rev23 review. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-43`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-43t",
  "role": "test",
  "deps": [
   "wg-43"
  ],
  "title": "Independently probe the physical-location session directory guard",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-43t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-42t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick, every directory case in reports/wg-38t2.md, wg-40t.md, wg-41t.md and wg-42t.md reads as the wg-43 truths say, for opencode and pi",
    "a sibling --wt-- symlink into another project, a dangling or looping symlink inside the root, and a root whose name contains --wt-- each read as their physical location says",
    "a mutation that restores the fold-first branch, or lets resolve climb past a dangling symlink, makes at least one probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-43 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-43 diff and truths only. Add probes through delivery for opencode and pi, plus mutations restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-43t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-44",
  "role": "code",
  "deps": [
   "wg-43t"
  ],
  "title": "Follow every symlink a dot-dot replay uncovers before judging a session directory",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-43t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a session cwd <root>/gone/../../proj-1--wt--f or <root>/gone/../../proj-1--wt--f/x, where <base>/proj-1--wt--f is a symlink into another project and <root>/gone is missing, stores cost NULL (rev24 review P2-A)",
    "a session cwd <root>/gone/../link-out--wt--g, where <root>/link-out--wt--g is a symlink into another project, stores cost NULL (rev24 review P2-A)",
    "the path the guard folds has every existing component physically resolved: a .. replayed after a missing component never leaves an existing symlink unfollowed, and a missing removed directory spelled with .. keeps the verdicts the DotDot* tests pin",
    "the agent_usage tests that expect a known cost pass on Windows: their root and cwd are absolute on every platform and every path written into fixture JSON is escaped (rev24 review P3-A); no expected value changes",
    "docs/knowledge/areas/supervisor-daemon.md says a root named with --wt-- keeps its own subdirectories and removed subdirectories while its own --wt-- worktrees read unknown (F-43t-2), and its never-trusted sentence holds for .. spellings (rev24 review P3-B)",
    "each new P2-A case has a test that was red before the fix; every existing wg38t, wg38t2, wg40t, wg41t, wg42t, wg43, wg43t, delivery and agent_usage test stays green with no change to its assertions"
   ],
   "why": "rev24 independent review (266e4d0): P2-A resolve canonicalizes only the longest existing prefix and replays the tail lexically, so a .. after a missing component lands on an existing --wt-- symlink that is never followed and the fold strips it, counting another project's cost; P3-A the new non-unix agent_usage fixtures use /work/proj (not absolute on Windows) and splice raw paths into JSON; P3-B the knowledge text says a --wt-- root keeps its worktrees, which F-43t-2 shows it does not.",
   "out_of_scope": [
    "child-session attribution and overlap split",
    "schema changes",
    "price tables",
    "real transcripts, daemon, registry, queue or Paseo",
    "nested registered projects (O-41t-1, reported as a limit)",
    "new-fixture timing margins on slow CI (review P3-2, reported as a limit)"
   ]
  },
  "action": "Red first, in agent_usage.rs tests and through delivery for opencode: (1) <base>/proj-1--wt--f -> <base>/proj-2, cwd <root>/gone/../../proj-1--wt--f and /x expect None; (2) <root>/link-out--wt--g -> <base>/proj-2, cwd <root>/gone/../link-out--wt--g expects None. Watch each fail. Minimal fix in agent_usage.rs: make the path the guard folds physical before folding, for example resolve the output of resolve once more (its tail holds no . or .., so a second pass follows every existing component and is a fixed point), or re-canonicalize inside resolve when the replayed tail held a ParentDir. Keep the conservative direction and the wg-43 rule otherwise. Windows (P3-A): in the agent_usage tests that expect Some(..), use an absolute root on every platform (a tempdir or a cfg-chosen absolute path) and build the fixture JSON with serde_json so paths are escaped; do not change expected values. Knowledge sync: in docs/knowledge/areas/supervisor-daemon.md line 106 state the final rule (the folded path is fully physical) and the --wt-- root limit (F-43t-2); cite the rev24 review. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-44`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-44t",
  "role": "test",
  "deps": [
   "wg-44"
  ],
  "title": "Independently probe dot-dot spellings against the session directory guard",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-44t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-43t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick, every directory case in reports/wg-43t.md reads the same after wg-44, for opencode and pi",
    "a .. spelling after a missing component that lands on a sibling or inner --wt-- symlink into another project, on a symlink into another project, or on a chain of symlinks reads unknown, and one that lands back inside the root or its real worktree keeps its cost",
    "a mutation that folds the single-resolve path as before wg-44 makes at least one probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-44 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-44 diff and truths only. Add probes through delivery for opencode and pi, plus mutations restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-44t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-45",
  "role": "code",
  "deps": [
   "wg-44t"
  ],
  "title": "Follow every existing component while replaying a session directory tail",
  "files": [
   "crates/waggledance-core/src/agent_usage.rs",
   "crates/waggledance/src/delivery.rs",
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-44t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "a session cwd <root>/gone/../link-out/../proj-2/x, where <root>/link-out is a symlink to <base>/proj-2 and <root>/gone is missing, stores cost NULL (rev25 review P2-1)",
    "a session cwd <root>/gone/../link-sub/../x or <root>/gone/../link-sub/.., where <root>/link-sub is a symlink to <base>/proj-2/sub, stores cost NULL (rev25 review P2-1)",
    "resolve follows every component of the replayed tail that exists before applying the next one: a .. never pops lexically across an existing symlink, an existing symlink it cannot follow makes the directory unresolvable, and a missing removed directory spelled with .. keeps the verdicts the DotDot* tests pin",
    "docs/knowledge/areas/supervisor-daemon.md states exactly what resolve now does for a .. in the tail and keeps the --wt-- root limit (F-43t-2)",
    "each new case has a test that was red before the fix; every existing wg38t, wg38t2, wg40t, wg41t, wg42t, wg43, wg43t, wg44, wg44t, delivery and agent_usage test stays green with no change to its assertions"
   ],
   "why": "rev25 independent review (a8c6d25): P2-1 resolve replays .. with a lexical pop after the first missing component, so <root>/gone/../link-out/../proj-2/x lands on <root>/proj-2/x although the kernel places it in proj-2; the second resolve cannot undo a pop already made; the knowledge text claims every .. spelling is physical.",
   "out_of_scope": [
    "child-session attribution and overlap split",
    "schema changes",
    "price tables",
    "real transcripts, daemon, registry, queue or Paseo",
    "nested registered projects (O-41t-1, reported as a limit)",
    "new-fixture timing margins on slow CI (review P3-2, reported as a limit)",
    "the whole-path fold of an outside --wt-- component at any depth (rev25 review P3-1, reported as a limit)"
   ]
  },
  "action": "Red first, in agent_usage.rs tests and through delivery for opencode: <root>/link-out -> <base>/proj-2 and <root>/link-sub -> <base>/proj-2/sub; cwd <root>/gone/../link-out/../proj-2/x, <root>/gone/../link-sub/../x and <root>/gone/../link-sub/.. expect None. Watch each fail. Minimal fix in resolve (agent_usage.rs): while replaying the tail, after each Normal push, if fs::symlink_metadata of the path so far succeeds, replace it by fs::canonicalize of it (an error gives None, so a dangling, looping or unreadable link stays unknown); only then apply the next component, so .. pops a physical path. Keep the second resolve only if it still earns its place, and keep the conservative direction. Knowledge sync: docs/knowledge/areas/supervisor-daemon.md line 106 states exactly that rule; cite the rev25 review. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-45`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-45t",
  "role": "test",
  "deps": [
   "wg-45"
  ],
  "title": "Independently probe dot-dot replays across existing symlinks",
  "files": [
   "crates/waggledance/src/delivery.rs",
   "docs/history/wd-goal-verification/reports/wg-45t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-44t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance delivery::",
  "must_haves": {
   "truths": [
    "through the real Delivery tick, every directory case in reports/wg-43t.md and wg-44t.md reads the same after wg-45, for opencode and pi",
    "a .. in the tail that crosses an existing symlink into another project, or into the root, reads by where the kernel places it, including chains, dangling and looping links and several .. in a row",
    "a mutation that pops .. lexically in the replay as before wg-45 makes at least one probe fail",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-45 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-45 diff and truths only. Add probes through delivery for opencode and pi, plus mutations restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with trailer `cell: wg-45t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-46",
  "role": "docs",
  "deps": [
   "wg-45t"
  ],
  "title": "State the real reason a --wt-- root's own worktrees read unknown",
  "files": [
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "read_first": [
   "crates/waggledance-core/src/agent_usage.rs"
  ],
  "verify": "rg -n 'F-43t-2' docs/knowledge/areas/supervisor-daemon.md && ! rg -n 'so there is none|never strips the root.s own name' docs/knowledge/areas/supervisor-daemon.md",
  "must_haves": {
   "truths": [
    "docs/knowledge/areas/supervisor-daemon.md says a --wt-- root's own worktree reads unknown because that worktree lies outside the root, so the whole resolved path is folded at its first --wt--, which cuts inside the root's own name and lands on a path that is not the root (F-43t-2)",
    "the same text no longer says there is no second resolve: it says wg-44's resolve(resolve(cwd)) was removed because it cannot undo a pop already made, and keeps the single resolve after the fold",
    "every other statement of that knowledge entry is unchanged in meaning, and no code changes"
   ],
   "why": "rev26 independent review (2d23ac5) P3-2: the knowledge line gives the wrong cause for F-43t-2 and reads as denying the post-fold resolve that session_dir_is_local performs.",
   "out_of_scope": [
    "code changes",
    "rev26 review P3-1 (out-of-root fold through a symlink back into the root, reported as a limit)"
   ]
  },
  "action": "Read session_dir_is_local and fold_worktree in crates/waggledance-core/src/agent_usage.rs to confirm the facts, then edit only the two phrases of docs/knowledge/areas/supervisor-daemon.md line 106 named in the truths; cite the rev26 review P3-2. Run the verify. Commit with trailer `cell: wg-46`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-46t",
  "role": "test",
  "deps": [
   "wg-46"
  ],
  "title": "Independently check the --wt-- root wording against the code",
  "files": [
   "docs/history/wd-goal-verification/reports/wg-46t.md"
  ],
  "read_first": [
   "docs/knowledge/areas/supervisor-daemon.md"
  ],
  "verify": "test -s docs/history/wd-goal-verification/reports/wg-46t.md && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core agent_usage::",
  "must_haves": {
   "truths": [
    "each claim of the edited knowledge sentences about F-43t-2 and the post-fold resolve is traced to agent_usage.rs (session_dir_is_local, fold_worktree, resolve) with file:line and judged true or false",
    "a --wt-- root's own worktree is shown to read unknown by an existing passing test or a stated trace, and the report names which",
    "the report lists each wording defect with the exact sentence instead of editing the knowledge file"
   ],
   "why": "independent tester for wg-46 (tester rule).",
   "out_of_scope": [
    "code or knowledge edits",
    "real transcripts, daemon, registry, queue or Paseo"
   ]
  },
  "action": "Read the wg-46 diff and truths only. Trace each edited claim to the code, run cargo test -p waggledance-core agent_usage:: with TMPDIR=/var/tmp, write reports/wg-46t.md. No code comments. Commit with trailer `cell: wg-46t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-47",
  "role": "code",
  "deps": [
   "wg-46t"
  ],
  "title": "Keep fixture or ref-less CI evidence and replayed results from reading verified or latest",
  "files": [
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/verification.rs",
   "docs/knowledge/areas/goal-verification.md"
  ],
  "read_first": [
   ".bee/mailbox/job-1797660038415-3861129-1/report-1.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core bee_verdict && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core repository:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance verification::",
  "must_haves": {
   "truths": [
    "with request.ci.required, a CI criterion whose outcome is pass and whose evidence_ref is None, empty or bare ci: reads unverified with a CI-evidence-missing reason, also when the payload says evidence_mode fixture, carries a fixture_evidence reason and claims acceptance accepted by human; acceptance stays pending (gap 1)",
    "the live CI check passes a criterion only when the gh run at the claimed headSha is a completed success AND its workflowName or one of its job names equals the criterion's check name (case-insensitive exact); a completed-success run of another workflow at the same headSha leaves the criterion unverified; gh is called with a fixed argv and no shell (gap 5)",
    "a verdict whose generated_at is more than 300 s after its received_at is stored stale and never becomes newest, so a later honest verdict with a real timestamp still becomes latest (gap 4)",
    "a replayed duplicate event carrying accepted after a newer verdict leaves the latest row and acceptance unchanged; an older generated_at is stored stale",
    "a bee.result (legacy) row ingested after a bee.verdict row for the same request is stored stale and never becomes latest (gap 3)",
    "each new case has a test that was red before its fix; F01..F15, X1, X2 and every existing bee_verdict, bee_result, repository and verification test stays green with no change to its assertions",
    "docs/knowledge/areas/goal-verification.md states the four rules and cites this rev"
   ],
   "why": "owner request improve-261219-wd02-fixture-evidence-boundary-v1 (run-249af8c37dfe9446): fixture CI data must never upgrade to verified, F01 positive needs real CI at the same SHA cross-checked against the runner, replayed results never overwrite a newer one; the gather digest and a leader re-read found gaps 1, 3, 4, 5 with no test pinning them.",
   "out_of_scope": [
    "the legacy pure evaluator's legacy_verdict in the ingest response (stored value is already unverified; reported as a limit)",
    "empty event_id dedup collapse (reported as a limit)",
    "a production trusted human-decision source",
    "real gh calls, real CI, real daemon, registry, queue or the Bee repo",
    "schema migrations beyond what stale already stores"
   ]
  },
  "action": "Red first, in unit tests of bee_verdict.rs, repository.rs and verification.rs: (a) required CI, CI criterion pass with evidence_ref None / \"\" / \"ci:\", payload evidence_mode fixture, reasons [{code: fixture_evidence}], acceptance {state: accepted, by: human} -> unverified, acceptance pending; (c) a fake gh output at the right headSha, completed success, workflowName other and no matching job -> unverified; matching workflowName or job name -> passes; (d) ingest a newer verdict, then replay the older event carrying accepted -> latest and acceptance unchanged; a verdict with generated_at far in the future then an honest one -> the honest one is latest; (e) a different-content bee.result after a verdict -> latest is the verdict. Watch each fail. Minimal fixes: bee_verdict.rs ci_reasons adds an evidence-missing reason for a pass without a well-formed ref; CiCheck learns the expected check name and gh_run_check asks gh for --json headSha,status,conclusion,workflowName,jobs and matches the name (split the JSON parse into a pure fn so tests feed it fake output, no real gh); repository.rs insert_verdict_result marks a generated_at more than 300 s past received_at stale and excludes it from newest; insert_run_result stores a legacy row stale when a verdict row exists for the request. Knowledge sync goal-verification.md. TMPDIR=/var/tmp. No code comments. Commit with `git commit -- <paths>` and trailer `cell: wg-47`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-47t",
  "role": "test",
  "deps": [
   "wg-47"
  ],
  "title": "Independently probe fixture CI evidence and replay ordering after wg-47",
  "files": [
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/tests/bee_verdict_fixtures.rs",
   "docs/history/wd-goal-verification/reports/wg-47t.md"
  ],
  "read_first": [],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --test bee_verdict_fixtures && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance verification::",
  "must_haves": {
   "truths": [
    "through ingest on a temporary DB, a fixture-mode verdict with a ref-less or fixture-id CI pass never reads verified or accepted, whatever its payload claims",
    "a run of another workflow at the right headSha never satisfies a required check; a matching one does (positive control)",
    "replay orders: duplicate-with-accepted after newer, older generated_at, far-future generated_at then honest, legacy after verdict; latest is always the newest honest verdict",
    "a mutation that undoes each wg-47 fix makes at least one probe fail; F01..F15, X1, X2 stay green",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-47 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real gh, CI, daemon, registry, queue or the Bee repo"
   ]
  },
  "action": "Read the wg-47 diff and truths only. Add probes in verification.rs tests and bee_verdict_fixtures.rs, plus one mutation per fix restored by git checkout. TMPDIR=/var/tmp. No code comments. Commit with `git commit -- <paths>` and trailer `cell: wg-47t`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-48",
  "role": "code",
  "deps": [
   "wg-47t"
  ],
  "decisions": [
   "1a0d17d3-9ffd-4cc7-a301-fabc40113ada"
  ],
  "title": "Require a ci ref for required CI and close the junk-timestamp and skipped-job holes",
  "files": [
   "crates/waggledance-core/src/bee_verdict.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance/src/verification.rs",
   "docs/knowledge/areas/goal-verification.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-47t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core bee_verdict && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core repository:: && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance verification::",
  "must_haves": {
   "truths": [
    "with required CI, a CI criterion whose pass rests on any ref other than ci:<run>@<sha> (a bee-test-record, a review ref, any non-ci scheme) reads unverified with ci_missing, whatever its executor (wg-47t D2)",
    "a verdict whose generated_at does not parse as RFC3339 with an offset (\"zzzz\", \"9999-12-31\", \"9999-12-31T00:00:00\") is stored stale and never becomes newest, so a later honest verdict becomes latest (wg-47t D1)",
    "the future-skew rule compares at sub-second precision: a generated_at 300.1 s after received_at is stale, 299.9 s is not (wg-47t D3)",
    "a check name matched through a job counts only when that job's own conclusion is success; a skipped, cancelled or failed job of that name does not pass (wg-47t D4)",
    "each new case has a test that was red before its fix; every wg47t probe, F01..F15, X1, X2 and every existing test stays green with no change to its assertions",
    "docs/knowledge/areas/goal-verification.md states the four tightened rules and cites wg-47t"
   ],
   "why": "wg-47t (7f01d19) found D1 junk generated_at hides honest verdicts and D2 a non-ci ref meets required CI, both against the owner's WD-02 boundary (real CI at the same SHA only; replays never hide a newer result), plus D3 whole-second skew and D4 a skipped job passing.",
   "out_of_scope": [
    "legacy_verdict in the ingest response, empty event_id dedup collapse, a trusted human-decision source (reported limits)",
    "real gh, CI, daemon, registry, queue or the Bee repo",
    "schema migrations"
   ]
  },
  "action": "Red first, one test per defect using the exact repros in reports/wg-47t.md (D1 through ingest with engine_with_request; D2 with engine_with_required_ci and evidence_ref bee-test-record:.bee/tests/c1.json#<sha>, executors ci:github and bee-test; D3 at store level with received_at 2026-12-18T00:00:00.900Z; D4 on ci_run_accepted with the skipped-job JSON). Watch each fail. Minimal fixes: bee_verdict.rs ci_reasons treats a pass whose ref is not ci:<run>@<sha> as ci_missing; repository.rs stores a generated_at that does not parse as stale (and keeps it out of newest) and compares skew as a Duration > 300 s; verification.rs ci_run_accepted needs the matched job's conclusion success (a workflowName match keeps the run conclusion). Knowledge sync. TMPDIR=/var/tmp. No code comments. Commit with `git commit -- <paths>` and trailer `cell: wg-48`. When you cap, pass --deviation."
 },
 {
  "feature": "wd-goal-verification",
  "lane": "standard",
  "affects_skills": [],
  "affects_specs": [],
  "id": "wg-48t",
  "role": "test",
  "deps": [
   "wg-48"
  ],
  "decisions": [
   "1a0d17d3-9ffd-4cc7-a301-fabc40113ada"
  ],
  "title": "Independently probe the tightened CI ref, timestamp and job rules after wg-48",
  "files": [
   "crates/waggledance/src/verification.rs",
   "crates/waggledance-core/tests/bee_verdict_fixtures.rs",
   "docs/history/wd-goal-verification/reports/wg-48t.md"
  ],
  "read_first": [
   "docs/history/wd-goal-verification/reports/wg-47t.md"
  ],
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo fmt --all --check && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance-core -p waggledance --all-targets -- -D warnings && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance-core --test bee_verdict_fixtures && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance verification::",
  "must_haves": {
   "truths": [
    "through ingest, required CI is never met by any non-ci ref scheme the resolver knows, for every executor; a real ci ref the fake check accepts still verifies (positive control)",
    "no generated_at spelling (junk, date only, no offset, offset +07:00, lowercase t/z, leap second, empty) lets a row hide a later honest verdict; a valid offset spelling inside the skew is not stale",
    "skew boundaries at sub-second precision and with non-UTC offsets read as the rule says",
    "a job-name match with job conclusion skipped, cancelled, failure, null or missing does not pass; success does",
    "a mutation undoing each wg-48 fix makes at least one probe fail; F01..F15, X1, X2 and the wg47t probes stay green",
    "the report lists each defect with an exact repro instead of a failing or ignored test"
   ],
   "why": "independent tester for wg-48 (tester rule).",
   "out_of_scope": [
    "production code changes",
    "real gh, CI, daemon, registry, queue or the Bee repo"
   ]
  },
  "action": "Read the wg-48 diff and truths only. Add probes in verification.rs tests and bee_verdict_fixtures.rs, plus one mutation per fix restored by git checkout or a byte copy. TMPDIR=/var/tmp. No code comments. Commit with `git commit -- <paths>` and trailer `cell: wg-48t`. When you cap, pass --deviation."
 }
]
```

## Open Questions

- The exact Bee verb that prints `bee.result/v1`. Asked Beehive in run-2195b05b07c8d2d4. WD keeps the argv in one const until then.
- Which call the assistant's 23:30 schedule makes. WD-11 offers a CLI verb and an MCP tool.

## Owner gates

- Push a branch so `ci` runs at a known SHA (WD-06). Without it CI stays "not run".
- Choose the `safe_mode_pilot` projects (WD-03).
- Turn on blocking per project after record-only comparison (D14).
- UAT of the merged result.

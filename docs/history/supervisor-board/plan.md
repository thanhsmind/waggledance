# supervisor-board — plan

Lane standard, one slice. The data shape comes first (sb-1: the store reads and the
`answered_at` mark). It feeds two independent fronts, the task verbs (sb-3) and the
board verb (sb-4). W1's env (sb-2) touches files no other cell touches. Two test
cells verify the code cells with no shared context: sb-5 covers sb-1 and sb-2, sb-6
covers sb-3 and sb-4. One test cell per pair of cells, not per cell: the pairs share
one store contract, so one fresh tester per pair reads each contract once. Docs
(sb-7) land after the code; a parity checker (sb-8) closes.

architect skipped: the contract is fixed by the beehive spec-drop, and the only open
shape (where asks come from) is settled in CONTEXT D6–D8 against the existing tables.
statechart skipped: no new event-order flow. The answer mark is a single idempotent
stamp.

## Throughput checkpoint

- Blocking first steps: sb-1 (store shape). sb-2 starts at once beside it.
- Independent workstreams: sb-2 (paseo.rs, delivery.rs) ∥ sb-1 (core); then sb-3
  (mcp.rs) ∥ sb-4 (board.rs, cli.rs, main.rs).
- Shared mutable state: `registry.db` inbox gets one new column with a single writer
  (the task verbs). The board only reads.
- Smallest safe decomposition: four code cells, two testers, one docs cell and one
  checker.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | Every leader start builds its argv in `paseo::run_args` | read | crates/waggledance/src/paseo.rs:400 | `pub fn run_args(spec: &RunSpec) -> Vec<String> {` |
| 1b | Delivery builds the leader spec at one site | read | crates/waggledance/src/delivery.rs:710 | `let spec = start.spec(&prompt);` |
| 2 | Paseo 0.19.1 `run` takes `--env <key=value>` | ran | `paseo run --help` | `--env <key=value>                 Set environment variable(s) for the agent` |
| 3 | The Paseo agent record carries labels with `waggledance.role` and `waggledance.run` | ran | `~/.paseo/agents/home-thanhsmind-Projects-goglbe-waggledance/7a52217f-….json` | `{'waggledance.role': 'leader', 'waggledance.project': 'waggledance', 'waggledance.run': 'run-0257747d43a5a2e7'}` |
| 4 | `waggledance task` refuses a corr without a `tasks` row | read | crates/waggledance/src/mcp.rs:1816 | `Ok(None) => return tool_error(id, &format!("unknown task {corr}")),` |
| 5 | Only a wd hand-off inserts a `tasks` row | read | crates/waggledance/src/mcp.rs:1737 | `let hand_off = request_id.filter(\|r\| caller == Some(paseo::WD_CALLER) && !r.contains(':'));` |
| 6 | Mail needs a runs row for the corr, not a task row | read | crates/waggledance/src/mail.rs:157 | `let project = engine.project_for_corr(corr)?;` |

## Cells

```json
[
 {"id":"sb-1","feature":"supervisor-board","title":"Give the inbox an answered mark and the store the board's reads","lane":"standard","role":"code","deps":[],
  "files":["crates/waggledance-core/src/repository.rs","crates/waggledance-core/src/engine.rs","crates/waggledance-core/src/domain.rs","crates/waggledance/src/mcp.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Per CONTEXT D5, D6, D7 of docs/history/supervisor-board/CONTEXT.md. (1) repository.rs: migration 20 adds `answered_at TEXT` to `inbox` and backfills `answered_at = created_at` for rows of kind 'question' whose corr's task row has state 'closed', or whose corr family (runs with request_id = corr or starting corr||':') has a run created after the row's created_at; add the column to SCHEMA and bump SCHEMA_VERSION to 20, following the migrate-from-older-version test pattern. (2) New store fns, each with an Engine wrapper: `list_open_runs()` — every run with status in ('queued','working','blocked') across projects, newest first (created_at DESC, rowid DESC), returning the existing Run type with request_id, caller and follow_up_of available; `unanswered_questions()` — inbox rows kind='question', answered_at IS NULL, excluding rows whose corr has a tasks row in state 'closed', oldest first, each {seq, corr, project_id, body, created_at}; `answer_questions(corr, at) -> usize` stamps answered_at on that corr's unanswered question rows and returns the count; `open_permission_requests()` — permission_requests rows with answered_at and closed_at both NULL across corrs, with req_id, corr, leader_id, tool, description, seen_at; `runs_for_corr(corr)` — runs whose request_id is corr or starts with corr||':', newest first. Put plain row types in domain.rs. (3) mcp.rs: make `task_summary` `pub(crate)` and change nothing else there. Tests: migration from v19 keeps rows and backfills only the closed-task and later-run cases; answer_questions is idempotent (second call returns 0); unanswered_questions skips closed-task corrs; list_open_runs leaves out done/lost rows. No code comments.",
  "verify":"cargo test --profile fast -p waggledance-core",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/knowledge/patterns/wd-direct-leader.md","crates/waggledance-core/src/repository.rs"],
  "must_haves":{"truths":["a v19 registry opens as v20 with every inbox row kept","a question answered by a later run in its corr family is backfilled answered","answer_questions on an answered corr returns 0"],"artifacts":[{"path":"crates/waggledance-core/src/repository.rs","substantive":"migration 20 and five store fns"}],"key_links":[],"prohibitions":["No code comments","No change to mcp.rs beyond task_summary visibility"],"open_choices":[]}},
 {"id":"sb-2","feature":"supervisor-board","title":"Start every leader with its role, run and corr in its environment","lane":"standard","role":"code","deps":[],
  "files":["crates/waggledance/src/paseo.rs","crates/waggledance/src/delivery.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Per CONTEXT D1. Add `env: Vec<String>` (each `KEY=value`) to `Start`'s spec output `RunSpec`, and have `run_args` push `--env <entry>` for each entry, after the labels and before the provider/mode/thinking flags. Add a pure fn `leader_env(run_id: &str, request_id: Option<&str>) -> Vec<String>` returning `WAGGLEDANCE_ROLE=leader`, `WAGGLEDANCE_RUN_ID=<run_id>` and, when request_id is Some and non-empty, `WAGGLEDANCE_CORR=<request_id up to its first ':'>`. Make `Start::spec` take the env (or set it on the spec right after) so the one delivery call site (delivery.rs, `start.spec(&prompt)`) passes `leader_env(&run.id, run.request_id.as_deref())`; every leader start (new, follow-up fresh leader, handoff successor) goes through that site — confirm it and name any other `RunSpec` builder you find. Update the existing run_args tests and add: argv carries the three --env pairs; a request id `t-abc:2` yields `WAGGLEDANCE_CORR=t-abc`; no request id yields no CORR entry. No code comments.",
  "verify":"cargo test --profile fast -p waggledance paseo:: && cargo test --profile fast -p waggledance delivery::",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/knowledge/patterns/paseo-leader-dispatch.md"],
  "must_haves":{"truths":["paseo run argv for a leader carries --env WAGGLEDANCE_ROLE=leader","the corr env drops the :<n> suffix"],"artifacts":[{"path":"crates/waggledance/src/paseo.rs","substantive":"leader_env and --env argv"}],"key_links":[],"prohibitions":["No code comments"],"open_choices":[]}},
 {"id":"sb-3","feature":"supervisor-board","title":"Let waggledance task answer a corr that has no wd task","lane":"standard","role":"code","deps":["sb-1"],
  "files":["crates/waggledance/src/mcp.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Per CONTEXT D7, D8. In `task_action` (crates/waggledance/src/mcp.rs): (1) after a successful reply, redo or accept on any corr, call `engine.answer_questions(corr, now)`; a failure there is a warning, never an error. (2) When `get_task(corr)` is Ok(None), resolve `engine.runs_for_corr(corr)`; empty -> keep the `unknown task {corr}` error but say `no task or run for corr {corr}`. Otherwise: reply/redo dispatch through `dispatch_to_leader` in the newest run's project with request_id `<corr>:<n>` (same duplicate loop), caller = the root run's caller (the run whose request_id == corr, else the oldest of the family), follow_up_of = Some(newest run id), body with the same Reply/Redo prefix and no wd_task wrapping; accept answers the questions and returns structuredContent {corr, closed:false, archived:false, answered:<n>} with text saying no wd task exists so nothing closed and the idle sweep archives the leader; allow/deny take the leader from the newest family run whose pane is `paseo:<id>` (not `paseo:pending`), error `corr {corr} has no leader yet` when none; req_id = the arg, else the newest of `paseo.permits()` whose agent id is that leader, error when none; then `paseo.permit(...)`, and `answer_permission_request` only when a row exists (ignore a zero-row update). The wd path (task row present) keeps its behaviour; only (1) is added to it. Tests with the in-file fake Paseo: reply on a non-task corr queues `<corr>:1` with follow_up_of the newest run and the root caller; accept on a non-task corr returns closed:false and stamps the question answered; allow on a non-task corr permits the leader's pending request; reply on a wd corr stamps its questions answered. No code comments.",
  "verify":"cargo test --profile fast -p waggledance mcp::",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/knowledge/patterns/wd-direct-leader.md","docs/knowledge/patterns/paseo-leader-dispatch.md"],
  "must_haves":{"truths":["waggledance task <corr> reply works for a corr with runs but no tasks row","reply, redo and accept stamp the corr's questions answered"],"artifacts":[{"path":"crates/waggledance/src/mcp.rs","substantive":"non-task branch in task_action"}],"key_links":[],"prohibitions":["No code comments","wd task behaviour unchanged apart from the answer stamp"],"open_choices":[]}},
 {"id":"sb-4","feature":"supervisor-board","title":"Add waggledance board, the supervisor's one read","lane":"standard","role":"code","deps":["sb-1"],
  "files":["crates/waggledance/src/board.rs","crates/waggledance/src/cli.rs","crates/waggledance/src/main.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Per CONTEXT D2-D6, D9. New `crates/waggledance/src/board.rs` and a `Command::Board { json: bool, cwd: Option<PathBuf>, agent_id: Option<String> }` (`waggledance board [--json] [--cwd <path>] [--agent-id <id>]`) wired in cli.rs and `mod board;` in main.rs. It opens the registry with `SqliteStore::open(&registry_db_path())` the way agent_cli.rs's intake list does — never through MCP, the daemon or the paseo CLI. Output JSON exactly: {role, project_id, run_id, requests:[{corr, run_id, project_id, summary, status, updated_at}], asks:[{id, corr, run_id, project_id, kind, summary, req_id, sent_at, answer_with}]}. Role: agent id = --agent-id else $PASEO_AGENT_ID; leader when env WAGGLEDANCE_ROLE=leader, or a run's pane_id is `paseo:<agent id>`, or `<paseo_home>/agents/*/<agent id>.json` (use paseo::paseo_home and read the file read-only, like paseo::record_mode) has labels[\"waggledance.role\"]==\"leader\"; run_id = newest run on that pane, else WAGGLEDANCE_RUN_ID, else labels[\"waggledance.run\"]; null for a supervisor. project_id: canonicalize --cwd (default current dir); when an ancestor holds a `.git` FILE whose `gitdir:` points into `<main>/.git/worktrees/<name>`, use `<main>` plus the relative remainder; then the longest registered project root (canonicalized) that is a prefix; null when none. requests: engine.list_open_runs() minus paseo::is_steer(task) rows; corr = request_id up to its first ':' (null when none); summary = crate::mcp::task_summary(task). asks: (a) unanswered_questions -> id `q-<seq>`, kind question, summary = first non-empty body line cut to 200 chars, run_id = newest run of the corr family, req_id null, answer_with `waggledance task <corr> reply --text \"<answer>\"`; (b) open_permission_requests -> id `p-<req_id>`, kind permission, summary `<tool>: <description>`, req_id set, answer_with `waggledance task <corr> allow --req-id <req_id>`; (c) every open run with status blocked whose corr has no (b) row -> id `b-<run_id>`, kind permission, req_id null, answer_with `waggledance task <corr> allow`, summary `leader waits on a permission: <task summary>`; skip a blocked run with no request id. asks sorted by sent_at ascending. Plain form without --json: a short readable block (role and project line, a Requests section, an Asks section with each answer line). Exit 0 always when the registry opens; an unreadable registry exits 1 with the error. Unit-test the pure parts: worktree .git file mapping to the main root, longest-root match, corr stripping, ask building from fixture rows, role from a temp PASEO_HOME agent record. No code comments.",
  "verify":"cargo test --profile fast -p waggledance board::",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/knowledge/patterns/paseo-leader-dispatch.md","crates/waggledance/src/agent_cli.rs","crates/waggledance/src/cli.rs"],
  "must_haves":{"truths":["waggledance board --json prints the W2 shape","a linked worktree cwd maps to its main project","a session whose Paseo record carries waggledance.role=leader reads leader"],"artifacts":[{"path":"crates/waggledance/src/board.rs","substantive":"the board verb"}],"key_links":[],"prohibitions":["No code comments","No paseo CLI call, no MCP, no daemon dependency"],"open_choices":[]}},
 {"id":"sb-5","feature":"supervisor-board","title":"Independently test the inbox mark, the store reads and the leader env","lane":"standard","role":"test","deps":["sb-1","sb-2"],
  "files":["crates/waggledance-core/src/repository.rs","crates/waggledance/src/paseo.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Read CONTEXT D1, D5-D7, then sb-1's and sb-2's diffs (git log for cell: sb-1 / sb-2). Verify each must_have against the code and add the tests sb-1/sb-2 lack: backfill leaves an unanswered question with no later run untouched; list_open_runs newest-first order; open_permission_requests skips answered and closed rows; leader_env with an empty request id yields no CORR entry; the --env flags sit before `--` in run_args. Run the verify command; report PASS/FAIL per must_have with file:line. Fix only tests, never production code — report a production defect instead. No code comments.",
  "verify":"cargo test --profile fast -p waggledance-core && cargo test --profile fast -p waggledance paseo::",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/history/supervisor-board/plan.md"],
  "must_haves":{"truths":["each sb-1 and sb-2 must_have has a passing test"],"artifacts":[],"key_links":[],"prohibitions":["No production code edits","No code comments"],"open_choices":[]}},
 {"id":"sb-6","feature":"supervisor-board","title":"Independently test the task verbs and the board","lane":"standard","role":"test","deps":["sb-3","sb-4"],
  "files":["crates/waggledance/src/mcp.rs","crates/waggledance/src/board.rs"],
  "affects_skills":[],"affects_specs":[],
  "action":"Read CONTEXT D2-D9, then sb-3's and sb-4's diffs. Verify each must_have and add the tests they lack: redo on a non-task corr; deny on a non-task corr with an explicit req_id; a non-task corr with no runs errors; board asks drop a question after answer_questions; board leaves a steer run out of requests; a blocked run with a tracked permission_requests row gives one ask, not two; env WAGGLEDANCE_ROLE=leader alone makes role leader. Then build `cargo build --profile fast -p waggledance --message-format=json`, take the executable path from the compiler-artifact line, and run `<path> board --json` and `<path> board` against the real registry; paste both outputs (trimmed) and check the JSON keys match the W2 shape exactly. Report PASS/FAIL per must_have with file:line. Fix only tests. No code comments.",
  "verify":"cargo test --profile fast -p waggledance mcp:: && cargo test --profile fast -p waggledance board::",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/history/supervisor-board/plan.md"],
  "must_haves":{"truths":["each sb-3 and sb-4 must_have has a passing test","the built binary prints the W2 JSON keys"],"artifacts":[],"key_links":[],"prohibitions":["No production code edits","No code comments"],"open_choices":[]}},
 {"id":"sb-7","feature":"supervisor-board","title":"Record the board, the role env and the supervisor role in the knowledge and the skill","lane":"standard","role":"docs","deps":["sb-3","sb-4"],
  "files":["docs/knowledge/patterns/supervisor-board.md","docs/knowledge/patterns/wd-direct-leader.md","docs/knowledge/patterns/paseo-leader-dispatch.md","docs/knowledge/index.md","docs/waggledance-supervisor-skill-template.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Per CONTEXT D1-D10. (1) New concept docs/knowledge/patterns/supervisor-board.md (copy the frontmatter shape of wd-direct-leader.md; id supervisor-board, areas [orchestration], sources the CONTEXT and plan): the role env, the board verb and its JSON, the three role sources, project_id mapping, requests, the two ask kinds and their three sources, answer_with lines, the answered mark, and Pointers to board.rs, mcp.rs task_action, paseo.rs leader_env/run_args, repository.rs migration 20. (2) wd-direct-leader.md: in Follow-up commands, add that a corr with no task row is served through its runs (D8) and that reply/redo/accept stamp answered_at; in The inbox, add answered_at. (3) paseo-leader-dispatch.md: in Delivery, the `paseo run` line gains the --env pairs (D1). (4) index.md: list the new concept. (5) Rewrite docs/waggledance-supervisor-skill-template.md per D10: keep frontmatter name waggledance-supervisor; the description says it is the standing role of every human-opened session (also loads on `[waggledance steer]`); body: the role (route, check, report, relay — never edit source, claim cells or run gates; work for this same repo goes to its own leader too); session start and after /clear: run `waggledance board` and report from it; routing: the three tiers, the mode gate (relay/execute), steer notes, `waggledance state`/`dispatch` CLI-first with MCP fallback, request ids; relay: each ask's answer_with line, sending the human's answer back with `waggledance task`; plain questions answered with read-only reads (`waggledance board`, `state`, `runs`, `await`); a leader session (role leader on the board) does not take this role. Keep the existing still-true routing detail, cut what the new role contradicts. Write through bee-technical-writing rules; no bee jargon the human does not need.",
  "verify":".bee/bin/bee knowledge check",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md","docs/knowledge/patterns/wd-direct-leader.md","docs/waggledance-supervisor-skill-template.md"],
  "must_haves":{"truths":["the template tells a human-opened session to read waggledance board at start and after /clear","the concept names question and permission as the kinds that wait on the human"],"artifacts":[{"path":"docs/knowledge/patterns/supervisor-board.md","substantive":"new concept"},{"path":"docs/waggledance-supervisor-skill-template.md","substantive":"rewritten role"}],"key_links":[],"prohibitions":["No code edits"],"open_choices":[]}},
 {"id":"sb-8","feature":"supervisor-board","title":"Check the docs against the code","lane":"standard","role":"test","deps":["sb-7"],
  "files":["docs/knowledge/patterns/supervisor-board.md","docs/waggledance-supervisor-skill-template.md"],
  "affects_skills":[],"affects_specs":[],
  "action":"Read-only parity check: every claim in docs/knowledge/patterns/supervisor-board.md and the changed passages of wd-direct-leader.md, paseo-leader-dispatch.md and docs/waggledance-supervisor-skill-template.md against board.rs, mcp.rs, paseo.rs and repository.rs; every command line in the template exists (`waggledance <verb> --help`). Run `.bee/bin/bee knowledge check` and the doctor/setup tests that embed the template (`cargo test --profile fast -p waggledance doctor:: setup::`). Report PASS/FAIL per claim with file:line.",
  "verify":".bee/bin/bee knowledge check",
  "decisions":[],
  "read_first":["docs/history/supervisor-board/CONTEXT.md"],
  "must_haves":{"truths":["each doc claim has a code anchor"],"artifacts":[],"key_links":[],"prohibitions":["No edits"],"open_choices":[]}}
]
```

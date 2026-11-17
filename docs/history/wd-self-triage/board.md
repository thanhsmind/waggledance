# wd-self-triage — board cleanup, 2026-11-17

Applied with the taskboard CLI to every `wd:` Backlog task of BEEHIVE, WAGGLE, ANPGOGLBE and ABLOG, from each project leader's own triage (beehive mail seq 133, commit df30cfc21; anphabe-goglbe commit bd149302; a-blog commit 5a88849; waggledance `triage.md`). 172 of 172 board calls returned ok.

Outcomes: build 33, done 3, drop 25, owner 1, park 24 — 86 tasks.

Build items stay in Backlog rather than To do, so the board does not wake an agent for each at once; the project leader schedules them from its own bee backlog. beehive has no agent member on the board, so its build items stay with wd.

Kept for the owner: **BEEHIVE-304** (p-cf66d519) — paid model calls for skill evals. Question, options (a) one capped manual run, no CI / (b) keep parked; beehive recommends (a).

| Task | Assignee | Outcome | Board action | Reason |
|------|----------|---------|--------------|--------|
| WAGGLE-270 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Check first whether leader-run-truth (eb73ab6) closed it; drop as done if so |
| WAGGLE-269 | waggledance | park | closed (done) with comment | Observer dry-run idea |
| WAGGLE-264 | waggledance | park | closed (done) with comment | Optional grouping manifest, no current need |
| WAGGLE-262 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: stale blocked notices are not dropped |
| WAGGLE-259 | waggledance | park | closed (done) with comment | Paseo-only feature while Paseo removal is pending |
| WAGGLE-258 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: dispatched panes are not reclaimed |
| WAGGLE-254 | waggledance | drop | closed (done) with comment | Superseded by leader-per-task D1: each dispatch gets its own leader, runs of a project go in parallel |
| WAGGLE-253 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: board-run panes stay open after done; its feature brief stays |
| WAGGLE-271 | waggledance | park | closed (done) with comment | bee work-record drift; belongs with bee's own work-record design |
| WAGGLE-298 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: clippy -D warnings red on main (needless_borrow, 2026-11-05) — a red base blocks every merge |
| WAGGLE-268 | waggledance | park | closed (done) with comment | Desktop crate build proof, no desktop release planned |
| WAGGLE-267 | waggledance | park | closed (done) with comment | Windows CI parse, no Windows user waiting |
| WAGGLE-297 | waggledance | park | closed (done) with comment | Supervisor-seat digest; wd-direct-leader replaced the seat's path |
| WAGGLE-265 | waggledance | drop | closed (done) with comment | bee's own CLI, owned by beehive; re-check showed the four-flag form works, only refusal wording left |
| WAGGLE-296 | waggledance | done | closed (done) with comment | commands.test now runs cargo clippy and cargo test for this workspace (bee config get --key commands.test) |
| WAGGLE-263 | waggledance | drop | closed (done) with comment | Duplicate of p-ebd4ce69 |
| WAGGLE-295 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: herding.agents spawn conditions not honoured; DONE WHEN unmet |
| WAGGLE-260 | waggledance | done | closed (done) with comment | 'database is locked' fixed by registry-db-lock, merge fc0bd6a |
| WAGGLE-294 | waggledance | drop | closed (done) with comment | Duplicate of p-ebd4ce69 |
| WAGGLE-293 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: a pasted but unsubmitted task reads healthy |
| WAGGLE-292 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: doctor rewrites key order in the user's ~/.claude.json |
| WAGGLE-291 | waggledance | park | closed (done) with comment | Discovery-sized (a cockpit repository), no locked decisions |
| WAGGLE-257 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: CLAUDE.md still says the binary is at target/fast/waggledance; AGENTS.md was corrected |
| WAGGLE-256 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live: await still infers done from screen stability |
| WAGGLE-290 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live defect in the observer escalation path |
| WAGGLE-255 | waggledance | build | stays Backlog, assignee = project agent, triage note appended | Live defect in the observer tick |
| ANPGOGLBE-317 | anphabe-goglbe | build | stays Backlog, assignee = project agent, triage note appended | Đang làm trong nhánh mcp-user-token; anh đã chốt hai ý hôm 10/11, sẽ lên cùng lần deploy sb-proxy |
| ANPGOGLBE-253 | anphabe-goglbe | park | closed (done) with comment | utm_content của lead chưa có mã quảng cáo nên nối lúc này ra toàn số 0; mở lại khi 80% lead từ quảng cáo có mã quảng cáo trong 4 tuần |
| ANPGOGLBE-252 | anphabe-goglbe | drop | closed (done) with comment | Không cần code: báo cáo đã gọi các số đó là chuyển đổi trên nền tảng, không phải lead (quyết định D1) |
| ANPGOGLBE-251 | anphabe-goglbe | park | closed (done) with comment | Việc cỡ L cần token Marketing API của Facebook; dòng tuần đã đủ xem xu hướng; mở lại khi có kết nối API |
| BEEHIVE-343 | wd | park | closed (done) with comment | The CoS is empty and the rewrite is large; wait for usage data that names the most-used concepts first. |
| BEEHIVE-338 | wd | park | closed (done) with comment | Waits on the cut template; cutting twice costs double. |
| BEEHIVE-323 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: the opencode 2.x loader rejects the 1.x guard, so 2.x runs with no write guard. |
| BEEHIVE-322 | wd | park | closed (done) with comment | The small lane already caps at 3 files; no real split of a 3-path standard request is recorded yet. |
| BEEHIVE-312 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: references name ui audit and ui schema that the core contract does not list. |
| BEEHIVE-269 | wd | park | closed (done) with comment | No project has asked to edit a role prompt yet. |
| BEEHIVE-268 | wd | park | closed (done) with comment | The agent-works board already shows every project; shape only if a gap against it is named. |
| BEEHIVE-267 | wd | park | closed (done) with comment | Large concurrency change; the path-overlap fix already removed most false blocks. |
| BEEHIVE-305 | wd | drop | closed (done) with comment | Fixed: the doc-deferral door now diffs against a baseline, so old lines never block a close. |
| BEEHIVE-266 | wd | drop | closed (done) with comment | Fixed: start-feature refuses only on a real path overlap. |
| BEEHIVE-265 | wd | park | closed (done) with comment | Named limit, pinned by a probe; never hit in real work. |
| BEEHIVE-264 | wd | build | stays Backlog, assignee = project agent, triage note appended | Code half shipped; one line in the swarming skill about the env check remains. |
| BEEHIVE-263 | wd | drop | closed (done) with comment | Fixed: the refusal now names the real missing flag. |
| BEEHIVE-262 | wd | drop | closed (done) with comment | Leader decision: keep uat_stop close; the owner directs each lead himself and a merge to main is local and revertible. |
| BEEHIVE-302 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: wave entries do not name the re-print command. |
| BEEHIVE-303 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: the guard still blocks the leader's own live proof in a worktree. |
| BEEHIVE-261 | wd | drop | closed (done) with comment | Fixed: the worker prompt now renders the Advisor line. |
| BEEHIVE-301 | wd | drop | closed (done) with comment | Precision half shipped (term cut, 50-candidate cap); the one-verdict-per-call rest is folded into BEEHIVE-288. |
| BEEHIVE-300 | wd | drop | closed (done) with comment | Fixed: the loop is gone, and clippy runs in the test chain and CI. |
| BEEHIVE-259 | wd | drop | closed (done) with comment | The week's inputs are stale; a fresh self-improvement run is a new item. |
| BEEHIVE-258 | wd | drop | closed (done) with comment | Fixed: slots take a description and the preamble shows it. |
| BEEHIVE-257 | wd | drop | closed (done) with comment | Fixed: worktree merge reads the lane uat approval. |
| BEEHIVE-299 | wd | drop | closed (done) with comment | The pi workers widget is no longer in the tree. |
| BEEHIVE-256 | wd | drop | closed (done) with comment | Fixed: git add of a frozen plan is allowed, edits stay refused, with a test. |
| BEEHIVE-255 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: the fake backend still compiles into the shipped binary. |
| BEEHIVE-254 | wd | drop | closed (done) with comment | Fixed: bee state handoff dismiss clears a pause handoff. |
| BEEHIVE-253 | wd | build | stays Backlog, assignee = project agent, triage note appended | Partly live: code owns the cap, but one README still says four slots and no test pins the refusal. |
| BEEHIVE-298 | wd | park | closed (done) with comment | Not seen again since 2026-08-19; reopen on the next recurrence. |
| BEEHIVE-252 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: worker rows are never retired. |
| BEEHIVE-251 | wd | drop | closed (done) with comment | Fixed: herding run now flags a done report with no cap and prints the remedy. |
| BEEHIVE-297 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: nothing enforces read-only for the research class. |
| BEEHIVE-250 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live; leader picks the cheap fix: keep the rule, make the refusal say how to rewrite. |
| BEEHIVE-296 | wd | build | stays Backlog, assignee = project agent, triage note appended | Partly live: derivation handles both shapes; the CI pin still differs from local. |
| BEEHIVE-249 | wd | drop | closed (done) with comment | Fixed: spawn_failed prints the exact unwind commands. |
| BEEHIVE-295 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: no test walks the command list against the docs. |
| BEEHIVE-248 | wd | park | closed (done) with comment | No one runs pi on Windows yet. |
| BEEHIVE-294 | wd | park | closed (done) with comment | The pane-tail half shipped; the preflight waits on a real silent rejection. |
| BEEHIVE-247 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: cancel tests still use the no-op tree. |
| BEEHIVE-246 | wd | drop | closed (done) with comment | Shipped in 2.15.0 as herding.agents with named slots. |
| BEEHIVE-293 | wd | park | closed (done) with comment | The plan-gate labels need more data before a cap-time layer. |
| BEEHIVE-245 | wd | drop | closed (done) with comment | Fixed: the derivation reads the new shape; rest lives in BEEHIVE-296. |
| BEEHIVE-292 | wd | drop | closed (done) with comment | Shipped: the herding dispatch role skips a candidate with an uncheckable finish condition. |
| BEEHIVE-291 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: the second registry example still exits 1. |
| BEEHIVE-244 | wd | drop | closed (done) with comment | Shipped: the plan gate refuses guessed rows; the cap-time layer is BEEHIVE-293. |
| BEEHIVE-287 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: the guard ignores models cli slots when team exists. |
| BEEHIVE-286 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: retry still types twice and focus can still move. |
| BEEHIVE-285 | wd | park | closed (done) with comment | No wrong dispatch by a worker seen in real work. |
| BEEHIVE-242 | wd | park | closed (done) with comment | Adds a second model to every review; no review miss yet points to it. |
| BEEHIVE-283 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: the signal has no input; the leader picks retiring it. |
| BEEHIVE-284 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: no CoS check at add time; ship it as a warning. |
| BEEHIVE-308 | wd | park | closed (done) with comment | Too few briefs carry sources to check yet. |
| BEEHIVE-289 | wd | drop | closed (done) with comment | Fixed: prepare reads the cell's tier and reports tier_source cell. |
| BEEHIVE-290 | wd | build | stays Backlog, assignee = project agent, triage note appended | Live: both parsers still use a first-occurrence find. |
| BEEHIVE-288 | wd | build | stays Backlog, assignee = project agent, triage note appended | Precision half shipped; ordering half live, plus the batch-verdict rest from BEEHIVE-301. |
| BEEHIVE-304 | Thành | owner | assigned to the owner with question, options, recommendation | Có cho phép bộ eval của skill tốn tiền gọi mô hình trả phí không? Lựa chọn: (a) chạy tay cho một skill (bee-swarming trước) với trần --max-cost-usd cứng, không chạy trong CI; (b) tiếp tục hoãn. Đề xuất của leader beehive: (a) — một lần chạy có trần cho biết eval có bắt được lỗi thật không trước khi chi tiền định kỳ. |
| ABLOG-207 | wd | done | closed (done) with comment | Đã làm từ 04/11 (commit c11b3c7: trả nhãn hạng thay vì thứ hạng chính xác); leader a-blog đóng PBI, commit 5a88849 |

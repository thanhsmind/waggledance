# open-ask-holds-leader — plan

Lane: small, bugfix. Two cells.

- oah-1 (code): add the open-question source to `paseo::held_work` (D1, D2) and
  widen `dismiss` to close open questions (D3), tests red first. Proof: targeted
  `cargo test -p waggledance -p waggledance-core` + clippy.
- oah-2 (docs): sync `supervisor-board.md` and `wd-direct-leader.md` with D1-D3.

## Cells — current slice (preview)

| id | title | files | deps | you see | proof |
|---|---|---|---|---|---|
| oah-1 | Hold a leader while its corr has an open question; dismiss closes open questions | crates/waggledance/src/{paseo,delivery,heartbeat,mcp,main}.rs, crates/waggledance-core/src/{repository,engine}.rs | — | a leader that asked you stays open until you answer; `dismiss` clears a stale question | cargo test + clippy |
| oah-2 | Document the question hold and the widened dismiss | docs/knowledge/patterns/supervisor-board.md, docs/knowledge/patterns/wd-direct-leader.md | oah-1 | — | knowledge check |
| oah-3 | Independently test oah-1 | crates/waggledance/src/{delivery,mcp,heartbeat,paseo}.rs | oah-1, oah-2 | — | cargo test + clippy |

Cell packets for the current slice:

```json
[
  {
    "id": "oah-1",
    "feature": "open-ask-holds-leader",
    "lane": "small",
    "role": "code",
    "deps": [],
    "title": "Hold a leader while its corr has an open question, and let dismiss close open questions",
    "files": [
      "crates/waggledance/src/paseo.rs",
      "crates/waggledance/src/delivery.rs",
      "crates/waggledance/src/heartbeat.rs",
      "crates/waggledance/src/mcp.rs",
      "crates/waggledance/src/main.rs",
      "crates/waggledance-core/src/repository.rs",
      "crates/waggledance-core/src/engine.rs"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "read_first": [
      "docs/history/open-ask-holds-leader/CONTEXT.md",
      "docs/knowledge/patterns/supervisor-board.md"
    ],
    "action": "Implement CONTEXT D1-D3 test-first. (1) Write failing tests first and run them red: in delivery.rs tests, a leader whose turn completes while an unanswered question exists on its run's corr keeps the run `working` (not done) and the idle sweep does not archive it; once answer_questions stamps the corr the run ends `done`. In mcp.rs tests, `dismiss` on a corr with an open question and no blocked run succeeds, stamps answered_at, starts no run, and lists the question seq; a corr with neither refuses with `corr <corr> has no open ask to dismiss`; blocked runs still go `dismissed`. A core test: the new engine/repository read returns the open question whose corr's newest run (runs_for_corr order) is on pane `paseo:<leader>`, and not one whose newest run is on another pane or whose corr has a closed task. (2) Then implement: a repository+engine read for that question (seq, corr), a third source in `paseo::held_work` with why `waiting on the human: question q-<seq> on corr <corr>` and hold None; widen `dismiss_blocked_runs` (rename to fit) per D3 returning structuredContent {corr, dismissed:[run ids], answered:[seqs]}; update the CLI/MCP description text for dismiss if it says blocked-only. No new run status. No code comments. Commit with trailer `cell: oah-1`, and report red output and green output verbatim counts.",
    "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
    "must_haves": {
      "truths": [
        "a completed leader turn with an open question on its corr leaves the run working",
        "the idle sweep keeps a leader held by an open question",
        "dismiss closes open questions without starting a run",
        "tests shown red before the fix"
      ],
      "artifacts": [],
      "key_links": [],
      "prohibitions": [
        "no code comments",
        "no new run status",
        "no inbox schema change"
      ],
      "open_choices": [],
      "why": "owner: never close a leader with an open ask; close only finished work",
      "out_of_scope": [
        "docs/knowledge sync (oah-2)"
      ]
    },
    "decisions": [],
    "status": "open"
  },
  {
    "id": "oah-2",
    "feature": "open-ask-holds-leader",
    "lane": "small",
    "role": "docs",
    "deps": [
      "oah-1"
    ],
    "title": "Document that an open question holds its leader and dismiss closes questions",
    "files": [
      "docs/knowledge/patterns/supervisor-board.md",
      "docs/knowledge/patterns/wd-direct-leader.md"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "read_first": [
      "docs/history/open-ask-holds-leader/CONTEXT.md"
    ],
    "action": "Sync both notes with CONTEXT D1-D4 and the oah-1 code: in supervisor-board.md 'Answering an ask' and 'Known limits', state that dismiss also stamps open questions of the corr answered (ledger only, starts no run) and refuses only with no blocked run and no open question, naming the new refusal text; state that an open question holds the leader of its corr's newest run (run stays working, idle sweep keeps it, no nudge) until reply, redo, accept or dismiss. In wd-direct-leader.md update the dismiss table row the same way and the held-work description wherever it lists hold and children. Add docs/history/open-ask-holds-leader/CONTEXT.md to both notes' sources. Keep prose plain and short. Commit with trailer `cell: oah-2`.",
    "verify": "rg -n 'no open ask to dismiss' docs/knowledge/patterns/supervisor-board.md docs/knowledge/patterns/wd-direct-leader.md && rg -n 'open-ask-holds-leader' docs/knowledge/patterns/supervisor-board.md docs/knowledge/patterns/wd-direct-leader.md && .bee/bin/bee knowledge check",
    "must_haves": {
      "truths": [
        "both notes describe the question hold and the widened dismiss"
      ],
      "artifacts": [],
      "key_links": [],
      "prohibitions": [
        "no code change"
      ],
      "open_choices": [],
      "why": "docs/knowledge is the state layer",
      "out_of_scope": []
    },
    "decisions": [],
    "status": "open"
  },
  {
    "id": "oah-3",
    "feature": "open-ask-holds-leader",
    "lane": "small",
    "role": "test",
    "deps": [
      "oah-1",
      "oah-2"
    ],
    "title": "Independently test the open-question hold and the widened dismiss",
    "files": [
      "crates/waggledance/src/delivery.rs",
      "crates/waggledance/src/mcp.rs",
      "crates/waggledance/src/heartbeat.rs",
      "crates/waggledance/src/paseo.rs"
    ],
    "affects_skills": [],
    "affects_specs": [],
    "read_first": [
      "docs/history/open-ask-holds-leader/CONTEXT.md"
    ],
    "action": "Without reading the implementer's reasoning, check oah-1 against CONTEXT D1-D3 and add missing tests in the test modules only: (1) the heartbeat does not nudge an idle leader held by an open question; (2) a question on a corr whose newest run moved to another leader holds only that newer leader, not the old one; (3) after reply on the corr (answer stamped) the held run ends done and a later idle sweep may archive; (4) dismiss on a corr with both a blocked run and an open question dismisses both in one call and its text says nothing was started; (5) a question of a corr with a closed wd task holds nothing. Run the verify and record counts. No code comments. Commit with trailer `cell: oah-3`.",
    "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test -p waggledance -p waggledance-core --no-fail-fast && PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo clippy -p waggledance -p waggledance-core --all-targets -- -D warnings",
    "must_haves": {
      "truths": [
        "all five checks covered by a passing test"
      ],
      "artifacts": [],
      "key_links": [],
      "prohibitions": [
        "no production code change except a bug the tests expose, reported as a deviation",
        "no code comments"
      ],
      "open_choices": [],
      "why": "a code cell never certifies itself",
      "out_of_scope": []
    },
    "tester_rule": true,
    "decisions": [],
    "status": "open"
  }
]
```

## Verify

Then `bee test` once, and a live proof with `verify-app` in a disposable HOME:
`dismiss` on a corr with an open question closes it, the question leaves the
board, and no run is started.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|-------|-------|--------|-------------------|
| 1 | A completed turn ends done when no held work | read | crates/waggledance/src/delivery.rs:813 | `Ok(TurnEnd::Completed) => match self.wait_out_hold(run, agent).await {` |
| 2 | held_work knows hold and children only | read | crates/waggledance/src/paseo.rs:330 | `pub async fn held_work(paseo: &dyn Paseo, engine: &Engine, leader: &str) -> Option<Held> {` |
| 3 | The idle sweep skips held leaders | read | crates/waggledance/src/delivery.rs:271 | `if paseo::held_work(self.paseo.as_ref(), &self.engine, &id)` |
| 4 | dismiss refuses without a blocked run | read | crates/waggledance/src/mcp.rs:2140 | `return tool_error(id, &format!("corr {corr} has no blocked run to dismiss"));` |
| 5 | Live run done with question open | ran | sqlite3 -readonly ~/.waggledance/registry.db (inbox seq 457, run run-8fe0a4e3f4284339) | `457 question 2026-12-09T13:33:37Z answered_at null` vs `run-8fe0 done 2026-12-09T14:50:31Z` |

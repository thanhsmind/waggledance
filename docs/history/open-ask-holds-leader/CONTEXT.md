# open-ask-holds-leader — CONTEXT

Spec-drop sup-20261212-2fe4 (owner, 2026-12-12): do not close any leader that has
an open ask on the board or is waiting; close a request only when its work is
completely finished.

## Evidence (live registry.db, read-only, 2026-12-12)

- corr `sup-20261209-8aa6`: run `run-8fe0a4e3f4284339` (leader
  `paseo:0a4489d5-…`) went `done` at 2026-12-09T14:50:31Z while question seq 457
  (created 13:33:37Z) had no `answered_at`. Seq 459 was mailed later (15:35Z) on
  the same corr, after the family's newest run was already `done`.
- `waggledance task sup-20261209-8aa6 dismiss` refuses ("has no blocked run to
  dismiss"); only `reply` clears the questions, and it starts a new leader run.

## Mechanism

`delivery::follow_turn` ends a run `done` once the leader's turn completes and
`wait_out_hold` finds no held work. `paseo::held_work` knows two sources only: a
live `waggledance hold` and live Paseo children. An unanswered question is not
one, so the run ends `done`, `family_open` turns false, and the idle sweep may
archive the leader that the reply must reach. The heartbeat may also nudge it.

## Locked decisions

D1. **An open question holds its leader.** `paseo::held_work` gains a third
source: an unanswered question (`answered_at` null, corr not of a closed task)
whose corr's newest run (`runs_for_corr(corr).first()`) sits on pane
`paseo:<leader>`. Its `why` names the question seq and corr. Every caller of
`held_work` gets it: the run stays `working` in `wait_out_hold` (no `done`), the
idle sweep keeps the leader, the heartbeat does not nudge it. The inbox has no
sender column, so the newest run of the corr is the leader the answer goes to.

D2. **The hold ends when the question is answered.** `reply`, `redo`, `accept`
(which already stamp `answered_at`) and `dismiss` (D3) release it; the held run
then ends `done` as before. No new run status.

D3. **`dismiss` also closes open questions.** `waggledance task <corr> dismiss`
stamps `answered_at` on every unanswered question of the corr, besides moving
its `blocked` runs to `dismissed`. Ledger only: it starts no run and sends
nothing. It refuses by name only when the corr has neither a blocked run nor an
open question: `corr <corr> has no open ask to dismiss`. The reply lists the
dismissed runs and the closed question seqs. This is the supervisor's way to
close an ask whose work is proven finished.

D4. **Waiting on handed-out work stays as is.** A `waggledance hold` and live
Paseo children already keep a run open (`wait_out_hold`); this feature does not
change them.

## Out of scope

Recording a question's sender in the inbox schema; closing the live q-457/q-459
(the supervisor does that with the new `dismiss` once released).

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/supervisor-board.md | unverified | ask sources, answer lines, dismiss semantics |
| docs/knowledge/patterns/wd-direct-leader.md | unverified | task verbs table, hold and follow-up commands |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/paseo.rs` | `held_work`, `Held` |
| `crates/waggledance/src/delivery.rs` | `follow_turn`, `wait_out_hold`, idle sweep |
| `crates/waggledance/src/heartbeat.rs` | nudge guard |
| `crates/waggledance/src/mcp.rs` | `dismiss_blocked_runs`, `stamp_answered` |
| `crates/waggledance-core/src/repository.rs` | `unanswered_questions`, `answer_questions`, `runs_for_corr` |

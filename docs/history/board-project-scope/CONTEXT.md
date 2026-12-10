# board-project-scope — CONTEXT

Owner request 2026-12-10 (corr sup-20261210-55a7): a session that is not the
waggledance supervisor must never see other projects' work. `waggledance board
--json --cwd <beehive root>` returned `project_id: "beehive"` but requests and asks
of goglbe-tools, agent-works, resonancecalendar, haw-2026-imexpharm, haw2026oppo and
waggledance. Cause: `board::read` builds `requests` from every open run and `asks`
from every question, permission and blocked run, with no filter on the cwd project.

## Locked decisions

D1. **The waggledance project's board is the only fleet board.** When the cwd maps
to the registered project whose id is `waggledance`, `requests` and `asks` keep every
project's rows, as before.

D2. **Every other board is scoped to its project.** When the cwd maps to any other
registered project, `requests` and `asks` keep only rows whose `project_id` equals
that project. An ask whose `project_id` is null is dropped.

D3. **An unregistered cwd sees no rows.** When the cwd maps to no registered project
(`project_id` null), `requests` and `asks` are empty. Leaking is the defect; an empty
board is the safe failure.

D4. **No MCP change.** The MCP server serves no board tool; the board is CLI-only, so
only `board.rs` changes.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/supervisor-board.md | pattern | states requests and asks span every project; D1-D3 narrow that |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/board.rs` | `read`, `build_requests`, `build_asks` |
| `docs/knowledge/patterns/supervisor-board.md` | the board's row scope |

# mcp-output-budget — CONTEXT

Owner request (2026-12-11, sup-20261211-7309): "improve mcp waggledance tools
có nhiều tools kết quả trả ra quá lớn khiến over và tốn token" — several
waggledance MCP tools return answers too large, overflowing context and
wasting tokens.

## Measured on 2026-12-11 (waggledance 0.5.7, `--full` = MCP structuredContent)

| Tool | Bytes | What fills it |
|---|---|---|
| `waggledance_runs` (no args) | 405,830 | 955 rows: 100 per project, no overall cap |
| `waggledance_ask_state` project=waggledance | 200,889 | 1,860 sessions (199,505 bytes), 3 live |
| `waggledance_ask_state` rollup | 40,613 | attention `detail` text, 21,437 bytes |
| `waggledance_await` | up to 29,004 chars of `delta` | stored final transcripts, avg 4,633 |

## Locked decisions

- D1 (40c053fe). `waggledance_runs` takes optional `limit` (default 20,
  max 500) and `status` (exact match). Rows are ordered newest `updated_at`
  first across all listed projects, then capped; `structuredContent` adds
  `total` (matching rows before the cap) and `truncated`. The `run_id` path
  is unchanged. CLI `runs` forwards `--limit` as the tool `limit` and gains
  `--status`.
- D2 (bb641a11). One-project `waggledance_ask_state` keeps only live
  sessions in `sessions` and adds `session_count` (all sessions). Touches
  agent-cli D4 (0066c745); `recent_decisions` stays.
- D3 (60efbad6). The rollup cuts each attention `detail` to 200 characters
  on a char boundary with a trailing `…`; the one-project answer keeps the
  full detail.
- D4 (6fc3bf9d). `waggledance_await` keeps the last 8,000 characters of
  `delta` by default, cut forward to the next line start, and reports
  `delta_truncated` and `delta_chars` (full length). Optional
  `max_delta_chars` sets the cap; 0 means no cap.

## Out of scope

- Tool descriptions in `tools/list` (ask_state and dispatch run ~3 KB each);
  they cost tokens per session, not per call. Left for a follow-up.

## Read set

- docs/knowledge/areas/supervisor-daemon.md — § Trimmed MCP payloads, § Agent CLI verbs
- docs/history/agent-cli/CONTEXT.md — D2, D4
- crates/waggledance/src/mcp.rs — `handle_runs`, `handle_ask_state`, `handle_await`, the three schemas
- crates/waggledance/src/agent_cli.rs — `runs` flag mapping, `summarize_await`

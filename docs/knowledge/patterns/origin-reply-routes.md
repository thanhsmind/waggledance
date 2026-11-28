---
type: bee.pattern
title: Origin reply routes deliver routed run events to an owner-registered command without polling or touching wd
description: "Practice: a dispatcher presenting WAGGLEDANCE_ROUTE_TOKEN binds a leader run to one [[reply_routes]] entry in config.toml; the route is stored once on runs.reply_route, inherited across follow_up_of and reply/redo, and delivers needs_input, approval_required and completed events through a durable SQLite outbox to the route's registered command, leaving wd/Telegram, board, Paseo-caller and tokenless runs on their existing paths."
timestamp: 2026-11-28
bee:
  id: origin-reply-routes
  lifecycle: active
  areas: [orchestration]
  sources: [docs/history/origin-reply-routes/CONTEXT.md, docs/history/origin-reply-routes/plan.md]
  polarity: practice
  signature: a task handed in with WAGGLEDANCE_ROUTE_TOKEN
---

# Origin reply routes deliver routed run events to an owner-registered command without polling or touching wd

Read when: you are wiring or debugging an origin reply route (`[[reply_routes]]`, `WAGGLEDANCE_ROUTE_TOKEN`, `waggledance mail send --to route`, or `reply::Outbox`), or checking which return path a dispatched run takes.

Locked by origin-reply-routes D1–D8 (`docs/history/origin-reply-routes/CONTEXT.md`). A routed run reports back to the conversation that asked for it without polling and never enters the `wd` inbox or defaults to Dot.

## Return paths by origin

| Origin | Return path | Source |
|--------|-------------|--------|
| `wd` on OpenClaw (`telegram`) | `inbox` → `wake` → `openclaw agent --deliver --channel telegram` | [wd-direct-leader](wd-direct-leader.md) |
| `wd` on OpenClaw (`board`, `cron`, `session`) | `inbox` → `wake` → `openclaw agent` (silent, no Telegram delivery) | [wd-direct-leader](wd-direct-leader.md) |
| Paseo agent calling dispatch | Paseo caller notice via `paseo send` on `blocked` / `done` / `lost` | `delivery.rs` `end` |
| Tokenless CLI / cron | None (`runs.caller` empty, `runs.reply_route` `NULL`, zero reply events) | `mcp.rs` `dispatch_route` |
| Reply route (`WAGGLEDANCE_ROUTE_TOKEN`) | `reply_events` + `reply_deliveries` → `reply::Outbox` → route `command` | `reply.rs` `Outbox` |

## Registering a route

An owner registers each destination in `config.toml` under `[[reply_routes]]` (`ReplyRouteConfig`):

```toml
[[reply_routes]]
id = "dot-a"
token_sha256 = "<64 hex chars>"
command = ["/abs/path/to/handler", "--arg"]
```

- `id` must match `^[a-z0-9_-]{1,64}$`. Config loading does not check it; `RouteId::parse` checks it when a token resolves to the route, so a bad id refuses every dispatch that presents that route's token.
- `token_sha256` is the hex SHA-256 of the secret given to one conversation, generated with:
  `printf %s <token> | sha256sum`
- `command` is an argv array whose `argv[0]` must be an absolute path (`CommandRunner::run` refuses relative paths and runs without a shell).
- An absent `[[reply_routes]]` table loads as an empty list.

## Presenting the token and inheritance

1. **Ingress (`mcp.rs` `handle_dispatch`, `dispatch_route`)**: the dispatcher (CLI or MCP `waggledance_dispatch`) passes `WAGGLEDANCE_ROUTE_TOKEN` in the process environment. `route_for_token` hashes the token with SHA-256 and compares it in constant time against each route's `token_sha256` (lowercased).
2. **Fail-closed refusals**:
   - An unknown token returns a dispatch tool error without echoing the token, and queues no run. An empty `WAGGLEDANCE_ROUTE_TOKEN` counts as no token (`handle_dispatch` filters it out), so the run is tokenless.
   - A token on a non-leader dispatch (`leader: false`, preset/pane) is refused (`"reply routes go only with \"leader\": true"`).
   - A `wd` caller (`WAGGLEDANCE_CALLER=wd`) carrying a token is refused (`"a wd caller cannot also carry a reply route: one return path per run"`).
   - No route, URL, or conversation id is ever read from task text, transcripts, or tool arguments.
3. **Once-only storage and inheritance**: right after `insert_leader_run` stores a new run, `set_run_reply_route` writes `runs.reply_route` with an `UPDATE` that only fills a `NULL`; a duplicate `request_id` returns the existing run and writes nothing. A `follow_up_of` run, or a leader caller's implicit handoff (`resolve_follow_up`), inherits the parent run's `reply_route`, and so does a `waggledance_task` `reply` or `redo` (`task_action`). Tasks exist only for `wd` hand-offs, which cannot carry a route, so the `task_action` branch inherits `NULL` as the code stands. A follow-up that presents a token resolving to a different route is refused (`"a follow-up keeps its original reply route"`).
4. **Leader prompt**: `dispatch_to_leader` wraps a routed task with `paseo::route_task`, instructing the leader to use `waggledance mail send --to route --corr <run_id> --kind question|result` and never paste transcripts or secrets.

## Event kinds, event ids, and payload

| Kind (`ReplyKind`) | Trigger | `event_id` (`reply_event_id`) | `status` |
|--------------------|---------|-------------------------------|----------|
| `needs_input` | `waggledance mail send --to route --kind question` | `<run_id>:needs_input:<first 16 hex of sha256(body)>` | `working` |
| `approval_required` | `delivery::end` on `blocked` | `<run_id>:approval_required:<run.updated_at>` | `blocked` |
| `completed` | `mail send --to route --kind result` (requires `Done:`, `Proof:`, `Left:`, `Where:`) or `delivery::end` on `done` / `lost` | `<run_id>:completed` | `done` or `lost` |

- `accept_reply_event` inserts into `reply_events` and `reply_deliveries` (`state = pending`, `attempts = 0`) in one transaction with `INSERT OR IGNORE`; a replay returns `false` and never creates a second delivery. Because `completed` uses `<run_id>:completed`, whichever `completed` event is accepted first wins. `route_task` tells the leader to mail its `result` when done, which normally lands before delivery sees the turn end, so the mailed result normally wins; with no mailed result, the fixed `delivery::end` sentence is the `completed` event.
- `reply::Outbox` pipes one JSON object on stdin with only these eight keys (`RoutePayload`):
  `event_id`, `route_id`, `project`, `run_id`, `kind`, `status`, `text`, `created_at`.
- **Never sent**: raw transcripts, secrets, or receiver-executable actions (no `approve`, no `command`). `text` comes only from the filtered mail body (truncated to `ROUTE_TEXT_LIMIT` = 4000 chars on a char boundary) or a fixed daemon sentence in `delivery::end`.

## Outbox retry, failures, and owner visibility

- `main.rs` `reconcile_reply` spawns `reply::Outbox` beside `Wake` when `reply::enabled(&engine)` is true (`reply_routes` non-empty or any `pending` delivery exists).
- `Outbox::run` calls `Outbox::tick` every `TICK` (2 s), fetching up to 20 due `pending` deliveries (`due_reply_deliveries`) and running `command` with `TIMEOUT` (60 s).
- Exit 0 calls `mark_reply_delivered`. Failure increments `attempts` and schedules `next_at = now + RETRY` (`RETRY` = 30 s) via `fail_reply_delivery`; on the `MAX_ATTEMPTS` (5th) failure it calls `mark_reply_dead` and logs a warning.
- If `route_id` is not in the route list the `Outbox` copied from `config.reply_routes` when it was spawned, `tick` calls `mark_reply_route_error` (`route <id> is not registered`) and never falls back to another route. A running outbox keeps that copy (`reconcile_reply` leaves a running task alone), so a route edit reaches it only when the outbox is spawned again.
- `waggledance status` (`cli.rs` `cmd_status`) and `waggledance doctor` (`doctor.rs` `reply_outbox_check`) report `reply routes: <n> registered; outbox pending <p>, delivered <d>, dead <x>, route errors <r>`. When `dead > 0` or `route_errors > 0`, `doctor` warns and lists the failed `event_id`s (`failed_reply_deliveries`). Errors stay on the owner's surface and are never sent to Dot.

## Known gaps

- **Real Dot delivery is not wired**: Dot's inbound event mechanism is unverified (CONTEXT D8), and the OpenClaw home where Dot may live belongs to `aicwgw` (outside this repo's cross-project guard). Local proof uses fixture `[[reply_routes]]` commands that write stdin to a temp file.

## Pointers

- `crates/waggledance/src/reply.rs` — `Outbox`, `RouteRunner`, `CommandRunner`, `MAX_ATTEMPTS`, `RETRY`, `TIMEOUT`, `TICK`, `enabled`, `status`, `format_status_line`, `ReplyOutboxStatus`.
- `crates/waggledance/src/mail.rs` — `send`, `ROUTE_RECIPIENT`, `ROUTE_KINDS`, `ROUTE_TEXT_LIMIT`.
- `crates/waggledance/src/mcp.rs` — `dispatch_route`, `handle_dispatch`, `resolve_follow_up`, `dispatch_to_leader`, `task_action`.
- `crates/waggledance/src/delivery.rs` — `end`.
- `crates/waggledance/src/paseo.rs` — `route_task`, `route_run_id`.
- `crates/waggledance/src/doctor.rs` — `reply_outbox_check`.
- `crates/waggledance/src/cli.rs` — `cmd_status`.
- `crates/waggledance/src/main.rs` — `reconcile_reply` spawns `reply::Outbox` when `reply::enabled(&engine)` and aborts it when not.
- `crates/waggledance-core/src/config.rs` — `ReplyRouteConfig`, `Config.reply_routes`.
- `crates/waggledance-core/src/domain.rs` — `RouteId`, `ReplyKind`, `DeliveryState`, `ReplyEvent`, `ReplyDelivery`, `route_for_token`, `reply_event_id`.
- `crates/waggledance-core/src/repository.rs` — `SCHEMA_VERSION` (19), `migration_19_reply_routes`, `set_run_reply_route`, `run_reply_route`, `accept_reply_event`, `due_reply_deliveries`, `mark_reply_delivered`, `fail_reply_delivery`, `mark_reply_dead`, `mark_reply_route_error`, `reply_delivery_counts`, `reply_events_for_run`, `failed_reply_deliveries`, `delete_project`.
- `crates/waggledance-core/src/engine.rs` — `Engine` forwarding methods for the reply route store functions.

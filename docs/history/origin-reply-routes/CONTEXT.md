# origin-reply-routes — CONTEXT

## Ask

Run `run-3db5e0d7c8db567d` (request `waggledance:origin-replies:2026-11-28`),
owner Thành, 2026-11-28: waggledance reports back to the place a task came from.
A task Dot handed in pushes `needs_input`, `approval_required` and `completed`
events into the one Dot conversation that handed it in, so Dot never polls runs.
Every other origin (Telegram, board, a Paseo session, another agent) keeps its
existing return path and never reaches Dot. Cron, a lost origin or an unknown
route is never guessed and never defaults to Dot.

## What exists (checked 2026-11-28)

| Origin | Return path today | Source |
|--------|-------------------|--------|
| wd on OpenClaw (`telegram`, `board`, `cron`, `session`) | inbox → wake → `openclaw agent`, Telegram only for `origin = telegram` | `docs/knowledge/patterns/wd-direct-leader.md`, telegram-origin-delivery D1–D7 |
| A Paseo agent calling dispatch | run notice via `paseo send` to the caller on `blocked`/`done` | `crates/waggledance/src/delivery.rs` `flush_notices` |
| CLI dispatch with no caller (cron upkeep, intake, Dot today) | nothing | `runs.caller` empty for 79 runs in the live registry |

- No run in the live registry carries a Dot identity: Dot dispatches through the
  `waggledance` CLI with an empty caller (`run-3db5e0d7c8db567d`,
  `run-7088cd2bdc62581a`). There is no authenticated Dot ingress today.
- mcp-gateway (answer in `run-0a3f4fe13adb57f6`, 2026-11-28) does not know Dot,
  has no per-tool ACL and no event push to clients; its clients pull tools.
- The OpenClaw home where Dot may live belongs to `aicwgw`, which is not a
  registered waggledance project; this repo cannot read it (cross-project guard).
  Whether Dot accepts an inbound event at all is unverified.

## Locked decisions

- D1. A reply route is an owner-registered destination in `config.toml`:
  `[[reply_routes]]` with `id`, `token_sha256` (the hex SHA-256 of a secret the
  owner gives to exactly one Dot conversation) and `command` (the argv the
  owner registers once Dot's real ingress is known). Nothing else names a
  destination: no URL, identity or conversation id is read from task text,
  transcripts or tool arguments.
- D2. Ingress authenticates by token: a dispatch (CLI or MCP) that carries env
  `WAGGLEDANCE_ROUTE_TOKEN` is bound to the one route whose `token_sha256`
  matches, compared in constant time. A token that matches no route is a
  dispatch error and no run is queued (fail closed). No token means no route.
- D3. The route is stored once on the run row (`runs.reply_route`, new
  migration). A `follow_up_of` run and a wd `reply`/`redo` inherit the route of
  the run they follow; a follow-up that presents a token for a different route
  is refused. A route never changes after insert.
- D4. Events come from the run lifecycle the daemon already observes: a routed
  run that blocks on a permission emits `approval_required`; a leader `mail send
  --kind question` on a routed run emits `needs_input`; a leader `mail send
  --kind result`, or the run ending `done`, emits `completed` (once per run).
  Unrouted runs keep today's paths unchanged and never produce a reply event.
- D5. Accepted and delivery are separate records: `reply_events` (one row per
  event, `event_id` deterministic from run and kind so a replay is an
  `INSERT OR IGNORE` no-op) and `reply_deliveries` (state `pending`,
  `delivered`, `dead` or `route_error`, attempts, last error).
- D6. The outbox worker runs the route's `command` with the payload as JSON on
  stdin, timeout 60 s. Exit 0 marks `delivered`; failure backs off 30 s; the 5th
  failure marks `dead`. An event whose route id no longer exists in config is
  `route_error` and is never sent anywhere else. Route errors and dead events are
  reported in `waggledance status` and `waggledance doctor` (the owner's
  surface), never to Dot.
- D7. Payload: `event_id`, `route_id`, `project`, `run_id`, `kind`
  (`needs_input`, `approval_required`, `completed`), `text` (the leader's
  filtered mail body, or a fixed daemon sentence), `created_at`. Never a raw
  transcript, never a secret, never an action the receiver can run: no approve,
  no command. `text` is capped at 4000 chars.
- D8. Real Dot delivery is not part of this merge: it needs Dot's inbound event
  mechanism, which is unverified. Local proof uses fixture routes whose
  `command` writes to a temp file.

## Read set

### Knowledge

| Concept | Grade at read | Why it matters |
|---------|---------------|----------------|
| docs/knowledge/patterns/wd-direct-leader.md | pattern | the existing origin, inbox, wake and mail paths this feature must leave untouched |
| docs/knowledge/patterns/paseo-leader-dispatch.md | pattern | the follow_up_of and caller rules a route must survive |

### Code

| Path | What it decides |
|------|-----------------|
| `crates/waggledance/src/mcp.rs` | `handle_dispatch`, `dispatch_to_leader`: caller, origin and follow-up at ingress |
| `crates/waggledance/src/agent_cli.rs` | the CLI dispatch verb calls the same MCP tool |
| `crates/waggledance/src/delivery.rs` | `end`: every blocked/done/lost transition and the Paseo caller notice |
| `crates/waggledance/src/mail.rs` | `send`: the leader's filtered report |
| `crates/waggledance-core/src/repository.rs` | runs table, migrations (schema 18) |
| `crates/waggledance-core/src/config.rs` | `Config` and its optional tables |

## Out of scope

- Agent Works MCP, AWS, mcp-gateway changes.
- Any deploy, restart, permission, secret, port or real external message.

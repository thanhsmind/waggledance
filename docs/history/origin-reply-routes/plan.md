---
mode: high-risk
---
# origin-reply-routes — plan

## Summary

A run handed in through an owner-registered reply route carries that route for
life, and its `needs_input`, `approval_required` and `completed` events go to that
route's registered command through a durable, idempotent outbox. Every other run
keeps today's return path. Playbook: `skills/bee-planning/playbooks/feature/feature.md`.

Lane: high-risk (an ACL boundary and an outbound delivery path). Decisions:
`docs/history/origin-reply-routes/CONTEXT.md` (D1–D8).
Architect skipped: one record (the route id on the run) and one outbox pair;
the alternative (a per-route MCP pull tool) is ruled out by the owner's "không
bắt Dot quét run".
Statechart skipped: TLC is not installed on this host (`which tlc` finds
nothing); the four-state delivery machine is pinned by unit tests instead.

## Requirements

- R1. Only a dispatch that presents a registered route token gets a route (D1, D2).
- R2. The route never changes across follow-up, reply, redo or handoff (D3).
- R3. Routed runs emit the three event kinds; unrouted runs emit none (D4).
- R4. A replayed event is never delivered twice; accepted and delivery are
  separate records (D5).
- R5. Bounded retry, fail closed on a missing route, errors on the owner's
  surface only (D6).
- R6. Minimal filtered payload, no raw transcript, no actions (D7).
- R7. No real Dot delivery in this merge; fixture routes prove the path (D8).

## Data shape

```text
config.toml
  [[reply_routes]]
  id           = "dot-a"            ^[a-z0-9_-]{1,64}$, unique
  token_sha256 = "<64 hex>"         sha256 of the token given to one conversation
  command      = ["/abs/prog", ...] argv; payload JSON on stdin

waggledance-core
  ReplyRouteConfig { id, token_sha256, command: Vec<String> }      Config.reply_routes: Vec<_>
  RouteId(String)                                                  validated id
  ReplyKind = NeedsInput | ApprovalRequired | Completed            as_str: needs_input|approval_required|completed
  DeliveryState = Pending | Delivered | Dead | RouteError
  route_for_token(routes, token) -> Result<RouteId, RouteRefusal>  pure, constant-time compare

runs.reply_route TEXT NULL                                         migration 19, set once at insert

reply_events(event_id TEXT PK, route_id, project_id, run_id, kind, status, text, created_at)
reply_deliveries(event_id TEXT PK REFERENCES reply_events, state, attempts INT,
                 next_at TEXT, last_error TEXT, delivered_at TEXT)
  accept_reply_event(ev) -> bool       INSERT OR IGNORE both rows in one tx; false = replay
  due_reply_deliveries(now) -> Vec<..> state=pending AND next_at<=now, oldest first
  mark_delivered / fail_delivery(attempts, next_at, err) / mark_dead / mark_route_error

event_id
  completed          <run_id>:completed                  once per run
  needs_input        <run_id>:needs_input:<sha256(text)[..16]>
  approval_required  <run_id>:approval_required:<run.updated_at before the block>
```

Payload (stdin of the route command, one JSON object):
`{event_id, route_id, project, run_id, kind, status, text, created_at}`;
`text` ≤ 4000 chars, the leader's mail body or a fixed daemon sentence.

## Load-bearing claims

| # | Claim | Label | Anchor | Verbatim evidence |
|---|---|---|---|---|
| 1 | The CLI dispatch verb calls the same MCP tool, so one env var covers CLI and MCP | read | `crates/waggledance/src/agent_cli.rs:178` | `tool: "waggledance_dispatch",` |
| 2 | Leader dispatch reads caller identity from env at the handler | read | `crates/waggledance/src/mcp.rs:1350-1353` | `std::env::var("PASEO_AGENT_ID").ok(),` |
| 3 | One function settles every blocked/done/lost transition | read | `crates/waggledance/src/delivery.rs:1117-1124` | `fn end(` |
| 4 | A blocked run reaches `end` with status blocked | read | `crates/waggledance/src/delivery.rs:906` | `self.end(name, run, "blocked", None, Some(agent));` |
| 5 | mail accepts only recipient wd today | read | `crates/waggledance/src/mail.rs` | `const RECIPIENT: &str = "wd";` |
| 6 | The schema is at version 18 | read | `crates/waggledance-core/src/repository.rs:1168` | `pub const SCHEMA_VERSION: i64 = 18;` |
| 7 | Dot has no identity in the live registry: its dispatches carry an empty caller | ran | `sqlite3 -readonly ~/.waggledance/registry.db "select caller ... where id='run-3db5e0d7c8db567d'"` | empty caller |
| 8 | mcp-gateway does not know Dot and has no per-tool ACL | ran | `waggledance runs show run-0a3f4fe13adb57f6` | `"Dot" không xuất hiện ở đâu trong repo này` |

## Approach

1. orr-1 core: config table, `route_for_token`, migration 19 (column + two
   tables), store/engine functions, `ReplyKind`/`DeliveryState`.
2. orr-2 ingress + events: `handle_dispatch` reads `WAGGLEDANCE_ROUTE_TOKEN`,
   binds or refuses (D2); follow-up inherits and refuses a different token (D3);
   a routed run's leader task gets a fixed prefix naming `waggledance mail send
   --to route --corr <run_id>`; `mail send --to route` accepts `question` and
   `result` for a routed run and accepts events; `delivery::end` accepts
   `approval_required` on blocked and `completed` on done/lost for routed runs.
3. orr-3 outbox worker: `reply::Outbox` tokio loop (2 s tick) runs the route
   command with a 60 s timeout, retries 30 s apart, dead at 5, `route_error` when
   the id is gone from config; `waggledance status` and `doctor` count
   route errors and dead events. Spawned in `main.rs` beside Wake.
4. orr-4 docs: a `docs/knowledge/patterns/origin-reply-routes.md` concept and a
   pointer from `wd-direct-leader.md`.

### Cell roles

| Cell | Role | Tester |
|------|------|--------|
| orr-1 | code | orr-1t (test) |
| orr-2 | code | orr-2t (test) |
| orr-3 | code | orr-3t (test) |
| orr-4 | docs | orr-4t (test, parity check) |

## Throughput checkpoint

- Blocking first steps: the merged gate; orr-1 owns the shared types and schema.
- Independent workstreams: orr-2 (mcp.rs, mail.rs, delivery.rs, paseo.rs) and
  orr-3 (new reply.rs, main.rs, doctor.rs) touch disjoint files after orr-1.
- Shared mutable state: the two outbox tables; orr-2 only inserts, orr-3 only
  updates delivery rows — split by row ownership, no shared writer.
- Smallest safe decomposition: orr-1 then orr-2 ∥ orr-3, then orr-4.

## Risk map

| Risk | Guard |
|------|-------|
| A Dot event leaks to another conversation | route id is fixed on the run at insert; the worker runs only that id's command; test Dot A vs Dot B |
| Non-Dot work reaches Dot | no token → no route → no event; tests for wd/Telegram, board, Paseo caller and cron runs |
| Missing route defaults somewhere | `route_error`, never a fallback; test |
| Duplicate sends on replay or restart | deterministic `event_id` + `INSERT OR IGNORE`; delivered rows never re-picked; test |
| Raw transcript or secret in payload | text comes only from mail body or fixed sentences, capped; test asserts no transcript text |
| Token stored in clear | config holds only the SHA-256; compare in constant time |

## Cells

```json
[
 {
  "id": "orr-1",
  "feature": "origin-reply-routes",
  "title": "Add reply routes config, run route column and the reply outbox tables",
  "lane": "high-risk",
  "role": "code",
  "deps": [],
  "files": [
   "crates/waggledance-core/src/config.rs",
   "crates/waggledance-core/src/domain.rs",
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/engine.rs",
   "crates/waggledance-core/src/lib.rs",
   "crates/waggledance-core/Cargo.toml",
   "Cargo.lock"
  ],
  "action": "Implement the core of plan.md § Data shape in waggledance-core. (a) config.rs: `ReplyRouteConfig { id: String, token_sha256: String, command: Vec<String> }` (serde, deny nothing new elsewhere) and `Config.reply_routes: Vec<ReplyRouteConfig>` with `#[serde(default)]` so an absent table loads as empty and the existing config tests still pass; serialized as `[[reply_routes]]`. (b) domain.rs: `RouteId` (newtype, `parse` accepts ^[a-z0-9_-]{1,64}$), `ReplyKind { NeedsInput, ApprovalRequired, Completed }` with `as_str` -> needs_input|approval_required|completed and `parse`, `DeliveryState { Pending, Delivered, Dead, RouteError }` with as_str/parse, `ReplyEvent { event_id, route_id, project_id, run_id, kind: ReplyKind, status: String, text: String, created_at: String }`, `ReplyDelivery { event: ReplyEvent, state, attempts: i64, next_at, last_error: Option<String>, delivered_at: Option<String> }`, and the pure fn `route_for_token(routes: &[ReplyRouteConfig], token: &str) -> Result<RouteId, String>`: sha256 the token, hex-lowercase, compare to each route's token_sha256 (lowercased) in constant time (fold XOR over equal-length bytes; unequal length is a mismatch), return the matching id; an empty token, no match, or a matching route whose id fails RouteId::parse is an Err whose text never echoes the token. Also `reply_event_id(run_id, kind, discriminator: Option<&str>) -> String`: completed -> `<run>:completed`; needs_input -> `<run>:needs_input:<first 16 hex of sha256(discriminator)>`; approval_required -> `<run>:approval_required:<discriminator>`. Add `sha2` (and `hex` only if not already present; prefer a local hex encoder) to waggledance-core/Cargo.toml, reusing the workspace version if one exists. (c) repository.rs: migration 19 (bump SCHEMA_VERSION to 19, register it exactly the way 18 is registered): `ALTER TABLE runs ADD COLUMN reply_route TEXT`; `CREATE TABLE reply_events(event_id TEXT PRIMARY KEY, route_id TEXT NOT NULL, project_id TEXT NOT NULL, run_id TEXT NOT NULL, kind TEXT NOT NULL, status TEXT NOT NULL, text TEXT NOT NULL, created_at TEXT NOT NULL)`; `CREATE TABLE reply_deliveries(event_id TEXT PRIMARY KEY REFERENCES reply_events(event_id), state TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, next_at TEXT NOT NULL, last_error TEXT, delivered_at TEXT)`. Store fns: `set_run_reply_route(run_id, route: &RouteId)` that writes only when the column is NULL (UPDATE ... WHERE id=? AND reply_route IS NULL) and returns whether it wrote; `run_reply_route(run_id) -> Option<RouteId>` (an unparseable stored value reads as Some of the raw string is NOT allowed: return it raw as String instead — signature `-> Result<Option<String>>`); `accept_reply_event(&ReplyEvent, now) -> Result<bool>` inserting both rows in one transaction with INSERT OR IGNORE on reply_events and a delivery row state=pending, attempts=0, next_at=now only when the event row was new; returns false on a replay; `due_reply_deliveries(now, limit) -> Vec<ReplyDelivery>` (state pending AND next_at <= now, ORDER BY next_at, event_id); `mark_reply_delivered(event_id, now)`, `fail_reply_delivery(event_id, attempts, next_at, err)`, `mark_reply_dead(event_id, err)`, `mark_reply_route_error(event_id, err)` — each only moves a row whose state is pending; `reply_delivery_counts() -> (pending, delivered, dead, route_error)`; `reply_events_for_run(run_id) -> Vec<ReplyDelivery>`. delete_project also deletes that project's reply rows. Expose each through engine.rs with the same names, mirroring how existing engine methods forward to self.store. Keep every existing test green. Add focused unit tests: config round-trip with and without [[reply_routes]]; route_for_token match / mismatch / empty / two routes pick the right one; migration 19 adds a NULL reply_route to existing runs; accept twice returns true then false and leaves one delivery row; set_run_reply_route refuses to overwrite. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance-core && cargo clippy -p waggledance-core --all-targets -- -D warnings",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "An absent [[reply_routes]] table loads as an empty list and every existing config test passes",
    "route_for_token returns the one matching route id and refuses an unknown or empty token without echoing it",
    "A replayed accept_reply_event returns false and leaves exactly one delivery row",
    "runs.reply_route is set at most once"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-1t",
  "feature": "origin-reply-routes",
  "title": "Test the reply route core",
  "lane": "high-risk",
  "role": "test",
  "deps": [
   "orr-1"
  ],
  "files": [
   "crates/waggledance-core/src/repository.rs",
   "crates/waggledance-core/src/domain.rs"
  ],
  "action": "You are the separate tester for orr-1; you did not write it. Read the orr-1 diff (git log -1 / git show for its commit) and CONTEXT.md D1-D5. Verify the truths of orr-1 by running its tests, then add the tests orr-1 missed that a reviewer would demand: a token whose sha matches route B never yields route A; uppercase token_sha256 in config still matches; a due_reply_deliveries call never returns a delivered, dead or route_error row; mark_* on a non-pending row changes nothing; delete_project removes reply rows of that project only. Fix only test code; if production code is wrong, stop and report it as [BLOCKED] with the failing test. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance-core",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "The added tests pass against orr-1's code",
    "No production code changed in this cell"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-2",
  "feature": "origin-reply-routes",
  "title": "Bind dispatch to a reply route by token and accept routed run events",
  "lane": "high-risk",
  "role": "code",
  "deps": [
   "orr-1t"
  ],
  "files": [
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/mail.rs",
   "crates/waggledance/src/delivery.rs",
   "crates/waggledance/src/paseo.rs",
   "crates/waggledance/src/cli.rs"
  ],
  "action": "Wire the ingress and event sources (CONTEXT D2, D3, D4, D7). (1) mcp.rs handle_dispatch, leader branch only: read env WAGGLEDANCE_ROUTE_TOKEN through a small pure fn `dispatch_route(routes, token: Option<String>, inherited: Option<String>) -> Result<Option<RouteId>, String>`: no token and no inherited -> Ok(None); no token and inherited -> Ok(inherited); token -> route_for_token, refusal is a tool error and no run is queued; token whose route differs from inherited -> tool error `a follow-up keeps its original reply route`. `inherited` is the reply_route of the follow_up_of target run (resolve_follow_up already finds it) or, for a wd reply/redo, of the run whose request_id is the corr. A token on a non-leader dispatch (preset/pane) is a tool error: reply routes go only with leader: true. Never read a route, URL or identity from args or task text. After insert_leader_run returns a new run, call engine.set_run_reply_route. Also make task_action reply/redo (the waggledance_task path) copy the corr run's route onto the new run. (2) paseo.rs: `route_task(run_id: &str, task: &str) -> String` prefix for a routed leader: `Task waggledance run <run_id> reports back to the conversation that asked for it.`, then: when you need the owner's input run `waggledance mail send --to route --corr <run_id> --kind question` with the question on stdin; when done run `waggledance mail send --to route --corr <run_id> --kind result` with Done:/Proof:/Left:/Where:; never paste transcripts or secrets; then the task. dispatch_to_leader applies it when the dispatch has a route (the wd prefix keeps priority for wd callers; a wd caller with a token is refused: one return path per run). (3) mail.rs: accept recipient `route` besides `wd`. For `--to route`, corr must be a run id whose reply_route is set (else exit-2 problem `run <corr> has no reply route`), kinds accepted are only question and result (result keeps the four-part check). question -> ReplyKind::NeedsInput with discriminator = body; result -> Completed. Build the ReplyEvent (status `working` for needs_input, `done` for completed, text = body truncated to 4000 chars on a char boundary), engine.accept_reply_event, print {\"event_id\":..., \"accepted\": bool}. `--to wd` behaviour is unchanged. Update cli.rs help text if it names the only recipient. (4) delivery.rs end(): when engine.run_reply_route(run.id) is Some: status blocked -> accept ApprovalRequired with discriminator = run.updated_at (the snapshot passed in), text `<project> leader of run <id> is waiting for a permission; approve or deny it in the leader's Paseo chat.`; status done -> Completed text `<project> leader finished run <id>; no result report was mailed.`; status lost -> Completed with status `lost` and text `<project> run <id> ended without finishing (lost).` (event id `<run>:completed`, so a mailed result accepted earlier wins). A route that is set but absent from config still accepts the event (the worker marks it route_error). A routed run gets no Paseo caller notice and no wd mail from end(). Unrouted runs: byte-for-byte today's behaviour. Never put transcript text into an event. Unit tests in each file: dispatch_route table (none, inherited, match, mismatch, unknown token); a routed dispatch stores the route and an unrouted one stores NULL; a follow-up inherits; a wd caller with a token is refused; mail --to route on an unrouted run exits with the problem; mail question then result produce two events, a replayed result produces accepted=false; end() blocked/done/lost on a routed run accepts the right kind and no notice; end() on an unrouted run accepts nothing. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance -- mcp:: mail:: delivery:: paseo:: && cargo clippy -p waggledance --all-targets -- -D warnings",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "A dispatch with an unknown WAGGLEDANCE_ROUTE_TOKEN queues no run",
    "A follow-up or reply/redo run carries its parent's route and cannot switch to another",
    "Only routed runs produce reply events; wd, Paseo-caller and CLI-without-token runs keep today's paths",
    "No event text contains transcript content"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-2t",
  "feature": "origin-reply-routes",
  "title": "Test route ingress and event acceptance",
  "lane": "high-risk",
  "role": "test",
  "deps": [
   "orr-2"
  ],
  "files": [
   "crates/waggledance/src/mcp.rs",
   "crates/waggledance/src/mail.rs",
   "crates/waggledance/src/delivery.rs"
  ],
  "action": "You are the separate tester for orr-2; you did not write it. Read its diff and CONTEXT D2-D4, D7. Add the fixture scenarios: Dot A and Dot B are two routes with two tokens; a run dispatched with A's token emits events only with route_id dot-a and B's only dot-b; a wd Telegram-origin run and a board-origin run and a Paseo-caller run produce zero reply events through end() and mail; a run with no token (cron/upkeep style) produces zero reply events; a token passed on a preset dispatch is refused. Fix only test code; report production defects as [BLOCKED]. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance -- mcp:: mail:: delivery::",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "Dot A's run never yields a dot-b event",
    "Telegram, board, Paseo-caller and tokenless runs yield no reply events"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-3",
  "feature": "origin-reply-routes",
  "title": "Deliver reply events through the route command with bounded retry",
  "lane": "high-risk",
  "role": "code",
  "deps": [
   "orr-1t"
  ],
  "files": [
   "crates/waggledance/src/reply.rs",
   "crates/waggledance/src/main.rs",
   "crates/waggledance/src/doctor.rs"
  ],
  "action": "Add crates/waggledance/src/reply.rs (CONTEXT D5, D6, D7): `pub struct Outbox { engine: Arc<Engine>, routes: Vec<ReplyRouteConfig>, runner: Box<dyn RouteRunner> }`, trait `RouteRunner { async fn run(&self, argv: &[String], stdin: &[u8], timeout: Duration) -> Result<(), String> }` (use async_trait if the crate already uses it, else a boxed future), with `CommandRunner` spawning tokio::process::Command (no shell, argv[0] must be an absolute path else Err, stdin piped, stdout/stderr captured and only the first 300 chars of stderr kept in the error, kill on timeout). `tick(now)`: for each due delivery (limit 20): look up its route_id in routes; absent -> mark_reply_route_error(`route <id> is not registered`) and tracing::warn naming event and route, never sending anywhere else; present -> payload JSON `{event_id, route_id, project, run_id, kind, status, text, created_at}` (only these keys) on stdin, timeout 60 s; Ok -> mark_reply_delivered; Err -> attempts+1, at 5 mark_reply_dead(err) with one warn, else fail_reply_delivery(next_at = now + 30 s). `run()` loops tick every 2 s. Constants MAX_ATTEMPTS=5, RETRY=30s, TIMEOUT=60s, TICK=2s. main.rs: register `mod reply;` and spawn Outbox beside Wake (same slot/spawn pattern), only when config.reply_routes is non-empty OR any pending delivery exists. doctor.rs and `waggledance status`: one line `reply routes: <n> registered; outbox pending <p>, delivered <d>, dead <x>, route errors <r>` and a doctor warning when dead or route_error is non-zero, naming `waggledance runs` is not the fix: list the event ids. Unit tests with a fake RouteRunner recording calls: delivers once and never re-sends a delivered event across two ticks; payload has exactly the eight keys; a failing runner retries with backoff and goes dead on the 5th failure; an event whose route is missing becomes route_error and the runner is never called; events of route A go only to A's argv; CommandRunner integration test using a temp script (/bin/sh absolute path with args writing stdin to a temp file) proves stdin delivery and that a relative argv[0] is refused. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance -- reply:: doctor:: && cargo clippy -p waggledance --all-targets -- -D warnings",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "A delivered event is never sent again",
    "The 5th failure marks the event dead and stops retries",
    "An event whose route is not registered is route_error and nothing is sent",
    "The payload carries only the eight named keys"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-3t",
  "feature": "origin-reply-routes",
  "title": "Test the reply outbox worker",
  "lane": "high-risk",
  "role": "test",
  "deps": [
   "orr-3"
  ],
  "files": [
   "crates/waggledance/src/reply.rs"
  ],
  "action": "You are the separate tester for orr-3; you did not write it. Read its diff and CONTEXT D5-D7. Add: a restart scenario (new Outbox over the same engine) never re-sends a delivered event; a timeout counts as a failure; an event accepted twice (replay) is delivered once; Dot A and Dot B deliveries hit only their own argv; a route removed from config between accept and tick goes route_error. Fix only test code; report production defects as [BLOCKED]. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "PATH=\"${CARGO_HOME:-$HOME/.cargo}/bin:$PATH\" cargo test --profile fast -p waggledance -- reply::",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "Replay and restart deliver once",
    "A removed route yields route_error"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-4",
  "feature": "origin-reply-routes",
  "title": "Record the origin reply route concept",
  "lane": "high-risk",
  "role": "docs",
  "deps": [
   "orr-2t",
   "orr-3t"
  ],
  "files": [
   "docs/knowledge/patterns/origin-reply-routes.md",
   "docs/knowledge/patterns/wd-direct-leader.md",
   "docs/knowledge/index.md"
  ],
  "action": "Write docs/knowledge/patterns/origin-reply-routes.md in the frontmatter shape of docs/knowledge/patterns/wd-direct-leader.md (type bee.pattern, bee.id origin-reply-routes, sources CONTEXT.md and plan.md): the route table per origin (wd/Telegram, board, Paseo caller, tokenless CLI/cron, reply route), how an owner registers a route (`[[reply_routes]]` id/token_sha256/command, generate the hash with `printf %s <token> | sha256sum`), how a dispatcher presents WAGGLEDANCE_ROUTE_TOKEN, inheritance on follow-up/reply/redo, the three event kinds and their event ids, the payload keys, retry/dead/route_error and where they show (status, doctor), what is never sent, and a Known gaps section: real Dot delivery is not wired because Dot's inbound event mechanism is unverified (CONTEXT D8). Pointers to reply.rs, mail.rs, mcp.rs dispatch_route, delivery.rs end, paseo.rs route_task, core domain/repository fns. Add one sentence plus a link in wd-direct-leader.md's path section noting routed runs bypass the wd inbox, and add the concept to docs/knowledge/index.md where patterns are listed. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": "test -f docs/knowledge/patterns/origin-reply-routes.md && .bee/bin/bee knowledge check",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md",
   "docs/knowledge/patterns/wd-direct-leader.md"
  ],
  "must_haves": {
   "truths": [
    "Every pointer names a file and symbol that exists",
    "The Known gaps section states Dot delivery is not wired"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 },
 {
  "id": "orr-4t",
  "feature": "origin-reply-routes",
  "title": "Check the origin reply route concept against the code",
  "lane": "high-risk",
  "role": "test",
  "deps": [
   "orr-4"
  ],
  "files": [
   "docs/knowledge/patterns/origin-reply-routes.md"
  ],
  "action": "You are the separate checker for orr-4. For every pointer and every behavioural sentence in docs/knowledge/patterns/origin-reply-routes.md, confirm it against the code with rg; fix wording that disagrees with the code, never the code. Run bee knowledge check. Write no code comments of any kind (no //, ///, //!, /* */). Use the fast profile for builds, never --release.",
  "verify": ".bee/bin/bee knowledge check",
  "read_first": [
   "docs/history/origin-reply-routes/CONTEXT.md",
   "docs/history/origin-reply-routes/plan.md"
  ],
  "must_haves": {
   "truths": [
    "Every pointer resolves",
    "No sentence contradicts the code"
   ],
   "why": "Owner ask run-3db5e0d7c8db567d: replies go back to the place that asked, never to Dot by default (CONTEXT D1-D8).",
   "out_of_scope": [
    "real Dot delivery or any external message",
    "deploy, restart, secrets, ports",
    "Agent Works MCP, AWS, mcp-gateway",
    "changing the wd inbox, wake or Telegram path"
   ]
  },
  "affects_skills": [],
  "affects_specs": []
 }
]
```

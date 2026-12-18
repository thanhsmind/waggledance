# Bee ↔ WD protocol v1 (r3.1, locked)

Locked by the Bee and WD leaders at beehive SHA `08075e20c`. It supersedes the WD draft `bee.result/v1` that this file held before; that draft is kept only as a legacy reading (see Legacy).

## 1. Request (WD → Bee), `bee-verify-request/1`

WD authors the request, stores it with the run and writes it to a file for `bee verdict check`. Bee never runs a command found in a payload.

Authoring: `waggledance result request --run <id> --goal <goal_id> --task <task_id> --event <event_id> --profile <profile> --criterion <id> (repeatable, at least one) [--expected-revision <sha>] [--ci-required] [--ci-check <name> (repeatable)] [--depends-on <id> (repeatable)]`, or the MCP tool `waggledance_result` with `action: request` and the same fields (`goal_id`, `task_id`, `event_id`, `profile`, `criteria`, `expected_revision`, `ci_required`, `ci_checks`, `depends_on`). `request_id` and `project` come from the run, `issued_at` is the time of authoring, every criterion is required, and `ci.checks` stays `["CI","Windows"]` unless `--ci-check` names others with `--ci-required`. Every id is validated as `[A-Za-z0-9._:-]{1,128}`. The request is stored whole (`runs.request`) with the expectation (criteria ids, `expected_revision`) and printed so it can be handed to `bee verdict check --request`. A stored request is never replaced: authoring again with the same fields returns the stored one, with different fields it refuses. `goal attach` refuses a run whose stored request names another `goal_id` or `task_id`.

Fields: `schema`, `request_id`, `event_id`, `project`, `goal_id`, `task_id`, `profile`, `expected_revision` (nullable), `criteria[{criterion_id, text, required, scope[], evidence_kind}]`, `ci{required: bool, checks: [string]}` (`checks` defaults to `["CI","Windows"]`), `budget`, `depends_on[]`, `issued_at`.

`depends_on` on a dispatched run (`waggledance dispatch --leader`) holds the run `queued` until every dependency is verified. Ids are run ids or request ids of the same project. A dependency that reaches the run being dispatched through stored `depends_on` edges, however many hops, is a cycle and is refused at dispatch with a message containing "cycle". Replaying a `request_id` returns the existing run and never rewrites its edges: a replay whose `depends_on` would close a cycle through the stored edges is refused with "cycle", and a replay naming dependencies the stored run does not hold is answered with `depends_on_ignored` (the ids) and a note, never an error.

## 2. Verdict (Bee → WD), `bee-verdict/1`

Fields: `schema`, `request_id`, `event_id`, `project`, `goal_id`, `task_id`, `profile`, `expected_revision` (top-level echo), `revision{kind, sha, matches_expected}`, `run_state` (`finished|running|failed|cancelled`), `verification` (`verified|unverified|rejected`), `acceptance{state, by, at, scope{goal_id, task_id, revision}, confirmation_ref}` with state `pending_human|accepted|declined|not_required`, `criteria[{criterion_id, required, outcome, evidence_ref, executor, observed_at, tests{ran, passed, failed, skipped, exit_code}, reason}]`, `remaining[]`, `reasons[]`, `report{done, proof, left, where}`, `generated_at`, `bee_version`, `duplicate` (default false), `stale` (default false).

- `outcome`: `pass|fail|missing|stale|not_applicable`.
- `executor`: `bee-test|ci:github|rerun:isolated-worktree|reviewer|self-reported|human`. The first four are trusted.
- `evidence_ref`: `bee-test-record:<path>#<sha>`, `ci:<run_id>@<sha>` or `artifact:<path>@<sha256>`.
- Unknown fields are ignored. A schema whose major is not 1 is a typed `UnknownSchema` and is stored unverified with `unknown_schema_version`; minor versions parse.

## 3. Verbs and exit codes

WD runs one fixed argv, no shell, in the project root, with the binary `<project_root>/.bee/bin/bee` or the path in `WAGGLEDANCE_BEE_BIN` (tests):

| Argv | Exit |
|------|------|
| `bee verdict show --request-id <id> --json` | 0 found, 1 none |
| `bee verdict check --request <file> --json` | 0 verdict, 2 usage or unknown schema (the JSON still parses and reads as unverified) |

The request id is validated as `[A-Za-z0-9._:-]{1,128}` before any spawn. The `check` file is written by WD from the stored request only; a run with no stored request makes `result ingest --check` refuse with an error naming `waggledance result request`.

## 4. WD re-check

WD derives its own verification with the pure function `rederive(verdict, stored_request)`. Bee's `verification` is a claim: WD never upgrades it, and the result is the stricter of the two (`rejected` > `unverified` > `verified`).

With no stored request WD adopts nothing from the verdict: the result is `unverified` with `identity_mismatch` (subject `no stored request`), acceptance reads `pending`, and Bee's `rejected` stays `rejected`. A legacy expectation-only run still reads its criteria but can never be verified.

WD's own rules:

1. The seven identity fields (`project`, `goal_id`, `task_id`, `request_id`, `event_id`, `profile`, `expected_revision`) equal the stored request verbatim, else unverified `identity_mismatch`.
2. WD ignores `revision.matches_expected` and compares `revision.sha` with the stored `expected_revision` itself, else `wrong_revision`.
3. `ci.required` comes only from the stored request. When true, a verdict whose CI criteria are missing or not passing cannot be verified: `ci_missing`, `ci_cancelled`, or `ci_failed`; `ci_failed` (failure, timed_out) is rejected.
4. Every required `criterion_id` of the stored request appears with outcome `pass`, a trusted executor and well-formed evidence, else unverified (`evidence_missing`, `self_reported`, `untrusted_executor`, `dangling_evidence`, `stale_result`).
5. Skipped tests never count as pass: a criterion whose tests have no passed test, any failed test or a non-zero exit is `evidence_missing`.
6. A well-formed `evidence_ref` on a pass must also resolve at `revision.sha`, else `dangling_evidence` with the criterion id as subject. WD-side rule, awaiting Bee agreement. Path forms need a relative path with no `..`, absolute or prefix component that canonicalizes under the project root.
   - `bee-test-record:<path>#<sha>`: `<sha>` equals the revision; the file is JSON with `head` equal to `<sha>`, `green` true, and at least one `commands[]` entry, every `exit` equal to 0.
   - `artifact:<path>@<sha256>`: the sha256 hex of the file bytes equals `<sha256>`.
   - `ci:<run_id>@<sha>`: `<run_id>` is all ASCII digits, `<sha>` equals the revision, and `gh run view <run_id> --json headSha,status,conclusion` (no shell, project root as cwd) reports `headSha` = `<sha>`, status `completed`, conclusion `success`.
   - Any other prefix does not resolve.
7. When Bee's verification differs from WD's own, WD adds `claim_mismatch`. Bee's own `reasons` are carried through unchanged.

Reason codes (shared list): `unknown_schema_version`, `dangling_evidence`, `evidence_missing`, `ci_requirement_lowered`, `criteria_changed_since_lock`, `identity_mismatch`, `self_reported`, `untrusted_executor`, `ci_failed`, `ci_cancelled`, `ci_missing`, `open_p1_review`, `wrong_revision`, `stale_result`; `claim_mismatch` is WD-only.

## 5. Acceptance

A confirmation file is a scope record, never a decision: a hash proves content and scope, not that a human with authority decided. `accepted` needs a trusted human decision source, independent of the payload and of project files, that returns accepted for exactly the stored request's scope. With none configured WD reads `pending`. A request with no required criterion and no required CI never reads `verified`: it reads `unverified` with `evidence_missing` (subject `no required criterion`).

Acceptance counts as `accepted` only when the trusted source agrees and `acceptance.state` is `accepted`, `by` is `human`, `confirmation_ref` is non-empty and resolves, and `scope` equals the stored request's `goal_id`, `task_id` and `expected_revision`. `declined` counts only with `by` = `human`. Anything else reads `pending`. A confirmation resolves only as `confirmation:<path>@<sha256>` (WD-side rule, awaiting Bee agreement): same path rules and digest check as `artifact:`, and the file is JSON with `state` `accepted`, `by` `human`, and `goal_id`, `task_id`, `revision` equal to the scope. A gate approval by `auto` is never acceptance, and a local `waggledance task accept` stays a human-only row.

## 6. Storage and ordering

`run_results` keeps one row per stored verdict. A repeated `(request_id, event_id)` stores nothing new. A verdict whose `generated_at` is older than the stored newest one for the same request is kept with `stale=1` and never replaces the newest; every reader takes the newest row with `stale=0`. A verdict arriving after the run went terminal is stored with `late=1` and never reopens the run state.

## 7. Legacy

`bee.result/v1` rows and ingests stay readable. They are labelled legacy and always read `unverified`, with the reason `legacy: bee.result/v1 is superseded by bee-verdict/1`. A run with no stored result reads `unverified` with `legacy: no bee.result`. `waggledance result ingest` (`--file`, `--fetch`, `--check`) and the MCP tool `waggledance_result` accept both schemas.

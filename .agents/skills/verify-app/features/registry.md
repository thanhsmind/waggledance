# Project registry

A user adds a repository with `waggledance register <path>`, sees it with `list` and
`projects`, and removes it with `unregister`. Unregistering never deletes the project's
files.

## Sub-features

- `registry-empty` — `list` on an empty registry exits 0.
- `registry-register` — `register <path> --name <n> --json` prints `project_id`, the name
  and `root_path`, and writes a row. Registering a root that is already registered
  returns the existing row and ignores `--name`.
- `registry-list` — `list` shows the root path, `list --json` and `projects` print
  `{"projects":[…]}`, and `status` counts the project.
- `registry-unregister` — `unregister <id>` removes the project row with its runs, inbox,
  permission requests, tasks, reply events and reply deliveries, and leaves the repo on disk.
  Upkeep ticks, upkeep dispatches and intake items keyed by the project id survive, so a
  re-register of the same folder inherits them. An unknown id is not an error: it prints
  `Unregistered '<id>'.` and exits 0.

## How to get to it (user POV)

- Run `waggledance register ~/code/app [--name app] [--json]`.
- Run `waggledance list` (human), `waggledance list --json` or `waggledance projects` (JSON).
- Run `waggledance unregister <id>`.
- Agents reach the same list through the MCP tool `waggledance_projects` (see `mcp-server`).

## Driving it with control-waggledance

Preconditions:

- Launch has registered the scratch repo at `.bee/tmp/verify-app/<run>/repo` as id `repo`.
  The recipe unregisters it first so it starts from an empty registry, and re-registers it
  at the end.

- **Empty list.** Run `list`. It exits 0.
- **Register.** Run `register <repo> --name verify-scratch --json`. Exit 0, and stdout holds
  `"root_path":"<repo>"` and `"project_id":"repo"`. A second view, `select count(*) from projects where
  root_path='<repo>'` in `registry.db`, returns `1`.
- **List.** `list` shows `<repo>`, `list --json` holds `"projects":[` with `"id":"repo"`,
  `projects` shows `"name":"verify-scratch"`, and `status`
  shows `projects: 1`.
- **Unregister.** Run `unregister repo`. Exit 0, `registry.db` holds 0 rows, and
  `<repo>/.git` still exists.
- **Restore.** The script registers the repo again so later features see one project.
- **Drive it.** `bash .bee/verify/verify-app/control-waggledance drive --fast registry` (the
  default smoke path).

## Gotchas

- The id comes from the directory name (`repo`), not from `--name`. Unregister by id.
- A scratch daemon that can reach Paseo fills the registry with the user's real projects.
  The harness `doctor --run <id>` counts the scratch projects and catches it;
  `waggledance doctor` has no such check.
- `register` stores and prints the canonical root, so pass a path with no symlink in it
  when you assert on `root_path`.
- Paseo discovery registers a workspace only when its root has a `.git` directory (a
  linked worktree's `.git` file fails), is not `/`, not inside `/tmp`, not `$HOME`, is a
  local non-archived workspace, and does not nest with a registered root. Explicit
  `register` skips those rules.
